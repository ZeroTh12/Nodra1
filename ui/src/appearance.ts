import { byId, one, all, rgbToHex } from './dom';
import { t, tf } from './i18n';
import { state } from './store';
import { commit } from './actions';

/** The theme-style tiles preview the icon settings (size, tint, Chameleon) in place. */
export function renderAppearance(): void {
  if (!state) return;
  const settings = state.settings;
  const preview = byId('desktopPreview');
  // A custom theme's base style comes with the host's next state.
  const glass = settings.customTheme
    ? state.styleInUse === 'liquidGlass'
    : settings.themeStyle === 'liquidGlass';
  document.documentElement.classList.toggle('liquid-glass', glass);
  preview.classList.toggle('chameleon', !!settings.icons.chameleon);
  const iconScale: Record<number, number> = { 32: 21, 48: 26, 64: 31, 96: 36 };
  preview.style.setProperty('--preview-icon-size', (iconScale[settings.iconSize] || 26) + 'px');
  preview.style.setProperty(
    '--preview-tint',
    settings.icons.tintRgb ? '#' + rgbToHex(settings.icons.tintRgb) : 'transparent',
  );
  preview.style.setProperty('--preview-tint-strength', String(settings.icons.tintStrength));
  preview.style.setProperty('--preview-title-align', settings.titleAlign || 'left');
}

/** A chosen custom theme takes the place of the style tiles: none of them is checked, and a
 * click on one goes back to that built-in style. */
export function bindThemeStyle(): void {
  if (!state) return;
  const value = state.settings.customTheme ? '' : state.settings.themeStyle || 'fluent';
  all<HTMLInputElement>('input[name=themeStyle]').forEach((radio) => {
    radio.checked = radio.value === value;
    radio.onchange = () => {
      if (!radio.checked || !state) return;
      state.settings.themeStyle = radio.value;
      state.settings.customTheme = null;
      bindCustomTheme();
      commit('themeStyle');
    };
  });
}

type ThemeEntry = string | [string, string];

const labelOf = (entry: ThemeEntry): string => (Array.isArray(entry) ? entry[1] : entry);
const stemOf = (entry: ThemeEntry): string => (Array.isArray(entry) ? entry[0] : entry);

function renderThemeGallery(names: ThemeEntry[]): void {
  const gallery = byId('themeGallery');
  const chip = (value: string, label: string): HTMLButtonElement => {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'theme-chip';
    button.dataset.theme = value;
    button.setAttribute('role', 'radio');
    button.innerHTML = '<span class="sq" aria-hidden="true"></span><span class="tx"></span>';
    (button.lastElementChild as HTMLElement).textContent = label;
    button.onclick = () => {
      const select = byId<HTMLSelectElement>('customTheme');
      select.value = value;
      syncThemeGallery();
      select.dispatchEvent(new Event('change'));
    };
    return button;
  };
  gallery.replaceChildren(chip('', t('无')), ...names.map((e) => chip(stemOf(e), labelOf(e))));
}

function syncThemeGallery(): void {
  const chosen = byId<HTMLSelectElement>('customTheme').value;
  all('#themeGallery .theme-chip').forEach((chip) => {
    chip.setAttribute('aria-checked', String((chip as HTMLElement).dataset.theme === chosen));
  });
}

/** The theme files of the themes folder; a chosen file that is gone stays listed with its error. */
export function bindCustomTheme(): void {
  if (!state) return;
  const select = byId<HTMLSelectElement>('customTheme');
  const chosen = state.settings.customTheme || '';
  const names: ThemeEntry[] = [...((state.customThemes || []) as ThemeEntry[])];
  const stems = names.map(stemOf);
  // A chosen file that is gone stays listed so its error shows next to it.
  if (chosen && !stems.includes(chosen)) names.push([chosen, chosen]);
  // Rebuilt only when the list changed: every host state passes through here, and a rebuild
  // closes the list while it is open. The gallery keeps its own record, because an empty
  // list and an empty <select> look the same.
  const gallery = byId('themeGallery');
  const namesKey = ['', ...names.map((n) => JSON.stringify(n))].join('\n');
  if (
    [...select.options].map((o) => o.value).join('\n') !== namesKey ||
    gallery.dataset.names !== namesKey
  ) {
    select.replaceChildren(
      new Option(t('无'), ''),
      ...names.map((e) => new Option(labelOf(e), stemOf(e))),
    );
    renderThemeGallery(names);
    gallery.dataset.names = namesKey;
  }
  select.value = chosen;
  syncThemeGallery();
  select.onchange = () => {
    if (!state) return;
    state.settings.customTheme = select.value || null;
    bindThemeStyle();
    commit('customTheme');
  };
  const error = byId('customThemeError');
  const message = chosen && state.customThemeError;
  error.hidden = !message;
  error.textContent = message ? tf('主题文件有误，正在使用内置风格：{0}', message) : '';
}

/* ---------------------------------------------------------------- Liquid Glass preview ----------
 * The desktop uses cached native optics. The Liquid Glass tile refracts its backdrop through a
 * generated SVG displacement map, keeping the label and icons crisp (backdrop and content are
 * separate layers). The map is rebuilt only when the plate changes size, and the pixel loop is
 * deferred until after the first paint so opening Settings is not blocked by a preview. */

interface LiquidMap {
  image: SVGFEImageElement;
  size: string;
}

let liquidMap: LiquidMap | null = null;
let liquidDeferred = 0;

export function initLiquidPreview(): void {
  const panel = one<HTMLElement>('.tile-glass .mini-fence');
  if (liquidMap) return;
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('aria-hidden', 'true');
  svg.style.cssText = 'position:absolute;width:0;height:0;pointer-events:none';
  svg.innerHTML = `<defs><filter id="liquid-preview" x="0" y="0" width="100%" height="100%" color-interpolation-filters="sRGB">
      <feImage result="map" preserveAspectRatio="none"/>
      <feDisplacementMap in="SourceGraphic" in2="map" scale="28" xChannelSelector="R" yChannelSelector="G"/>
    </filter></defs>`;
  document.body.append(svg);
  const layer = document.createElement('span');
  layer.className = 'preview-glass';
  layer.setAttribute('aria-hidden', 'true');
  layer.style.filter = 'url(#liquid-preview)';
  panel.prepend(layer);
  const image = svg.querySelector('feImage') as SVGFEImageElement;
  liquidMap = { image, size: '' };
  panel.addEventListener('pointermove', (e) => {
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const rect = panel.getBoundingClientRect();
    panel.style.setProperty(
      '--glass-light-x',
      Math.max(0, Math.min(100, ((e.clientX - rect.left) / rect.width) * 100)) + '%',
    );
  });
  panel.addEventListener('pointerleave', () => panel.style.removeProperty('--glass-light-x'));
  if (typeof ResizeObserver !== 'undefined') {
    new ResizeObserver(() => {
      scheduleLiquidMap();
    }).observe(panel);
  }
  scheduleLiquidMap();
}

/** Schedules the (purely decorative) displacement-map rebuild after the current task. */
export function scheduleLiquidMap(): void {
  if (liquidDeferred) return;
  liquidDeferred = window.setTimeout(() => {
    liquidDeferred = 0;
    const panel = document.querySelector<HTMLElement>('.tile-glass .mini-fence');
    if (panel) updateLiquidMap(panel);
  }, 0);
}

function updateLiquidMap(panel: HTMLElement): void {
  const plateWidth = panel.clientWidth;
  const plateHeight = panel.clientHeight;
  if (!liquidMap || !plateWidth || !plateHeight) return;
  // Capture 20px beyond each edge so outward refraction has actual background to sample.
  const width = plateWidth + 40;
  const height = plateHeight + 40;
  const size = width + ':' + height;
  if (liquidMap.size === size) return;
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(2, Math.ceil(width / 2));
  canvas.height = Math.max(2, Math.ceil(height / 2));
  const context = canvas.getContext('2d');
  if (!context) return;
  const image = context.createImageData(canvas.width, canvas.height);
  const radius = Math.min(16, plateWidth / 2, plateHeight / 2);
  const band = Math.min(16, plateWidth / 2, plateHeight / 2);
  for (let y = 0; y < canvas.height; y++) {
    for (let x = 0; x < canvas.width; x++) {
      const dx = ((x + 0.5) / canvas.width) * width - width / 2;
      const dy = ((y + 0.5) / canvas.height) * height - height / 2;
      const qx = Math.abs(dx) - plateWidth / 2 + radius;
      const qy = Math.abs(dy) - plateHeight / 2 + radius;
      const ox = Math.max(0, qx);
      const oy = Math.max(0, qy);
      const len = Math.hypot(ox, oy);
      const depth = -(len + Math.min(Math.max(qx, qy), 0) - radius);
      const nx = len > 0.001 ? (Math.sign(dx) * ox) / len : qx > qy ? Math.sign(dx) : 0;
      const ny = len > 0.001 ? (Math.sign(dy) * oy) / len : qx > qy ? 0 : Math.sign(dy);
      const t = Math.max(0, Math.min(1, 1 - Math.max(0, depth) / band));
      const bend = t * t * (3 - 2 * t) * 127;
      const offset = (y * canvas.width + x) * 4;
      image.data.set([128 + nx * bend, 128 + ny * bend, 128, 255], offset);
    }
  }
  context.putImageData(image, 0, 0);
  liquidMap.image.setAttribute('href', canvas.toDataURL());
  liquidMap.image.setAttribute('x', '0');
  liquidMap.image.setAttribute('y', '0');
  liquidMap.image.setAttribute('width', String(width));
  liquidMap.image.setAttribute('height', String(height));
  liquidMap.size = size;
}
