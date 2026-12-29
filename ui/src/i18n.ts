/** Thin typed facade over the shared `ui/i18n.js` runtime injected before this bundle. */
export const i18n = window.PecoFenceI18n;

export function t(source: string): string {
  return i18n.text(source);
}

export function tf(source: string, ...args: unknown[]): string {
  return i18n.format(source, ...args);
}
