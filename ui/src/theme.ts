import type { EffectsMode, Season, SeasonalChoice, UiSettings } from './types';

export const SEASONS: readonly Season[] = ['spring', 'summer', 'autumn', 'winter'];

/** How often the open settings window re-checks the calendar for a season change. */
export const SEASON_POLL_MS = 60_000;

const CHOICES: ReadonlySet<string> = new Set(['auto', 'off', 'spring', 'summer', 'autumn', 'winter']);

/** Local-month meteorological seasons: Mar–May spring, Jun–Aug summer, Sep–Nov autumn, else winter. */
export function seasonForDate(date: Date): Season {
  const month = date.getMonth() + 1;
  if (month >= 3 && month <= 5) return 'spring';
  if (month >= 6 && month <= 8) return 'summer';
  if (month >= 9 && month <= 11) return 'autumn';
  return 'winter';
}

export function parseSeasonalTheme(value: unknown): SeasonalChoice {
  return typeof value === 'string' && CHOICES.has(value) ? (value as SeasonalChoice) : 'auto';
}

export function parseEffects(value: unknown): EffectsMode {
  return value === 'full' || value === 'reduced' ? value : 'auto';
}

let chosen: SeasonalChoice = 'auto';
let effectsChosen: EffectsMode = 'auto';
let shownSeason: Season | null = null;
let pollingStarted = false;
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');

/** The season to show now, or null when the seasonal skin is off. */
export function effectiveSeason(now: Date = new Date()): Season | null {
  if (chosen === 'auto') return seasonForDate(now);
  if (chosen === 'off') return null;
  return chosen;
}

export function resolvedEffects(): 'full' | 'reduced' {
  if (effectsChosen === 'reduced') return 'reduced';
  if (effectsChosen === 'full') return 'full';
  return reducedMotion.matches ? 'reduced' : 'full';
}

function paintSeason(season: Season | null, animate: boolean): void {
  const root = document.documentElement;
  const changed = shownSeason !== season;
  shownSeason = season;
  root.dataset.season = season ?? 'off';
  root.dataset.seasonSource = chosen === 'auto' ? 'auto' : chosen === 'off' ? 'off' : 'manual';
  if (changed && animate) {
    root.classList.remove('season-shift');
    // Reading layout restarts the ambient cross-fade animation.
    void root.offsetWidth;
    root.classList.add('season-shift');
    window.setTimeout(() => root.classList.remove('season-shift'), 900);
  }
}

function paintEffects(): void {
  const root = document.documentElement;
  root.dataset.effectsChoice = effectsChosen;
  root.dataset.effects = resolvedEffects();
}

/** Applies one calendar check: a season change fades in over the existing layout. */
export function refreshSeason(now: Date = new Date()): void {
  paintSeason(effectiveSeason(now), shownSeason !== null);
  paintEffects();
}

/** Called for every host state message (and once at startup with the defaults). */
export function syncUiTheme(ui?: Partial<UiSettings> | null): void {
  chosen = parseSeasonalTheme(ui?.seasonalTheme);
  effectsChosen = parseEffects(ui?.effects);
  const first = shownSeason === null && !document.documentElement.dataset.season;
  paintEffects();
  paintSeason(effectiveSeason(), !first);
  ensurePolling();
}

function ensurePolling(): void {
  if (pollingStarted) return;
  pollingStarted = true;
  // Polling only runs while this page is alive (the settings window is open); closing the
  // window destroys the WebView, so an idle desktop pays nothing for it.
  window.setInterval(() => refreshSeason(), SEASON_POLL_MS);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) refreshSeason();
  });
  window.addEventListener('focus', () => refreshSeason());
  if (typeof reducedMotion.addEventListener === 'function') {
    reducedMotion.addEventListener('change', () => paintEffects());
  }
}

/** Applies the host's light/dark mode and accent (the seasonal skin may override the accent). */
export function applyHostTheme(mode: string, accent?: string): void {
  const root = document.documentElement;
  root.classList.toggle('light', mode === 'light');
  if (!accent) return;
  root.style.setProperty('--host-accent', accent);
  root.style.setProperty('--host-accent-hover', accent + 'E6');
  // --on-accent follows the accent's luminance, not the light/dark mode (design-spec §6.1).
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(accent.slice(i, i + 2), 16) / 255);
  const lin = (c: number) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  const L = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
  const best = 1.05 / (L + 0.05) > (L + 0.05) / 0.05 ? '#000000' : '#ffffff';
  root.style.setProperty('--host-on-accent', best);
}
