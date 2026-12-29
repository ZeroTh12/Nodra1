import { all, byId, getPath, keyToggle, one, setPath } from './dom';
import { i18n, t, tf } from './i18n';
import { state, setState } from './store';
import { send, webview } from './bridge';
import { bindCommit, commit as triggerCommit } from './actions';
import { toast } from './toast';
import { applyHostTheme, parseEffects, parseSeasonalTheme, syncUiTheme } from './theme';
import { initNav, showPage, onPageShow, syncNavIndicator } from './nav';
import {
  bindCustomTheme,
  bindThemeStyle,
  initLiquidPreview,
  renderAppearance,
  scheduleLiquidMap,
} from './appearance';
import { bindGapSlider, bindIconTint } from './swatches';
import {
  initHotkey,
  onPeekHotkeyResult,
  onStateHotkeyTransition,
  renderPeekHotkey,
} from './hotkey';
import { initFences, renderFences, showFence } from './fences';
import { initRules, renderRules, updateKind } from './rules';
import { initLayout, renderLayout } from './layout';
import {
  initAbout,
  onFeedbackInfo,
  renderDesktopIconsStatus,
  renderFeedback,
  renderUpdate,
  requestFeedbackInfo,
  setStoreEdition,
  setUpdate,
  showFeedback,
} from './about';
import { CATS, WEEKDAYS } from './labels';
import type { AppState, Fence, Rule, Settings } from './types';

const bootStart = performance.now();

type Dynamic = Record<string, unknown>;

let translateStatic: () => void = () => {};

function setupSwitches(): void {
  // Windows 11 switches carry an On/Off caption; clicking it toggles like the switch itself.
  all('.card > .toggle').forEach((toggle) => {
    const wrap = document.createElement('div');
    wrap.className = 'switch';
    wrap.innerHTML = '<span class="switch-label" aria-hidden="true"><span class="on-t"></span><span class="off-t"></span></span>';
    toggle.replaceWith(wrap);
    wrap.prepend(toggle);
    wrap.addEventListener('click', (e) => {
      if (e.target !== toggle) toggle.click();
    });
  });
}

function switchLabels(): void {
  all('.switch-label').forEach((label) => {
    const children = label.children;
    children[0].textContent = t('开');
    children[1].textContent = t('关');
  });
}

function renderWorkspaceSummary(fenceCount: number, itemCount: number): void {
  byId('workspaceSummary').textContent = tf('{0} 个栅栏 · {1} 个项目', fenceCount, itemCount);
  if (!state) return;
  byId('memDetail').textContent = tf(
    '内存占用 {0} MB · {1} 个栅栏 · {2} 个项目',
    state.memoryMb.toFixed(1),
    fenceCount,
    itemCount,
  );
}

function bindAll(): void {
  if (!state) return;
  all<HTMLElement>('[data-bind]').forEach((el) => {
    const path = el.dataset.bind || '';
    const rulesPath = path.startsWith('rules.');
    const root: Dynamic = (rulesPath ? state!.rules : state!.settings) as unknown as Dynamic;
    const p = rulesPath ? path.slice(6) : path;
    const cur = getPath(root, p);
    if (el.classList.contains('toggle')) {
      el.classList.toggle('on', !!cur);
      el.setAttribute('aria-checked', String(!!cur));
      el.onclick = () => {
        if (el.closest('.card.disabled')) return;
        setPath(root, p, !getPath(root, p));
        const on = !!getPath(root, p);
        el.classList.toggle('on', on);
        el.setAttribute('aria-checked', String(on));
        triggerCommit(path);
      };
      keyToggle(el);
    } else if (el.tagName === 'SELECT') {
      const select = el as HTMLSelectElement;
      select.value = String(cur);
      select.onchange = () => {
        const v = select.value;
        setPath(root, p, isNaN(Number(v)) || v === '' ? v : Number(v));
        triggerCommit(path);
      };
    }
  });
}

// Only these rows depend on their master switch: guide lines need snapping, hiding the inbox
// beside the Windows icons needs those icons shown ('!': while the master is off), and the
// shortcut rows (renderPeekHotkey) are what Peek's switch turns on. Gap, whole-cell sizing
// and dimming apply without them.
const DEPENDENT: Array<[string, string]> = [
  ['snapping.guideLines', 'snapping.enabled'],
  ['hideInboxWhenIconsShown', '!hideRealIcons'],
];

function renderDependents(): void {
  if (!state) return;
  for (const [child, master] of DEPENDENT) {
    const value = !!getPath(state.settings, master.replace('!', ''));
    const on = master.startsWith('!') ? !value : value;
    const el = one<HTMLElement>(`[data-bind="${child}"]`);
    el.closest('.card')?.classList.toggle('disabled', !on);
    if (el.tagName === 'SELECT') {
      (el as HTMLSelectElement).disabled = !on;
    } else {
      el.tabIndex = on ? 0 : -1;
      el.setAttribute('aria-disabled', String(!on));
    }
  }
  renderPeekHotkey();
}

function bindStaticControls(): void {
  // Associate custom switches and standalone comboboxes with their visible card text.
  all<HTMLElement>('[data-bind], [data-fence]').forEach((el, i) => {
    const card = el.closest('.card');
    const title = card?.querySelector<HTMLElement>('.t');
    if (!title) return;
    title.id = 'setting-title-' + i;
    el.setAttribute('aria-labelledby', title.id);
    const help = card?.querySelector<HTMLElement>('.s');
    if (help) {
      help.id = 'setting-help-' + i;
      el.setAttribute('aria-describedby', help.id);
    }
  });
  const fenceTintSwatches = byId('fenceTintSwatches');
  const tintTitle = fenceTintSwatches.closest('.card')?.querySelector<HTMLElement>('.t');
  if (tintTitle) fenceTintSwatches.setAttribute('aria-labelledby', tintTitle.id);
  byId('iconTint').setAttribute('aria-label', t('图标着色'));
  byId('iconTintStrength').setAttribute('aria-label', t('图标着色强度'));
  all('.ic, .glyph').forEach((el) => el.setAttribute('aria-hidden', 'true'));
  const selected = document.querySelector('nav a.sel');
  if (selected) selected.setAttribute('aria-current', 'page');
  byId('openThemes').onclick = () => send({ type: 'action', name: 'openThemesFolder' });
  byId('themeGuide').onclick = () => send({ type: 'action', name: 'openThemeGuide' });
}

/** The commit pipeline: refresh derived UI, then post the whole settings/rules object. */
function commit(path: string): void {
  if (!state) return;
  renderAppearance();
  renderDependents();
  if (path.startsWith('rules.')) {
    send({ type: 'setRules', rules: state.rules });
  } else {
    if (path.startsWith('ui.')) syncUiTheme(state.settings.ui);
    send({ type: 'patchSettings', settings: state.settings });
  }
}

function normalizeState(m: AppState): AppState {
  m.settings.language ||= 'zh-CN';
  m.settings.themeStyle ||= 'fluent';
  const ui = (m.settings.ui ??= { seasonalTheme: 'auto', effects: 'auto' });
  m.settings.ui = {
    seasonalTheme: parseSeasonalTheme(ui.seasonalTheme),
    effects: parseEffects(ui.effects),
  };
  return m;
}

function activePage(): string {
  return document.querySelector('.page.on')?.id.replace('page-', '') || 'general';
}

/** Renders one page on demand (navigation before the idle pass reached it). */
function renderPage(name: string): void {
  if (!state) return;
  if (name === 'fences') renderFences();
  else if (name === 'rules') renderRules();
  else if (name === 'layout') renderLayout();
}

let deferredRender = 0;

/** Renders the pages the user is not looking at after the first paint has happened. */
function scheduleDeferredRender(): void {
  if (deferredRender) return;
  deferredRender = window.setTimeout(() => {
    deferredRender = 0;
    if (!state) return;
    renderFences();
    renderRules();
    renderLayout();
  }, 0);
}

function onState(m: AppState): void {
  onStateHotkeyTransition(state, m);
  normalizeState(m);
  setState(m);
  const languageChanged = i18n.set(m.locale || 'zh-CN', m.translations);
  translateStatic();
  if (languageChanged) {
    // Replace only checkbox captions, preserving in-progress rule input.
    const groups: Array<[string, Array<[string, string]>]> = [
      ['nrCats', CATS()],
      ['nrWeek', WEEKDAYS()],
    ];
    for (const [id, labels] of groups) {
      all('#' + id + ' label').forEach((label, index) => {
        const input = label.querySelector('input');
        if (input && labels[index]) label.replaceChildren(input, document.createTextNode(labels[index][1]));
      });
    }
    switchLabels();
    byId('iconTint').setAttribute('aria-label', t('图标着色'));
    byId('iconTintStrength').setAttribute('aria-label', t('图标着色强度'));
  }
  applyHostTheme(m.themeMode, m.accent);
  syncUiTheme(m.settings.ui);
  byId('ver').textContent = 'v' + m.version;
  // Only the Store edition has the Store's rating dialog.
  setStoreEdition(!!m.storeEdition);
  renderWorkspaceSummary(m.fences.length, m.itemCount);
  byId('cfgPath').textContent = m.configPath;
  bindAll();
  bindThemeStyle();
  bindCustomTheme();
  bindIconTint();
  bindGapSlider();
  renderDependents();
  updateKind();
  renderAppearance();
  // The layout rows are tiny and are inspected even while another page is visible.
  renderLayout();
  renderDesktopIconsStatus();
  setUpdate(m.update);
  renderFeedback();
  // Only the visible page is rendered before the first paint; the hidden pages follow in the
  // next task (or synchronously when navigation opens them first).
  const active = activePage();
  renderPage(active);
  scheduleDeferredRender();
  syncNavIndicator();
  // Transitions come on a frame after this state has been drawn: a single frame would style
  // both changes together and start them after all.
  requestAnimationFrame(() =>
    requestAnimationFrame(() => document.documentElement.classList.add('ready')),
  );
  // Decorative work that must not delay the first visible frame.
  scheduleLiquidMap();
}

const bootMarks: Record<string, number> = {};

function markBoot(name: string, since: number): number {
  const now = performance.now();
  bootMarks[name] = Math.round((now - since) * 10) / 10;
  return now;
}

function wireStaticHandlers(): void {
  let step = performance.now();
  setupSwitches();
  step = markBoot('switches', step);
  translateStatic = i18n.capture(document);
  step = markBoot('capture', step);
  translateStatic();
  step = markBoot('translate', step);
  switchLabels();
  bindStaticControls();
  step = markBoot('staticControls', step);
  initNav();
  step = markBoot('nav', step);
  initHotkey();
  initFences();
  initRules();
  initLayout();
  initAbout();
  step = markBoot('pages', step);
  onPageShow((name) => {
    if (name === 'about') requestFeedbackInfo();
    renderPage(name);
  });
  // Default appearance before the host state lands, so the page already follows the season.
  syncUiTheme();
  markBoot('theme', step);
}

function handleMessage(payload: unknown): void {
  if (!payload || typeof payload !== 'object') return;
  const m = payload as Record<string, unknown> & { type?: string };
  switch (m.type) {
    case 'state':
      onState(m as unknown as AppState);
      break;
    case 'workspaceSummary':
      if (!state) return;
      state.itemCount = m.itemCount as number;
      renderWorkspaceSummary(m.fenceCount as number, m.itemCount as number);
      break;
    case 'showFence':
      showFence(m.id as string);
      break;
    case 'feedbackInfo':
      onFeedbackInfo(m as unknown as Parameters<typeof onFeedbackInfo>[0]);
      break;
    case 'showFeedback':
      showFeedback(!!m.crash);
      break;
    case 'toast':
      toast(String(m.text), !!m.error);
      break;
    case 'update':
      setUpdate(m.update as Parameters<typeof setUpdate>[0]);
      break;
    case 'peekHotkeyResult':
      onPeekHotkeyResult(m as { ok?: boolean; text?: string });
      break;
  }
}

function boot(): void {
  wireStaticHandlers();
  bindCommit(commit);
  let step = performance.now();
  initLiquidPreview();
  markBoot('liquidPreview', step);
  step = performance.now();
  if (webview) webview.addEventListener('message', (e) => handleMessage(e.data));
  send({
    type: 'ready',
    bootMs: Math.round(performance.now() - bootStart),
    bootMarks,
  });
}

boot();

// Keep the imported helpers referenced for type-checking clarity (the page uses showPage via
// modules only); listed here so tree-shaking does not hide a regression in these names.
export const __handlers = { showPage, renderUpdate };
