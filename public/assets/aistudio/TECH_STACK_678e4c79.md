# TECH_STACK.md: Zarish Health Technology Stack Specification

## 1. Executive Summary
The **Zarish Health** technology stack is engineered for **zero-dependency native execution**, **extreme resource efficiency**, and **offline-first resilience**. By replacing traditional server-heavy infrastructure (Docker, Kubernetes, JVMs, Node.js runtime servers) with a compiled **Rust + Tauri v2** core and a **Web Standards (HTML5/CSS3/JS/TS)** micro-frontend shell, the entire 34-module / 30-MFE ecosystem runs smoothly on low-spec field laptops and mobile devices.

---

## 2. Complete Stack Matrix

| Architectural Layer | Chosen Technology | Version / Standard | Role & Architectural Rationale |
| :--- | :--- | :--- | :--- |
| **Desktop & Mobile Shell** | **Tauri** | `v2.x` | Native OS windowing, IPC bridge, system tray, and cross-platform packaging for Linux, Windows, macOS, Android, and iOS using OS-native WebViews (`< 40MB` RAM). |
| **Frontend Languages** | **HTML5, CSS3, TypeScript / JS** | ES2022+ | Standard, framework-agnostic web technologies ensuring longevity, fast rendering, and tiny asset footprints. |
| **Frontend Bundler & MFE Host** | **Vite** | `v5.x` | Build-time compiler producing dynamic ES Modules (ESM) loaded at runtime via `importmap.json` (`zh-mfe-shell`). *Zero Node.js required at runtime.* |
| **Client-Side Storage** | **SQLite-WASM + OPFS** | SQLite `3.45+` | Runs SQLite inside a WebView Web Worker backed by Origin Private File System for microsecond patient searches and draft form persistence. |
| **Embedded Backend Core** | **Rust** | `2021 Edition` (`1.78+`) | Memory-safe, zero-garbage-collection systems language compiling all 34 bounded domain modules into a single static native binary. |
| **Async Runtime & Event Bus** | **Tokio** | `v1.38+` | Powers non-blocking background FHIR sync workers, Google Drive backup agents, and in-memory `tokio::sync::broadcast` domain events. |
| **Local Loopback API** | **Axum** | `v0.7+` | Ultra-lightweight HTTP router bound strictly to `127.0.0.1:8181` alongside native Tauri IPC commands. |
| **Authoritative Local DB** | **SQLite (`zarish.db`)** | `sqlx` / `rusqlite` | ACID-compliant embedded relational database with WAL (Write-Ahead Logging) and optional SQLCipher AES-256 encryption. |
| **Clinical Data Standard** | **HL7 FHIR R5** | `R5 (5.0.0)` | Strongly-typed Rust domain structs (`Patient`, `Encounter`, `Observation`, `MedicationRequest`, `Bundle`) ensuring native global interoperability. |
| **Cloud Backup & Config Sync** | **Google Drive API v3 + AES-256** | `reqwest` + `aes-gcm` | Zero-knowledge client-side encrypted database snapshots and JSON form distribution without managing dedicated cloud servers. |
| **OS Credential Security** | **Native OS Keyring** | `keyring-rs` | Stores offline PIN hashes, JWT session keys, and Google OAuth2 refresh tokens inside Linux Secret Service, Windows Credential Manager, or macOS/iOS Keychain. |

---

## 3. Build-Time vs. Runtime Separation

A core advantage of Zarish Health is the strict separation between developer build tools and end-user deployment environments:

```
[ DEVELOPER / CI BUILD PIPELINE ]               [ END-USER FIELD DEVICE (OFFLINE/ONLINE) ]
  Node.js 18+ & Vite                              ZERO Node.js, ZERO Docker, ZERO JVM
   └─► Compiles TS/HTML/CSS into static ESMs       └─► Double-click Native Binary (.deb/.msi/.dmg/.apk)
  Rust Cargo & Tauri CLI                           └─► OS Native WebView renders embedded HTML/CSS/JS
   └─► Embeds static assets (`rust-embed`)         └─► Rust Core executes 34 domain modules natively
   └─► Compiles 34 Rust modules to machine code    └─► SQLite (`zarish.db`) persists all data locally
```

---

## 4. Core Rust Dependencies (`src-tauri/Cargo.toml`)

```toml
[package]
name = "zarishhealth"
version = "0.2.0"
edition = "2021"
description = "Sovereign Local-First EHR, Humanitarian ERP & NGO Field Platform"

[build-dependencies]
tauri-build = { version = "2.0.0", features = [] }

[dependencies]
# Native Desktop & Mobile Shell
tauri = { version = "2.0.0", features = ["tray-icon", "protocol-asset"] }
rust-embed = "8.4"

# Async Runtime & Embedded Web Server
tokio = { version = "1.38", features = ["full"] }
axum = "0.7"
tower-http = { version = "0.5", features = ["cors", "trace"] }

# Serialization & FHIR R5 JSON Processing
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"

# Embedded SQLite Persistence
sqlx = { version = "0.7", features = ["runtime-tokio-native-tls", "sqlite", "chrono", "uuid"] }

# Background Sync, HTTP Client & Cryptography
reqwest = { version = "0.12", features = ["json", "multipart", "rustls-tls"] }
aes-gcm = "0.10"
sha2 = "0.10"
keyring = "2.3"

# Identifiers, Time & Observability
uuid = { version = "1.8", features = ["v4", "serde"] }
chrono = { version = "0.4", features = ["serde"] }
tracing = "0.1"
tracing-subscriber = "0.3"
```

---

## 5. Cross-Platform Packaging Targets

Compiled automatically via GitHub Actions CI/CD workflows without requiring container runtimes on target devices:

| Operating System | Target Architecture | Output Artifact | Distribution Mechanism |
| :--- | :--- | :--- | :--- |
| **Linux (Ubuntu/Debian/Fedora)** | `x86_64`, `aarch64` | `.deb`, `.AppImage`, `.flatpak` | Double-click GUI installer or portable USB executable |
| **Windows (10 / 11)** | `x86_64`, `arm64` | `.msi`, `.exe` | Standard Windows Installer wizard |
| **macOS** | Universal (`Apple Silicon` + `Intel`) | `.dmg`, `.app` | Drag-and-drop application bundle |
| **Android** | `arm64-v8a`, `armeabi-v7a` | `.apk`, `.aab` | Direct field sideloading via USB/SD card or Play Store |
| **iOS / iPadOS** | `arm64` | `.ipa` | Enterprise MDM distribution or Apple App Store |

---

## 6. Eliminated Legacy Complexity
To guarantee maximum reliability in low-resource settings, the following heavy technologies are **explicitly excluded** from the Zarish Health runtime:
* **No Docker / Kubernetes:** Eliminates virtualization overhead, daemon crashes, and complex container networking on field laptops.
* **No Java / JVM:** Eliminates multi-gigabyte RAM consumption and slow cold-start times.
* **No External Database Servers (PostgreSQL/MongoDB/CouchDB):** Eliminates database installation, port conflicts, and sysadmin maintenance via embedded `SQLite` + `SQLite-WASM`.
* **No Electron / Bundled Chromium:** Saves 100MB+ of download size and 300MB+ of idle RAM per open window by using Tauri v2 and OS-native WebViews.