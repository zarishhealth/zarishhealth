use std::collections::HashMap;
use std::sync::Arc;

use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use chrono::{DateTime, Duration, Utc};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::db::uid::CanonicalUid;
use crate::db::Database;
use crate::domains::platform::audit::AuditService;
use crate::error::{AppError, AppResult};
use crate::event_bus::DomainKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSession {
    pub token: String,
    pub user_uid: String,
    pub username: String,
    pub full_name: String,
    pub role_code: String,
    pub site_uid: String,
    pub department_uid: String,
    pub issued_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthLoopbackInit {
    pub authorization_url: String,
    pub redirect_uri: String,
    pub state: String,
    pub code_verifier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthCallbackResult {
    pub code: String,
    pub state: String,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthTokenResponse {
    pub access_token: String,
    pub expires_in: i64,
    pub refresh_token: Option<String>,
    pub scope: Option<String>,
    pub token_type: String,
}

pub const MIN_FIELD_SECRET_LEN: usize = 6;
pub const MIN_ADMIN_SECRET_LEN: usize = 10;
pub const LOCKOUT_THRESHOLD_ATTEMPTS: i64 = 5;

#[derive(Debug, sqlx::FromRow)]
struct UserAuthRow {
    uid: String,
    site_uid: String,
    department_uid: String,
    username: String,
    full_name: String,
    role_code: String,
    pin_hash: String,
    is_active: i64,
    failed_login_attempts: i64,
    locked_until: Option<String>,
}

/// Local-first authentication service supporting Argon2id offline PIN/password hashing,
/// exponential backoff brute-force lockout, session management, and Google OAuth2 PKCE loopback.
#[derive(Debug, Clone)]
pub struct AuthService {
    sessions: Arc<RwLock<HashMap<String, AuthSession>>>,
    session_ttl_hours: i64,
}

impl AuthService {
    pub fn new(session_ttl_hours: i64) -> Self {
        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
            session_ttl_hours: session_ttl_hours.max(1),
        }
    }

    /// Validates credential length based on role tier (6+ chars for field staff, 10+ for admin roles)
    /// and hashes the secret using Argon2id with a 128-bit cryptographic random salt.
    pub fn hash_secret_for_role(secret: &str, role_code: &str) -> AppResult<String> {
        let trimmed = secret.trim();
        let is_admin = matches!(
            role_code.trim().to_ascii_uppercase().as_str(),
            "SUPER_ADMIN" | "SITE_ADMIN" | "ADMIN"
        );
        let min_len = if is_admin {
            MIN_ADMIN_SECRET_LEN
        } else {
            MIN_FIELD_SECRET_LEN
        };

        if trimmed.len() < min_len {
            return Err(AppError::Validation(format!(
                "offline credential for role '{}' must be at least {} characters",
                role_code.trim().to_ascii_uppercase(),
                min_len
            )));
        }

        Self::hash_secret(trimmed)
    }

    /// Hashes an offline PIN or password (>= 6 characters) using Argon2id with a 128-bit random salt.
    pub fn hash_secret(secret: &str) -> AppResult<String> {
        if secret.trim().len() < MIN_FIELD_SECRET_LEN {
            return Err(AppError::Validation(format!(
                "PIN or password must be at least {MIN_FIELD_SECRET_LEN} characters"
            )));
        }

        let mut salt_bytes = [0u8; 16];
        OsRng.fill_bytes(&mut salt_bytes);
        let salt = SaltString::encode_b64(&salt_bytes)
            .map_err(|e| AppError::Crypto(format!("failed to encode Argon2 salt: {e}")))?;

        let argon2 = Argon2::default();
        let hash = argon2
            .hash_password(secret.as_bytes(), &salt)
            .map_err(|e| AppError::Crypto(format!("failed to hash credential: {e}")))?;

        Ok(hash.to_string())
    }

    /// Verifies a plaintext PIN/password against a stored Argon2id PHC hash string.
    pub fn verify_secret(secret: &str, stored_hash: &str) -> AppResult<bool> {
        let parsed = PasswordHash::new(stored_hash)
            .map_err(|e| AppError::Crypto(format!("invalid stored credential hash: {e}")))?;
        Ok(Argon2::default()
            .verify_password(secret.as_bytes(), &parsed)
            .is_ok())
    }

    /// Computes exponential lockout duration (in seconds) once failed attempts reach threshold.
    pub fn compute_lockout_seconds(failed_attempts: i64) -> Option<i64> {
        if failed_attempts < LOCKOUT_THRESHOLD_ATTEMPTS {
            return None;
        }
        let step = (failed_attempts - LOCKOUT_THRESHOLD_ATTEMPTS).min(5) as u32;
        let secs = 30_i64.saturating_mul(2_i64.pow(step));
        Some(secs.min(900))
    }

    /// Authenticates a facility user offline against `zarish.db` with persistent lockout protection
    /// and issues a volatile in-memory bearer session token.
    pub async fn authenticate_offline(
        &self,
        db: &Database,
        username: &str,
        secret: &str,
        requested_site_uid: &str,
    ) -> AppResult<AuthSession> {
        CanonicalUid::parse(requested_site_uid)?;

        let row: Option<UserAuthRow> = sqlx::query_as(
            r#"
            SELECT uid, site_uid, department_uid, username, full_name, role_code,
                   pin_hash, is_active, failed_login_attempts, locked_until
            FROM users
            WHERE username = ?1
            "#,
        )
        .bind(username.trim())
        .fetch_optional(db.pool())
        .await?;

        let user = row.ok_or_else(|| {
            AppError::Unauthorized("invalid username or offline credential".to_string())
        })?;

        if user.is_active == 0 {
            return Err(AppError::Forbidden("user account is deactivated".to_string()));
        }

        let now = Utc::now();
        if let Some(ref locked_until_str) = user.locked_until {
            if let Ok(locked_until_dt) = DateTime::parse_from_rfc3339(locked_until_str) {
                let locked_utc = locked_until_dt.with_timezone(&Utc);
                if locked_utc > now {
                    let remaining_secs = (locked_utc - now).num_seconds().max(1);
                    return Err(AppError::Forbidden(format!(
                        "account temporarily locked after repeated failed attempts; retry in {remaining_secs}s"
                    )));
                }
            }
        }

        if !Self::verify_secret(secret, &user.pin_hash)? {
            let next_attempts = user.failed_login_attempts + 1;
            let lock_until_iso = Self::compute_lockout_seconds(next_attempts)
                .map(|secs| (now + Duration::seconds(secs)).to_rfc3339());

            sqlx::query(
                r#"
                UPDATE users
                SET failed_login_attempts = ?1,
                    locked_until = ?2,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                WHERE uid = ?3
                "#,
            )
            .bind(next_attempts)
            .bind(&lock_until_iso)
            .bind(&user.uid)
            .execute(db.pool())
            .await?;

            let audit_action = if lock_until_iso.is_some() {
                "AUTH_ACCOUNT_LOCKED"
            } else {
                "AUTH_LOGIN_FAILED"
            };
            AuditService::log_system_event(
                db,
                requested_site_uid,
                &user.uid,
                DomainKind::Platform,
                audit_action,
                "User",
                &user.uid,
                serde_json::json!({
                    "username": user.username,
                    "failed_attempts": next_attempts,
                    "locked_until": lock_until_iso,
                }),
            )
            .await?;

            if let Some(lock_iso) = lock_until_iso {
                return Err(AppError::Forbidden(format!(
                    "account temporarily locked due to repeated failed attempts until {lock_iso}"
                )));
            }
            return Err(AppError::Unauthorized(
                "invalid username or offline credential".to_string(),
            ));
        }

        if user.role_code != "SUPER_ADMIN" && user.site_uid != requested_site_uid {
            return Err(AppError::Forbidden(format!(
                "user '{}' is not assigned to site '{}'",
                user.username, requested_site_uid
            )));
        }

        sqlx::query(
            r#"
            UPDATE users
            SET failed_login_attempts = 0,
                locked_until = NULL,
                last_login_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            WHERE uid = ?1
            "#,
        )
        .bind(&user.uid)
        .execute(db.pool())
        .await?;

        let mut token_bytes = [0u8; 32];
        OsRng.fill_bytes(&mut token_bytes);
        let token = format!("zh_tok_{}", URL_SAFE_NO_PAD.encode(token_bytes));

        let session = AuthSession {
            token: token.clone(),
            user_uid: user.uid.clone(),
            username: user.username.clone(),
            full_name: user.full_name,
            role_code: user.role_code,
            site_uid: requested_site_uid.to_string(),
            department_uid: user.department_uid,
            issued_at: now,
            expires_at: now + Duration::hours(self.session_ttl_hours),
        };

        self.sessions.write().await.insert(token, session.clone());

        AuditService::log_system_event(
            db,
            requested_site_uid,
            &user.uid,
            DomainKind::Platform,
            "AUTH_LOGIN_SUCCESS",
            "User",
            &user.uid,
            serde_json::json!({ "username": user.username }),
        )
        .await?;

        Ok(session)
    }

    /// Validates an active local session token and checks expiry.
    pub async fn validate_session(&self, token: &str) -> AppResult<AuthSession> {
        let guard = self.sessions.read().await;
        let session = guard
            .get(token)
            .ok_or_else(|| AppError::Unauthorized("invalid or unknown session token".to_string()))?;

        if Utc::now() > session.expires_at {
            drop(guard);
            self.sessions.write().await.remove(token);
            return Err(AppError::Unauthorized("session token expired".to_string()));
        }

        Ok(session.clone())
    }

    /// Revokes an active session token.
    pub async fn revoke_session(&self, token: &str) -> AppResult<()> {
        self.sessions.write().await.remove(token);
        Ok(())
    }

    /// Starts a single-shot local loopback HTTP listener (`127.0.0.1:<ephemeral_port>`)
    /// with PKCE S256 for Desktop/Mobile Google OAuth2 authorization (zero client secrets).
    pub async fn start_google_oauth_loopback(
        client_id: &str,
        scopes: &[&str],
    ) -> AppResult<(OAuthLoopbackInit, JoinHandle<AppResult<OAuthCallbackResult>>)> {
        if client_id.trim().is_empty() {
            return Err(AppError::Validation(
                "OAuth client_id must be provided".to_string(),
            ));
        }

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");

        let mut verifier_bytes = [0u8; 32];
        OsRng.fill_bytes(&mut verifier_bytes);
        let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);

        let challenge_digest = Sha256::digest(code_verifier.as_bytes());
        let code_challenge = URL_SAFE_NO_PAD.encode(challenge_digest);

        let state = Uuid::new_v4().to_string();
        let scope_param = if scopes.is_empty() {
            "https://www.googleapis.com/auth/drive.file".to_string()
        } else {
            scopes.join(" ")
        };

        let authorization_url = format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&state={}&code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent",
            percent_encode(client_id),
            percent_encode(&redirect_uri),
            percent_encode(&scope_param),
            percent_encode(&state),
            percent_encode(&code_challenge),
        );

        let expected_state = state.clone();
        let expected_redirect = redirect_uri.clone();

        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await?;
            let mut buf = [0u8; 4096];
            let bytes_read = socket.read(&mut buf).await?;
            let request = String::from_utf8_lossy(&buf[..bytes_read]);

            let first_line = request.lines().next().unwrap_or("");
            let path_and_query = first_line.split_whitespace().nth(1).unwrap_or("");
            let query = path_and_query.split('?').nth(1).unwrap_or("");

            let params = parse_query_params(query);
            let received_state = params.get("state").cloned().unwrap_or_default();
            let code = params.get("code").cloned().unwrap_or_default();
            let oauth_error = params.get("error").cloned();

            let (status_line, body, result) = if let Some(err) = oauth_error {
                (
                    "HTTP/1.1 400 Bad Request",
                    "<html><body><h2>Authorization Cancelled</h2><p>You may close this window and return to Zarish Health.</p></body></html>",
                    Err(AppError::Unauthorized(format!("Google OAuth returned error: {err}"))),
                )
            } else if received_state != expected_state || code.is_empty() {
                (
                    "HTTP/1.1 400 Bad Request",
                    "<html><body><h2>Invalid OAuth State</h2><p>CSRF state validation failed. Please retry from Zarish Health.</p></body></html>",
                    Err(AppError::Unauthorized("OAuth state mismatch or missing authorization code".to_string())),
                )
            } else {
                (
                    "HTTP/1.1 200 OK",
                    "<html><body><h2>Zarish Health Connected</h2><p>Google Drive backup authorization succeeded. You may close this window.</p></body></html>",
                    Ok(OAuthCallbackResult {
                        code,
                        state: received_state,
                        redirect_uri: expected_redirect,
                    }),
                )
            };

            let response = format!(
                "{status_line}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.flush().await;
            result
        });

        Ok((
            OAuthLoopbackInit {
                authorization_url,
                redirect_uri,
                state,
                code_verifier,
            },
            handle,
        ))
    }

    /// Exchanges an authorization code + PKCE verifier for Google OAuth2 tokens via TLS 1.3.
    pub async fn exchange_google_pkce_code(
        client_id: &str,
        code: &str,
        code_verifier: &str,
        redirect_uri: &str,
    ) -> AppResult<OAuthTokenResponse> {
        let client = reqwest::Client::builder()
            .use_rustls_tls()
            .build()
            .map_err(|e| AppError::Transport(format!("failed to build TLS client: {e}")))?;

        let resp = client
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("client_id", client_id),
                ("code", code),
                ("code_verifier", code_verifier),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
            ])
            .send()
            .await
            .map_err(|e| AppError::Transport(format!("Google OAuth token exchange failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::Unauthorized(format!(
                "Google OAuth token endpoint returned {status}: {text}"
            )));
        }

        resp.json::<OAuthTokenResponse>()
            .await
            .map_err(|e| AppError::Transport(format!("invalid Google OAuth token JSON: {e}")))
    }
}

impl Default for AuthService {
    fn default() -> Self {
        Self::new(12)
    }
}

fn parse_query_params(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(percent_decode(k), percent_decode(v));
        }
    }
    map
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
