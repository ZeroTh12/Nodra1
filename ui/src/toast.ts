import { byId } from './dom';

let toastTimer = 0;

/** Shows the bottom notification bar; errors stay up longer and switch their glyph. */
export function toast(text: string, error = false): void {
  const el = byId('toast');
  byId('toastText').textContent = text;
  el.classList.toggle('error', error);
  el.classList.add('on');
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => el.classList.remove('on'), error ? 5000 : 2400);
}
