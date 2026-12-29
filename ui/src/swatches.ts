import { byId, esc, hexToRgb, rgbToHex } from './dom';
import { t } from './i18n';
import { state } from './store';
import { commit } from './actions';

/** Colour choices render as swatches; the hidden select stays the single source of truth.
 * Buttons are reused per colour so a host refresh never takes focus away from the swatch. */
export function renderSwatches(group: HTMLElement, select: HTMLSelectElement): void {
  const existing = new Map<string, HTMLButtonElement>();
  for (const child of Array.from(group.children)) {
    const b = child as HTMLButtonElement;
    existing.set(b.dataset.value ?? '', b);
  }
  const values = new Set([...select.options].map((o) => o.value));
  for (const [value, b] of existing) if (!values.has(value)) b.remove();
  [...select.options].forEach((o, i) => {
    let b = existing.get(o.value);
    if (!b) {
      const value = o.value;
      b = document.createElement('button');
      b.type = 'button';
      b.className = 'swatch' + (value ? '' : ' none');
      b.dataset.value = value;
      b.setAttribute('role', 'radio');
      if (value) b.style.setProperty('--swatch', '#' + value);
      b.onclick = () => {
        if (select.value === value) return;
        select.value = value;
        syncSwatches(group, select);
        select.dispatchEvent(new Event('change'));
      };
    }
    const target = b;
    if (group.children[i] !== target) group.insertBefore(target, group.children[i] || null);
    target.setAttribute('aria-label', o.textContent || '');
    target.title = o.textContent || '';
  });
  group.onkeydown = (e: KeyboardEvent) => {
    const step = ({ ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 } as Record<string, number>)[
      e.key
    ];
    if (!step) return;
    e.preventDefault();
    const items = Array.from(group.children) as HTMLElement[];
    const i = items.indexOf(document.activeElement as HTMLElement);
    const next = items[(i + step + items.length) % items.length];
    next.focus();
    next.click();
  };
  syncSwatches(group, select);
}

export function syncSwatches(group: HTMLElement, select: HTMLSelectElement): void {
  for (const child of Array.from(group.children)) {
    const b = child as HTMLElement;
    const on = b.dataset.value === select.value;
    b.setAttribute('aria-checked', String(on));
    b.tabIndex = on ? 0 : -1;
  }
}

export function bindIconTint(): void {
  if (!state) return;
  const sel = byId<HTMLSelectElement>('iconTint');
  const str = byId<HTMLSelectElement>('iconTintStrength');
  const tint = rgbToHex(state.settings.icons.tintRgb);
  sel.querySelector('[data-custom]')?.remove();
  if (tint && ![...sel.options].some((o) => o.value === tint)) {
    const option = new Option(t('自定义 #') + tint, tint);
    option.dataset.custom = 'true';
    sel.add(option);
  }
  sel.value = tint;
  const enableStrength = (on: boolean) => {
    str.disabled = !on;
    str.closest('.card')?.classList.toggle('disabled', !on);
  };
  enableStrength(!!tint);
  const s = state.settings.icons.tintStrength;
  str.value = s < 0.5 ? '0.35' : s < 0.75 ? '0.6' : '0.9';
  sel.onchange = () => {
    if (!state) return;
    state.settings.icons.tintRgb = sel.value ? hexToRgb(sel.value) : null;
    enableStrength(!!sel.value);
    commit('icons');
  };
  str.onchange = () => {
    if (!state) return;
    state.settings.icons.tintStrength = Number(str.value);
    commit('icons');
  };
  renderSwatches(byId('iconTintSwatches'), sel);
}

/** 「栅栏间距」 slider. The <select> is still the single data source (it is what `bindAll`
 * binds and what the host round-trips through `patchSettings`); this only mirrors it onto a
 * continuous 0–64 px range so the user is not limited to the seven preset buckets. */
export function bindGapSlider(): void {
  if (!state) return;
  const range = document.getElementById('gapRange') as HTMLInputElement | null;
  const out = document.getElementById('gapValue') as HTMLOutputElement | null;
  const sel = document.getElementById('gapSelect') as HTMLSelectElement | null;
  if (!range || !sel || !out) return;
  const paint = () => {
    const v = sel.value || '0';
    range.value = v;
    range.setAttribute('aria-valuetext', t(v + ' px'));
    out.textContent = t(v + ' px');
  };
  const ensureValueOption = (value: string) => {
    sel.querySelector('[data-custom]')?.remove();
    if (value !== '' && ![...sel.options].some((o) => o.value === value)) {
      const option = new Option(value + ' px', value);
      option.dataset.custom = 'true';
      sel.add(option);
    }
  };
  const current = String(state.settings.snapping.gapPx ?? 8);
  ensureValueOption(current);
  sel.value = current;
  paint();
  // One `patchSettings` per animation frame: dragging fires `input` dozens of times, and each
  // commit is a WebView2 IPC round-trip.
  let raf = 0;
  range.oninput = () => {
    ensureValueOption(range.value);
    sel.value = range.value;
    paint();
    if (raf) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      if (!state) return;
      const v = Number(sel.value);
      state.settings.snapping.gapPx = v;
      commit('snapping.gapPx');
    });
  };
  sel.addEventListener('change', () => {
    ensureValueOption(sel.value);
    paint();
  });
}

/** Escapes values inserted inside generated HTML snippets. */
export { esc };
