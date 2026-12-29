import { byId, esc, one } from './dom';
import { t, tf } from './i18n';
import { state } from './store';
import { send } from './bridge';
import type { AppState, HotkeyCombo } from './types';

const MOD_ALT = 1;
const MOD_CTRL = 2;
const MOD_SHIFT = 4;
const MOD_WIN = 8;

let hkBox: HTMLButtonElement;
let hkKeys: HTMLElement;
let hkWin: HTMLInputElement;
let hkHelp: HTMLElement;
let hkRecording = false;
let hkHeld = 0;
let hkError = '';
let hkQuiet = false;
let hkQuietTimer = 0;

function heldMods(e: KeyboardEvent): number {
  return (
    (e.altKey ? MOD_ALT : 0) |
    (e.ctrlKey ? MOD_CTRL : 0) |
    (e.shiftKey ? MOD_SHIFT : 0) |
    (e.metaKey ? MOD_WIN : 0)
  );
}

function modNames(mods: number): string[] {
  return (
    [
      [MOD_WIN, 'Win'],
      [MOD_CTRL, t('键名\x04Ctrl')],
      [MOD_ALT, 'Alt'],
      [MOD_SHIFT, t('键名\x04Shift')],
    ] as Array<[number, string]>
  )
    .filter(([bit]) => mods & bit)
    .map(([, name]) => name);
}

function keyCaps(keys: string[]): string {
  return keys.map((k) => `<kbd>${esc(k)}</kbd>`).join('');
}

function sameKey(a: HotkeyCombo | null | undefined, b: HotkeyCombo | null | undefined): boolean {
  return !!a && !!b && a.mods === b.mods && a.vk === b.vk;
}

/** A combination another program holds never reaches the page, only its modifiers do: when
 * keys stop arriving during a recording, the help line says the combination may be taken. */
function waitForKeys(on: boolean): void {
  clearTimeout(hkQuietTimer);
  hkQuiet = false;
  if (on) {
    hkQuietTimer = window.setTimeout(() => {
      hkQuiet = true;
      renderPeekHotkey();
    }, 3000);
  }
}

export function renderPeekHotkey(): void {
  const s = state;
  const p = s && s.peekHotkey;
  if (!s || !p) return;
  const on = !!s.settings.peek.enabled;
  const shown = p.active || p.chosen;
  if (!on && hkRecording) stopRecording();
  for (const id of ['peekHotkeyCard', 'peekPresetCard']) {
    byId(id).classList.toggle('disabled', !on);
  }
  hkBox.disabled = hkWin.disabled = !on;
  hkBox.classList.toggle('recording', hkRecording);
  const held = hkHeld | (hkWin.checked ? MOD_WIN : 0);
  hkKeys.innerHTML = !hkRecording
    ? keyCaps(shown.keys)
    : keyCaps(modNames(held)) + `<span class="prompt">${esc(held ? '…' : t('按下组合键…'))}</span>`;
  // The checkbox belongs to the recording; the key caps show whether the shortcut has Win.
  if (!hkRecording) hkWin.checked = false;
  let help = t('点击方框，按下想用的组合键。要用 Win 键，请勾选“包含 Win 键”');
  let tone = '';
  if (hkError) {
    help = hkError;
    tone = 'error';
  } else if (hkRecording && hkQuiet) {
    help = t('没有反应？这个组合键可能已被其他程序占用，请换一个');
    tone = 'caution';
  } else if (hkRecording) {
    help = t('请按下组合键，按 Esc 取消');
  } else if (on && !p.active) {
    help = tf('{0} 和备用的组合都已被占用，请换一个', p.chosen.label);
    tone = 'error';
  } else if (on && !sameKey(p.active, p.chosen)) {
    help = tf('{0} 已被占用，现在使用 {1}', p.chosen.label, p.active!.label);
    tone = 'caution';
  }
  hkHelp.textContent = help;
  hkHelp.className = 's' + (tone ? ' ' + tone : '');
  // Quick choices: one button each, reused so that a refresh keeps the focus on it.
  const presets = byId('peekPresets');
  p.presets.forEach((k, i) => {
    let b = presets.children[i] as HTMLButtonElement | undefined;
    if (!b) {
      b = document.createElement('button');
      b.type = 'button';
      b.onclick = () => {
        hkError = '';
        send({
          type: 'action',
          name: 'setPeekHotkey',
          mods: Number(b!.dataset.mods),
          vk: Number(b!.dataset.vk),
        });
      };
      presets.append(b);
    }
    const btn = b;
    btn.dataset.mods = String(k.mods);
    btn.dataset.vk = String(k.vk);
    btn.textContent = k.keys.join(' + ');
    btn.setAttribute('aria-pressed', String(sameKey(k, shown)));
    btn.disabled = !on;
  });
}

function startRecording(): void {
  if (hkRecording || hkBox.disabled) return;
  hkRecording = true;
  hkHeld = 0;
  hkError = '';
  waitForKeys(false);
  send({ type: 'action', name: 'peekHotkeyRecording', on: true });
  renderPeekHotkey();
}

function stopRecording(): void {
  if (!hkRecording) return;
  hkRecording = false;
  hkHeld = 0;
  hkError = '';
  waitForKeys(false);
  send({ type: 'action', name: 'peekHotkeyRecording', on: false });
  renderPeekHotkey();
}

export function initHotkey(): void {
  hkBox = byId<HTMLButtonElement>('peekHotkey');
  hkKeys = byId('peekHotkeyKeys');
  hkWin = byId<HTMLInputElement>('peekHotkeyWin');
  hkHelp = byId('peekHotkeyHelp');
  hkBox.onclick = startRecording;
  hkBox.addEventListener('blur', stopRecording);
  // Clicking the checkbox while recording must not take the focus away from the box.
  one('.hotkey-win').addEventListener('mousedown', (e) => {
    if (hkRecording) e.preventDefault();
  });
  hkBox.addEventListener('keydown', (e) => {
    if (!hkRecording) return;
    const held = heldMods(e);
    // Tab still moves on; Esc cancels.
    if (e.key === 'Tab' && !held) {
      stopRecording();
      return;
    }
    e.preventDefault();
    if (e.key === 'Escape' && !held) {
      stopRecording();
      return;
    }
    hkHeld = held;
    waitForKeys(true);
    // A modifier starts the next attempt: an error about the previous one no longer applies.
    if (['Control', 'Alt', 'Shift', 'Meta', 'OS', 'AltGraph'].includes(e.key)) {
      hkError = '';
      renderPeekHotkey();
      return;
    }
    if (e.repeat) return;
    // keyCode is the Windows virtual-key code, which RegisterHotKey takes.
    send({
      type: 'action',
      name: 'setPeekHotkey',
      mods: held | (hkWin.checked ? MOD_WIN : 0),
      vk: e.keyCode,
    });
  });
  hkBox.addEventListener('keyup', (e) => {
    if (hkRecording) {
      hkHeld = heldMods(e);
      renderPeekHotkey();
    }
  });
  // Ticking Win starts a recording with it; clearing it during one drops it again.
  hkWin.onchange = () => {
    startRecording();
    renderPeekHotkey();
    hkBox.focus();
  };
}

/** A refused shortcut's message goes once the shortcut or Peek's switch changes. */
export function onStateHotkeyTransition(prev: AppState | null, next: AppState): void {
  if (!prev || !prev.peekHotkey || !next.peekHotkey) return;
  if (
    prev.settings.peek.enabled !== next.settings.peek.enabled ||
    !sameKey(prev.peekHotkey.chosen, next.peekHotkey.chosen)
  ) {
    hkError = '';
  }
}

export function onPeekHotkeyResult(message: { ok?: boolean; text?: string }): void {
  // Saved: recording is over (the host registered the new shortcut). Refused: the page
  // keeps recording and says why.
  hkError = message.ok ? '' : message.text || '';
  if (message.ok) {
    hkRecording = false;
    hkHeld = 0;
    waitForKeys(false);
  }
  renderPeekHotkey();
}
