import { byId, keyToggle } from './dom';
import { t, tf } from './i18n';
import { state } from './store';
import { send } from './bridge';
import { toast } from './toast';
import { showPage } from './nav';
import type { FeedbackInfo, UpdateInfo } from './types';

let update: UpdateInfo | null = null;
let fbInfo: FeedbackInfo | null = null;
let fbCrash = false;

// Feedback controls, assigned in `initAbout` (the bundle runs at the end of <body>).
let fbMessage: HTMLTextAreaElement;
let fbEmail: HTMLInputElement;
let fbAttach: HTMLElement;
let fbSend: HTMLButtonElement;

export function renderUpdate(): void {
  const card = byId('updateCard');
  card.hidden = !update;
  if (!update) return;
  const s = update.state;
  const version = update.version;
  const install = update.edition === 'installer' && update.hasSetup;
  const status = byId('updateStatus');
  status.textContent =
    s === 'checking'
      ? t('正在检查更新…')
      : s === 'upToDate'
        ? t('已是最新版本')
        : s === 'available'
          ? install
            ? tf('有新版本 {0}。安装时 Nodra 会先退出，装好后自动重新打开。', version)
            : tf('有新版本 {0}', version)
          : s === 'downloading'
            ? t('正在下载新版本…')
            : s === 'checkFailed'
              ? t('检查更新失败，请稍后再试')
              : s === 'downloadFailed'
                ? t('下载失败，请稍后再试')
                : '';
  const button = byId<HTMLButtonElement>('updateAction');
  const offered = s === 'available' || s === 'downloading';
  const action = !offered ? 'checkUpdate' : install ? 'installUpdate' : 'openReleasePage';
  button.textContent =
    action === 'checkUpdate' ? t('检查更新') : install ? t('下载并安装') : t('打开下载页');
  button.disabled = s === 'checking' || s === 'downloading';
  button.classList.toggle('accent', s === 'available');
  button.onclick = () => send({ type: 'action', name: action });
}

export function setUpdate(next: UpdateInfo | null | undefined): void {
  update = next || null;
  renderUpdate();
}

export function setStoreEdition(storeEdition: boolean): void {
  byId('rateStore').hidden = !storeEdition;
}

export function renderDesktopIconsStatus(): void {
  if (!state) return;
  const hidden = !!(state.desktopIconsHidden ?? state.settings.hideRealIcons);
  byId<HTMLButtonElement>('hideIconsAgain').disabled = hidden && !!state.settings.hideRealIcons;
  byId('desktopIconsStatus').textContent = hidden
    ? t('Windows 桌面图标已隐藏，项目显示在栅栏中。需要时可恢复显示。')
    : t('Windows 桌面图标已显示。点“重新隐藏桌面图标”，图标就只在栅栏里显示。');
}

/* ---------------------------------------------------------------- Feedback form on 关于 -------
 * The host supplies what may go along with the user's text (system facts and the shareable log,
 * which holds no personal data); the page posts the report itself and tells the host the outcome. */

export function requestFeedbackInfo(): void {
  send({ type: 'action', name: 'feedbackInfo' });
}

const fbAttached = (): boolean => fbAttach.classList.contains('on');

export function renderFeedback(): void {
  if (!fbMessage) return;
  byId('fbCrashNote').hidden = !fbCrash;
  byId('fbPreviewBox').hidden = !fbAttached();
  byId('fbCount').textContent = fbMessage.value.length + ' / 5000';
  const preview = byId('fbPreview');
  if (!fbInfo) {
    preview.textContent = t('正在读取…');
    return;
  }
  const facts = Object.entries(fbInfo.system || {})
    .map(([k, v]) => k + ': ' + v)
    .join('\n');
  preview.textContent = facts + '\n\n' + (fbInfo.log || t('（暂无日志）'));
}

export function showFeedback(crash: boolean): void {
  if (crash) {
    fbCrash = true;
    (document.querySelector('input[name=fbKind][value=bug]') as HTMLInputElement).checked = true;
  }
  showPage('about');
  requestFeedbackInfo();
  byId('feedbackHeading').scrollIntoView({ block: 'start' });
  // page-in still holds the page 8 px lower: scroll that much less, or the heading ends up cut off.
  const main = document.querySelector<HTMLElement>('main');
  const matrix = new DOMMatrixReadOnly(getComputedStyle(byId('page-about')).transform);
  if (main) main.scrollTop -= matrix.m42;
  renderFeedback();
  fbMessage.focus({ preventScroll: true });
}

export function onFeedbackInfo(m: FeedbackInfo): void {
  fbInfo = m;
  fbCrash ||= !!m.crashed;
  renderFeedback();
}

async function sendFeedback(): Promise<void> {
  if (fbSend.classList.contains('sending')) return;
  const message = fbMessage.value.trim();
  const email = fbEmail.value.trim();
  if (!message) {
    toast(t('请先填写内容'), true);
    fbMessage.focus();
    return;
  }
  if (email && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
    toast(t('邮箱格式不正确'), true);
    fbEmail.focus();
    return;
  }
  if (!fbInfo) {
    requestFeedbackInfo();
    toast(t('日志还在准备中，请稍后再发送'), true);
    return;
  }
  const attach = fbAttached();
  const report = {
    kind: (document.querySelector('input[name=fbKind]:checked') as HTMLInputElement | null)?.value || 'other',
    message,
    email: email || null,
    app: fbInfo.app,
    crash: fbCrash,
    language: attach ? fbInfo.language : null,
    system: attach ? fbInfo.system : null,
    log: attach ? fbInfo.log : null,
  };
  fbSend.classList.add('sending');
  fbSend.disabled = true;
  let status = 0;
  try {
    const response = await fetch(fbInfo.url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(report),
      signal: AbortSignal.timeout(20000),
    });
    status = response.status;
  } catch {
    status = 0;
  }
  send({ type: 'action', name: 'feedbackResult', status });
  fbSend.classList.remove('sending');
  fbSend.disabled = false;
  if (status >= 200 && status < 300) {
    toast(t('已发送，感谢反馈！'));
    fbMessage.value = '';
    fbCrash = false;
    renderFeedback();
  } else if (status === 429) {
    toast(t('发送太频繁，请过几分钟再试'), true);
  } else if (status === 0) {
    toast(t('连不上服务器，请检查网络后重试'), true);
  } else {
    toast(tf('发送失败（{0}），请稍后重试', status), true);
  }
}

export function initAbout(): void {
  fbMessage = byId<HTMLTextAreaElement>('fbMessage');
  fbEmail = byId<HTMLInputElement>('fbEmail');
  fbAttach = byId('fbAttach');
  fbSend = byId<HTMLButtonElement>('fbSend');
  byId('rateStore').onclick = () => send({ type: 'action', name: 'rateInStore' });
  byId('starRepo').onclick = () => send({ type: 'action', name: 'openRepository' });
  byId('openManual').onclick = () => send({ type: 'action', name: 'openManual' });
  byId('repairIcons').onclick = () => send({ type: 'action', name: 'repairIcons' });
  byId('hideIconsAgain').onclick = () => send({ type: 'action', name: 'hideDesktopIcons' });
  fbMessage.addEventListener('input', renderFeedback);
  fbMessage.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && e.ctrlKey) {
      e.preventDefault();
      fbSend.click();
    }
  });
  fbAttach.onclick = () => {
    const on = !fbAttached();
    fbAttach.classList.toggle('on', on);
    fbAttach.setAttribute('aria-checked', String(on));
    renderFeedback();
  };
  keyToggle(fbAttach);
  fbSend.onclick = () => {
    void sendFeedback();
  };
  renderFeedback();
}
