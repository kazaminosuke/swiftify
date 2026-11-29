// SPDX-License-Identifier: GPL-3.0-or-later

const origin = 'https://music.youtube.com';
const allowedCookies = new Set([
  'APISID', 'HSID', 'SAPISID', 'SID', 'SIDCC', 'SSID', 'LOGIN_INFO', 'PREF',
  'VISITOR_INFO1_LIVE', 'VISITOR_PRIVACY_METADATA', 'YSC', '__Secure-ROLLOUT_TOKEN',
  '__Secure-YNID', '__Secure-1PAPISID', '__Secure-1PSID', '__Secure-1PSIDCC',
  '__Secure-1PSIDTS', '__Secure-3PAPISID', '__Secure-3PSID', '__Secure-3PSIDCC',
  '__Secure-3PSIDTS',
]);
const message = (key) => browser.i18n.getMessage(key);
document.documentElement.lang = browser.i18n.getUILanguage().startsWith('ja') ? 'ja' : 'en';
document.querySelector('#description').textContent = message('description');
document.querySelector('#label').textContent = message('label');
const form = document.querySelector('form');
const code = document.querySelector('#code');
const button = document.querySelector('button');
const status = document.querySelector('#status');
button.textContent = message('send');

form.addEventListener('submit', async (event) => {
  event.preventDefault();
  const parsed = /^127\.0\.0\.1:([1-9][0-9]{0,4})\/([0-9a-f]{64})$/.exec(code.value.trim());
  if (!parsed || Number(parsed[1]) > 65535) {
    status.textContent = message('invalid');
    return;
  }
  button.disabled = true;
  status.textContent = '';
  let sent = false;
  try {
    const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
    if (!tab?.url || new URL(tab.url).origin !== origin) {
      status.textContent = message('tab');
      return;
    }
    const cookies = {};
    for (const { name, value } of await browser.cookies.getAll({
      url: origin + '/youtubei/v1/player',
      storeId: tab.cookieStoreId,
    })) {
      if (allowedCookies.has(name) && !Object.hasOwn(cookies, name)) cookies[name] = value;
    }
    if (!cookies.SAPISID && !cookies['__Secure-3PAPISID']) {
      status.textContent = message('login');
      return;
    }
    const response = await fetch(`http://127.0.0.1:${parsed[1]}/handoff`, {
      method: 'POST',
      mode: 'cors',
      credentials: 'omit',
      redirect: 'error',
      cache: 'no-store',
      referrerPolicy: 'no-referrer',
      signal: AbortSignal.timeout(5000),
      headers: { 'Content-Type': 'application/json', 'X-Swiftify-Pair': parsed[2] },
      body: JSON.stringify({ cookies, userAgent: navigator.userAgent }),
    });
    sent = response.status === 202;
    status.textContent = message(sent ? 'sent' : 'failed');
    if (sent) code.value = '';
  } catch {
    status.textContent = message('failed');
  } finally {
    button.disabled = sent;
  }
});
