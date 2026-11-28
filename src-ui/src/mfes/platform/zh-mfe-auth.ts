import { createLifecycleBridge, createPanelHeader } from '@mfes/_shared/workspace-helper';
import type { AppContext } from '@shell/types';

const bridge = createLifecycleBridge('zh-mfe-auth', async (container: HTMLElement, context: AppContext) => {
  const card = document.createElement('section');
  card.className = 'zh-panel zh-auth-card';

  const siteUid = context.hierarchy.site?.uid ?? 'ZH-BD-SITE-000104';
  const siteName = context.hierarchy.site?.name ?? 'Ukhiya Camp 4 Field Clinic';

  card.append(
    createPanelHeader(
      context.locale === 'bn' ? 'অফলাইন সেশন লগইন' : 'Facility Sign In',
      `${siteName} · ${siteUid}`,
    ),
  );

  const statusEl = document.createElement('div');
  statusEl.className = 'zh-alert';
  statusEl.hidden = true;

  const form = document.createElement('form');
  form.className = 'zh-form';

  const userField = document.createElement('div');
  userField.className = 'zh-field';
  userField.innerHTML = `
    <label class="zh-label" for="zh-login-user">Username</label>
    <input class="zh-input" id="zh-login-user" name="username" type="text" autocomplete="username" required placeholder="dr.farhana" />
  `;

  const pinField = document.createElement('div');
  pinField.className = 'zh-field';
  pinField.innerHTML = `
    <label class="zh-label" for="zh-login-secret">Clinic PIN or Password</label>
    <input class="zh-input" id="zh-login-secret" name="secret" type="password" autocomplete="current-password" required />
  `;

  const siteField = document.createElement('div');
  siteField.className = 'zh-field';
  siteField.innerHTML = `
    <label class="zh-label" for="zh-login-site">Target Facility Site UID</label>
    <input class="zh-input zh-num" id="zh-login-site" name="site_uid" type="text" value="${siteUid}" required />
  `;

  const submitBtn = document.createElement('button');
  submitBtn.type = 'submit';
  submitBtn.className = 'zh-btn zh-btn-primary';
  submitBtn.textContent =
    context.locale === 'bn' ? 'স্থানীয় সেশন খুলুন' : 'Unlock Local Session';

  form.append(statusEl, userField, pinField, siteField, submitBtn);

  form.addEventListener('submit', async (evt) => {
    evt.preventDefault();
    const usernameInput = form.querySelector<HTMLInputElement>('#zh-login-user');
    const secretInput = form.querySelector<HTMLInputElement>('#zh-login-secret');
    const siteInput = form.querySelector<HTMLInputElement>('#zh-login-site');

    const username = usernameInput?.value.trim() ?? '';
    const secret = secretInput?.value ?? '';
    const targetSite = siteInput?.value.trim() || siteUid;

    if (!username || !secret) {
      statusEl.setAttribute('data-tone', 'crit');
      statusEl.textContent = 'Username and PIN/password are required.';
      statusEl.hidden = false;
      return;
    }

    submitBtn.disabled = true;
    statusEl.hidden = true;
    try {
      await context.apiClient.loginOffline({
        username,
        secret,
        site_uid: targetSite,
      });
    } catch (err) {
      statusEl.setAttribute('data-tone', 'crit');
      statusEl.textContent = err instanceof Error ? err.message : String(err);
      statusEl.hidden = false;
    } finally {
      submitBtn.disabled = false;
    }
  });

  card.append(form);
  container.append(card);

  return () => {
    container.replaceChildren();
  };
});

export const mount = bridge.mount;
export const unmount = bridge.unmount;
export default bridge.defaultModule;
