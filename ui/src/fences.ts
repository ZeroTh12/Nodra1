import { all, byId, esc, keyToggle, one } from './dom';
import { t, tf } from './i18n';
import { state } from './store';
import { send } from './bridge';
import { commit } from './actions';
import { toast } from './toast';
import { showPage, onPageShow } from './nav';
import { fenceOption } from './labels';
import { renderSwatches } from './swatches';
import type { Fence } from './types';

let fenceSel: string | null = null;

const fenceById = (id: string | null): Fence | undefined =>
  (state?.fences || []).find((f) => f.id === id);

const setFence = (id: string, prop: string, value: unknown): void =>
  send({ type: 'setFence', id, prop, value });

function ensureOption(sel: HTMLSelectElement, value: string, label: string): void {
  sel.querySelector('[data-custom]')?.remove();
  if (value && ![...sel.options].some((o) => o.value === value)) {
    const option = new Option(label, value);
    option.dataset.custom = 'true';
    sel.add(option);
  }
}

export function renderFences(): void {
  if (!state) return;
  const sel = byId<HTMLSelectElement>('fenceSel');
  const fences = state.fences || [];
  const options = fences.map((f) => `<option value="${esc(f.id)}">${esc(fenceOption(f))}</option>`).join('');
  if (sel.innerHTML !== options) sel.innerHTML = options;
  if (!fences.some((f) => f.id === fenceSel)) fenceSel = fences.length ? fences[0].id : null;
  sel.value = fenceSel || '';
  sel.onchange = () => {
    fenceSel = sel.value;
    renderFences();
  };
  const f = fenceById(fenceSel);
  byId('fenceBadge').textContent = tf('{0} 个栅栏', fences.length);
  byId('fenceEmpty').style.display = f ? 'none' : '';
  byId('fenceBody').style.display = f ? '' : 'none';
  const hostNote = byId('fenceHostNote');
  hostNote.style.display = f && (f.host || f.tabbed) ? '' : 'none';
  const dot = byId('fenceDot');
  dot.hidden = !(f && f.tint);
  if (f && f.tint) dot.style.background = '#' + f.tint;
  if (!f) return;
  hostNote.textContent = f.host
    ? tf('这是“{0}”中的一个标签页，外观、锁定和自动高度对整组标签页生效', f.host)
    : t('外观、锁定和自动高度对整组标签页生效');
  byId('fencePortalGroup').style.display = f.portal ? '' : 'none';
  byId('fenceHideEmpty').style.display = f.kind === 'inbox' ? '' : 'none';
  byId('fencePortalHeading').textContent = t('栅栏页\x04文件夹');
  const tintSel = one<HTMLSelectElement>('[data-fence=tint]');
  const palette =
    `<option value="">${esc(t('无'))}</option>` +
    (state.tintPalette || [])
      .map((c) => `<option value="${esc(c.hex)}">${esc(t(c.name))}</option>`)
      .join('');
  if (tintSel.innerHTML !== palette) tintSel.innerHTML = palette;
  const tabSel = one<HTMLSelectElement>('[data-fence=tabColor]');
  const tabPalette =
    `<option value="">${esc(t('跟随色调'))}</option>` +
    palette.slice(palette.indexOf('</option>') + 9);
  if (tabSel.innerHTML !== tabPalette) tabSel.innerHTML = tabPalette;
  byId('fenceTintTitleOnly').style.display = f.tint ? '' : 'none';
  byId('fenceTabColor').style.display = f.host || f.tabbed ? '' : 'none';
  all<HTMLElement>('[data-fence]').forEach((el) => {
    const prop = el.dataset.fence || '';
    const cur =
      prop === 'portalNavigate'
        ? !!(f.portal && f.portal.navigate)
        : prop === 'portalTitleIcon'
          ? !!(f.portal && f.portal.titleIcon)
          : (f as unknown as Record<string, unknown>)[prop];
    if (el.classList.contains('toggle')) {
      el.classList.toggle('on', !!cur);
      el.setAttribute('aria-checked', String(!!cur));
      el.onclick = () => {
        const on = !el.classList.contains('on');
        el.classList.toggle('on', on);
        el.setAttribute('aria-checked', String(on));
        setFence(f.id, prop, on);
      };
      keyToggle(el);
    } else if (el.tagName === 'SELECT') {
      const select = el as HTMLSelectElement;
      const value = cur == null ? '' : String(cur);
      if (prop === 'tint' || prop === 'tabColor') ensureOption(select, value, t('自定义 #') + value);
      if (prop === 'titleColor') {
        ensureOption(select, /^[0-9A-F]{6}$/i.test(value) ? value : '', t('自定义 #') + value);
        const tintOption = select.querySelector<HTMLOptionElement>('[value=tint]');
        if (tintOption) tintOption.disabled = !f.tint;
        const help = select.closest('.card')?.querySelector<HTMLElement>('.s');
        if (help) help.hidden = !!f.tint;
      }
      select.value = value;
      select.onchange = () =>
        setFence(
          f.id,
          prop,
          prop === 'iconSize'
            ? Number(select.value)
            : prop === 'tint' || prop === 'tabColor'
              ? select.value || null
              : select.value,
        );
    } else if (el.tagName === 'INPUT') {
      const input = el as HTMLInputElement;
      if (document.activeElement !== input) input.value = cur == null ? '' : String(cur);
      input.onchange = () => {
        const v = input.value.trim();
        if (v && v !== f.title) setFence(f.id, prop, v);
        else input.value = f.title;
      };
      input.onkeydown = (e) => {
        if (e.key === 'Enter') input.blur();
        if (e.key === 'Escape') {
          input.value = f.title;
          input.blur();
        }
      };
    }
  });
  renderSwatches(byId('fenceTintSwatches'), tintSel);
  renderSwatches(byId('fenceTabColorSwatches'), tabSel);
  byId('fenceDock').onclick = () => {
    setFence(f.id, 'dockTop', null);
    toast(t('已停靠到屏幕顶部'));
  };
  ringFence();
}

/** While 「栅栏」 is open, the fence it edits wears the desktop's selection ring. */
export function ringFence(): void {
  send({
    type: 'ringFence',
    id: byId('page-fences').classList.contains('on') ? fenceSel : null,
  });
}

export function showFence(id: string): void {
  fenceSel = id;
  showPage('fences');
  if (state) renderFences();
  byId('fenceSel').focus({ preventScroll: true });
}

export function initFences(): void {
  onPageShow(() => ringFence());
}
