/** Shared shapes of the JSON host bridge and the page's own DOM helpers. */

export interface UiSettings {
  /** 自动 / 关闭 / 指定季节，写入 config.json 的 ui.seasonalTheme。 */
  seasonalTheme: SeasonalChoice;
  /** 自动 / 完整 / 精简，写入 config.json 的 ui.effects。 */
  effects: EffectsMode;
}

export type Season = 'spring' | 'summer' | 'autumn' | 'winter';
export type SeasonalChoice = 'auto' | 'off' | Season;
export type EffectsMode = 'auto' | 'full' | 'reduced';

export interface IconSettings {
  tintRgb: number[] | null;
  tintStrength: number;
  chameleon: boolean;
  shortcutArrows: boolean;
}

export interface RollUpSettings {
  hoverPeek: boolean;
  clickToExpand: boolean;
  pushNeighbors: boolean;
  titleOnHover: boolean;
  hideInactiveScrollbar: boolean;
  switchTabOnHover: boolean;
  hideCountAndChevron: boolean;
  edgeHide: boolean;
}

export interface SnapSettings {
  enabled: boolean;
  gapPx: number;
  sizeToCells: boolean;
  guideLines: boolean;
}

export interface PeekSettings {
  enabled: boolean;
  dim: boolean;
  hotkey: string;
  customHotkey: string | null;
}

export interface Settings {
  language: string;
  autostart: boolean;
  hideRealIcons: boolean;
  hideInboxWhenIconsShown: boolean;
  offerNewFence: boolean;
  hoverName?: boolean;
  quickHide: { enabled: boolean };
  showDesktop: string;
  theme: string;
  themeStyle: string;
  customTheme: string | null;
  labelColor: string;
  titleAlign: string;
  tabBar: string;
  iconSize: number;
  icons: IconSettings;
  rollUp: RollUpSettings;
  selection: { clearOnLeave: boolean };
  snapping: SnapSettings;
  peek: PeekSettings;
  ui: UiSettings;
}

export interface Cond {
  cond: string;
  value: unknown;
}

export interface RuleTarget {
  fence?: string;
}

export interface Rule {
  id: string;
  name: string;
  enabled: boolean;
  target: 'inbox' | RuleTarget;
  allOf: Cond[];
  priorityClass?: string;
  template?: string;
}

export interface RulesState {
  keepUpdated: boolean;
  defaultTarget?: string;
  unmatched: string;
  list: Rule[];
}

export interface Fence {
  id: string;
  title: string;
  kind: 'virtual' | 'inbox' | 'portal' | string;
  host: string | null;
  tabbed?: boolean;
  iconSize: number;
  spacing: string;
  autoHeight: boolean;
  locked: boolean;
  excludeFromQuickHide: boolean;
  opacity: string;
  tint: string | null;
  tintTitleOnly?: boolean;
  tabColor?: string | null;
  titleColor: string;
  titleSize: string;
  titleOnHover: string;
  hideWhenEmpty?: boolean;
  portal: { navigate: boolean; titleIcon: boolean } | null;
}

export interface Snapshot {
  id: string;
  name: string;
  date: string;
  fenceCount: number;
  ts?: number;
}

export interface Backup {
  name: string;
  path: string;
}

export interface Monitor {
  id: string;
  label: string;
}

export interface TintOption {
  name: string;
  hex: string;
}

export interface UpdateInfo {
  state: string;
  version: string;
  edition: string;
  hasSetup: boolean;
}

export interface HotkeyCombo {
  mods: number;
  vk: number;
  keys: string[];
  label: string;
}

export interface PeekHotkey {
  chosen: HotkeyCombo;
  active: HotkeyCombo | null;
  presets: HotkeyCombo[];
}

export interface FeedbackInfo {
  url: string;
  app: string;
  language: string;
  crashed?: boolean;
  system: Record<string, string>;
  log: string;
}

export interface AppState {
  type: 'state';
  locale: string;
  translations: Record<string, string>;
  settings: Settings;
  rules: RulesState;
  fences: Fence[];
  snapshots: Snapshot[];
  backups: Backup[];
  monitors: Monitor[];
  tintPalette: TintOption[];
  version: string;
  storeEdition?: boolean;
  configPath: string;
  memoryMb: number;
  itemCount: number;
  themeMode: string;
  accent?: string;
  styleInUse?: string;
  customThemes?: Array<string | [string, string]>;
  customThemeError?: string | null;
  update?: UpdateInfo | null;
  peekHotkey?: PeekHotkey;
  desktopIconsHidden?: boolean;
  crashed?: boolean;
}

export interface WebViewMessageEventLike {
  data: unknown;
}

export interface WebViewBridge {
  postMessage(message: unknown): void;
  addEventListener(type: 'message', handler: (event: WebViewMessageEventLike) => void): void;
}

export interface I18nApi {
  text(source: string): string;
  format(source: string, ...args: unknown[]): string;
  set(locale?: string, catalog?: Record<string, string>): boolean;
  capture(root: Document | Element): () => void;
}

declare global {
  interface Window {
    PecoFenceI18n: I18nApi;
    PECOFENCE_LOCALE?: { locale?: string; translations?: Record<string, string> };
    chrome?: { webview?: WebViewBridge };
  }
}
