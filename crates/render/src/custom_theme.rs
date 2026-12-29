//! Custom themes v2: a TOML file in the configuration's `themes` folder that *defines* a look
//! instead of patching a built-in one.
//!
//! The file has five sections — `[meta]`, `[colors]`, `[material]`, `[motion]`, `[background]`.
//! Every field is optional: an omitted key takes the default, so a theme that states only
//! `[colors]` still renders a complete fence.
//!
//! Values are read one key at a time out of a TOML table, which is what makes the failure
//! policy possible:
//! - **unknown keys** are ignored with a warning (forward compatibility: a theme written for a
//!   future Nodra must still load),
//! - **wrong types** fall back to that field's default with a warning, without failing the file,
//! - **out-of-range numbers** are clamped with a warning,
//! - a file that is not valid TOML, or that is not version 2, is rejected outright and the
//!   caller keeps the theme it already shows. Nothing is ever half-applied.
//!
//! This module is the one place where a colour literal becomes a colour; the scan that keeps
//! render code free of hard-coded colours exempts only the parser below.

use crate::theme::{Ink, ShadowOverride, Theme, ThemeMode};
use pecofence_core::ThemeStyle;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use windows_canvas::ColorF;

/// The only format version this parser accepts. A file without it, or with another value, is
/// from before the rework and must be rewritten by its author rather than guessed at.
pub const VERSION: i64 = 2;
/// Micro-animations may not cycle faster than this (slow is one of the three rules).
pub const MOTION_FLOOR_MS: f32 = 4000.0;
/// A background may not visibly drift faster than this.
pub const DRIFT_FLOOR_S: f32 = 30.0;
/// The opacity ceiling every animation must respect (faint is another).
pub const MAX_ALPHA_CEILING: f32 = 0.3;
/// The grain may not pass five percent.
pub const GRAIN_CEILING: f32 = 0.05;
/// Liquid Glass themes carry the theme's panel gradient only as a translucent tint over the
/// clear refracted wallpaper: this fraction keeps the glass see-through instead of a painted
/// slab.
pub const GLASS_PANEL_GRADIENT: f32 = 0.30;
/// Upper bound of `[background].flake_count` (near + mid + far layers seed a bit more than the
/// stated number, so 360 keeps a dense snowfall while staying inside the GPU sprite budget).
pub const MAX_FLAKE_COUNT: f32 = 360.0;

// ---------------------------------------------------------------- validated theme

/// A validated theme: colours are `ColorF`s and numbers are clamped, so a draw reads it
/// without checking anything.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomTheme {
    pub meta: Meta,
    pub colors: ThemeColors,
    pub material: Material,
    pub motion: Motion,
    pub background: Background,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeColors {
    pub base: ColorF,
    pub surface: ColorF,
    pub surface_elevated: ColorF,
    pub surface_hover: ColorF,
    pub border: ColorF,
    pub border_active: ColorF,
    pub accent: ColorF,
    pub accent_bright: ColorF,
    pub accent_glow: ColorF,
    pub text_primary: ColorF,
    pub text_secondary: ColorF,
    pub text_disabled: ColorF,
    pub icon_stroke: ColorF,
    pub selection: ColorF,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub panel_gradient_top: ColorF,
    pub panel_gradient_bottom: ColorF,
    pub grain_opacity: f32,
    pub top_highlight: ColorF,
    pub shadow: ColorF,
    pub corner_radius_px: f32,
    pub blur_px: f32,
    /// The richer material pass: icon tiles, an interior wash, an inner edge glow and a rim
    /// that lights up with focus. Off by default so a theme is only as elaborate as it asks
    /// to be — the capability lives in the renderer, the theme opts in.
    pub decor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub enabled: bool,
    pub breath_ms: f32,
    pub shimmer_ms: f32,
    pub drift_s: f32,
    pub max_alpha: f32,
    pub respect_reduced_motion: bool,
}

impl Motion {
    /// Whether anything may animate: the theme's switch **and** the system's reduced-motion
    /// preference when the theme honours it (shipping `respect_reduced_motion = false` is
    /// forbidden, but a hand-edited file could still say it).
    pub fn is_active(&self, system_reduced_motion: bool) -> bool {
        self.enabled && !(self.respect_reduced_motion && system_reduced_motion)
    }
    /// The breathing period, or `None` when off or under the four-second floor.
    pub fn breath(&self, system_reduced_motion: bool) -> Option<u32> {
        let active = self.is_active(system_reduced_motion) && self.breath_ms >= MOTION_FLOOR_MS;
        active.then_some(self.breath_ms as u32)
    }
    /// The hover shimmer duration, or `None` when off.
    pub fn shimmer(&self, system_reduced_motion: bool) -> Option<u32> {
        let active = self.is_active(system_reduced_motion) && self.shimmer_ms > 0.0;
        active.then_some(self.shimmer_ms as u32)
    }
    /// The background drift period, or `None` when off or under the thirty-second floor.
    pub fn drift(&self, system_reduced_motion: bool) -> Option<f32> {
        let active = self.is_active(system_reduced_motion) && self.drift_s >= DRIFT_FLOOR_S;
        active.then_some(self.drift_s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Background {
    pub kind: BackgroundKind,
    pub layer1: ColorF,
    pub layer2: ColorF,
    /// `kind = "snow"` only: how many crystal flakes seed the three depth layers (near, mid and
    /// far all draw crystals). 0 draws no snow.
    pub flake_count: u16,
    /// `kind = "snow"` only: a multiplier on the fall speed (1.0 is the authored pace).
    pub fall_speed: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundKind {
    None,
    Drift,
    Aurora,
    Ink,
    Snow,
}

// ---------------------------------------------------------------- warnings

/// The warnings one file produced, reported together at the end rather than stopping at the
/// first problem: a theme author wants the whole list.
#[derive(Default)]
struct Warnings(Vec<String>);

impl Warnings {
    fn push(&mut self, message: impl Into<String>) {
        self.0.push(message.into());
    }
    fn flush(&self, id: &str) {
        for w in &self.0 {
            // Passed as a field, not formatted in: the log scanner keeps message text
            // constant so a shareable log cannot carry a theme file's own words.
            tracing::warn!(theme = id, warning = w.as_str(), "theme file warning");
        }
    }
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

// ---------------------------------------------------------------- raw sections

/// One TOML section as written in the file. Missing sections are empty; keys this build does
/// not know stay in the map and are reported once.
type Table = BTreeMap<String, toml::Value>;

/// The parsed file, before validation.
struct Raw {
    meta: Table,
    colors: Table,
    material: Table,
    motion: Table,
    background: Table,
    unknown_sections: Vec<String>,
}

impl Raw {
    fn parse(text: &str) -> Result<Self, String> {
        let mut map: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
        // `take` moves a section out, leaving nothing behind for the unknown-key check.
        let mut take_section = |name: &str| -> Table {
            match map.remove(name) {
                Some(toml::Value::Table(t)) => t.into_iter().collect(),
                Some(other) => {
                    // A section written as a bare value (`colors = 1`) is a type error, not a
                    // reason to reject the file: treat it as empty and keep the defaults.
                    let _ = other;
                    Table::new()
                }
                None => Table::new(),
            }
        };
        let meta = take_section("meta");
        let colors = take_section("colors");
        let material = take_section("material");
        let motion = take_section("motion");
        let background = take_section("background");
        Ok(Self {
            meta,
            colors,
            material,
            motion,
            background,
            unknown_sections: map.keys().cloned().collect(),
        })
    }
}

// ---------------------------------------------------------------- key readers

const COLORS_KEYS: &[&str] = &[
    "base",
    "surface",
    "surface_elevated",
    "surface_hover",
    "border",
    "border_active",
    "accent",
    "accent_bright",
    "accent_glow",
    "text_primary",
    "text_secondary",
    "text_disabled",
    "icon_stroke",
    "selection",
];
const MATERIAL_KEYS: &[&str] = &[
    "panel_gradient_top",
    "panel_gradient_bottom",
    "grain_opacity",
    "top_highlight",
    "shadow",
    "corner_radius_px",
    "blur_px",
    "decor",
];
const MOTION_KEYS: &[&str] = &[
    "enabled",
    "breath_ms",
    "shimmer_ms",
    "drift_s",
    "max_alpha",
    "respect_reduced_motion",
];
const BACKGROUND_KEYS: &[&str] = &["kind", "layer1", "layer2", "flake_count", "fall_speed"];
const META_KEYS: &[&str] = &["version", "id", "name", "scheme", "description"];

/// Reads typed values out of one section, reporting unknown keys and wrong types.
struct Section<'a> {
    name: &'a str,
    table: &'a Table,
    warn: &'a mut Warnings,
}

impl<'a> Section<'a> {
    fn new(name: &'a str, table: &'a Table, warn: &'a mut Warnings) -> Self {
        Self { name, table, warn }
    }

    /// Warns about every key this build does not read. Called after the known keys have been
    /// consumed by the caller's `match`, so it inspects the whole table against the known list.
    fn reject_unknown(&mut self, known: &[&str]) {
        for key in self.table.keys() {
            if !known.contains(&key.as_str()) {
                self.warn
                    .push(format!("未知配置项 [{}].{key}，已忽略", self.name));
            }
        }
    }

    fn string(&mut self, key: &str) -> Option<String> {
        match self.table.get(key) {
            None => None,
            Some(toml::Value::String(s)) => Some(s.trim().to_string()),
            Some(other) => {
                self.wrong_type(key, other, "文本");
                None
            }
        }
    }

    fn integer(&mut self, key: &str) -> Option<i64> {
        match self.table.get(key) {
            None => None,
            Some(toml::Value::Integer(v)) => Some(*v),
            Some(other) => {
                self.wrong_type(key, other, "整数");
                None
            }
        }
    }

    fn flag(&mut self, key: &str) -> Option<bool> {
        match self.table.get(key) {
            None => None,
            Some(toml::Value::Boolean(v)) => Some(*v),
            Some(other) => {
                self.wrong_type(key, other, "true/false");
                None
            }
        }
    }

    fn number(&mut self, key: &str) -> Option<f32> {
        match self.table.get(key) {
            None => None,
            Some(toml::Value::Float(v)) => Some(*v as f32),
            Some(toml::Value::Integer(v)) => Some(*v as f32),
            Some(other) => {
                self.wrong_type(key, other, "数字");
                None
            }
        }
    }

    /// A colour token: the file's value when it parses, else `default`. `default` is passed in
    /// already rendered, so the caller decides what "unset" means for that token.
    fn color(&mut self, key: &str, default: ColorF) -> ColorF {
        match self.table.get(key) {
            None => default,
            Some(toml::Value::String(s)) => match ThemeV2::parse_color(s) {
                Some(c) => c,
                None => {
                    self.warn.push(format!(
                        "[{}].{key} 不是合法颜色值 \"{s}\"，已使用默认值",
                        self.name
                    ));
                    default
                }
            },
            Some(other) => {
                let kind = other.type_str();
                self.warn.push(format!(
                    "[{}].{key} 应为颜色文本，实际为 {kind}，已使用默认值",
                    self.name
                ));
                default
            }
        }
    }

    fn wrong_type(&mut self, key: &str, value: &toml::Value, expected: &str) {
        let kind = value.type_str();
        self.warn.push(format!(
            "[{}].{key} 应为{expected}，实际为 {kind}，已使用默认值",
            self.name
        ));
    }

    /// A number clamped into `range`, warning when it had to be moved.
    fn clamped(&mut self, key: &str, default: f32, range: std::ops::RangeInclusive<f32>) -> f32 {
        let Some(v) = self.number(key) else {
            return default;
        };
        if range.contains(&v) {
            return v;
        }
        let c = v.clamp(*range.start(), *range.end());
        self.warn.push(format!(
            "[{}].{key} {v} 超出 {}–{} 范围，已限制为 {c}",
            self.name,
            range.start(),
            range.end()
        ));
        c
    }
}

// ---------------------------------------------------------------- ThemeV2

thread_local! {
    /// Parsed themes by (byte length, text hash). Small bounded memo: theme files are a few
    /// kilobytes, while a TOML parse plus validation allocates the whole field tree.
    static PARSE_CACHE: RefCell<HashMap<(usize, u64), Result<CustomTheme, String>>> =
        RefCell::new(HashMap::new());
}

/// The file format's entry point.
pub struct ThemeV2;

impl ThemeV2 {
    /// Parses and validates. `Ok` carries a usable theme; `Err` is a message for the log and
    /// the settings page — the caller keeps whatever it was showing.
    ///
    /// Results are memoised by the normalised theme text: the loader lists the theme folder and
    /// reloads the active theme on every settings push, and re-running the TOML table walk for
    /// unchanged files was pure duplicated work. An edited file has a different text key, so
    /// hot reload still sees it immediately.
    pub fn parse(text: &str) -> Result<CustomTheme, String> {
        // Notepad and other editors may start the file with a byte order mark.
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.len().hash(&mut hasher);
        text.hash(&mut hasher);
        let key = (text.len(), hasher.finish());
        if let Some(cached) = PARSE_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
            return cached;
        }
        let result = Raw::parse(text).and_then(Raw::validate);
        PARSE_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.len() >= 64 {
                cache.clear();
            }
            cache.insert(key, result.clone());
        });
        result
    }

    /// Parses a colour written as `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(r, g, b)` or
    /// `rgba(r, g, b, a)`; `None` when it is none of those.
    pub fn parse_color(text: &str) -> Option<ColorF> {
        let t = text.trim();
        if let Some(rest) = t.strip_prefix('#') {
            return hex_color(rest);
        }
        let inner = t
            .strip_prefix("rgba(")
            .or_else(|| t.strip_prefix("rgb("))?
            .strip_suffix(')')?;
        let mut parts = inner.split(',');
        let r = byte(parts.next()?)?;
        let g = byte(parts.next()?)?;
        let b = byte(parts.next()?)?;
        let a = match parts.next() {
            Some(v) => {
                let a: f32 = v.trim().parse().ok()?;
                if !(0.0..=1.0).contains(&a) {
                    return None;
                }
                (a * 255.0).round() as u8
            }
            None => 255,
        };
        if parts.next().is_some() {
            return None;
        }
        Some(ColorF::from_rgba8(r, g, b, a))
    }
}

fn byte(text: &str) -> Option<u8> {
    let v: f32 = text.trim().parse().ok()?;
    (0.0..=255.0).contains(&v).then_some(v.round() as u8)
}

fn hex_color(digits: &str) -> Option<ColorF> {
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let pair = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    match digits.len() {
        3 => {
            let single = |i: usize| {
                u8::from_str_radix(&digits[i..i + 1], 16)
                    .ok()
                    .map(|v| v * 17)
            };
            Some(ColorF::from_rgba8(single(0)?, single(1)?, single(2)?, 0xFF))
        }
        6 | 8 => {
            let a = if digits.len() == 8 { pair(6)? } else { 0xFF };
            Some(ColorF::from_rgba8(pair(0)?, pair(2)?, pair(4)?, a))
        }
        _ => None,
    }
}

impl Raw {
    fn validate(self) -> Result<CustomTheme, String> {
        let mut warn = Warnings::default();
        // Version first: a file from the old format must not be read as "all defaults".
        let mut meta = Section::new("meta", &self.meta, &mut warn);
        meta.reject_unknown(META_KEYS);
        let version = meta.integer("version").unwrap_or(0);
        if version != VERSION {
            return Err(format!(
                "该主题文件版本为 {version}，当前只支持版本 {VERSION}；请按新格式重写"
            ));
        }
        let id = meta.string("id").unwrap_or_default();
        if id.trim().is_empty() {
            return Err("[meta] 缺少必填项 id".into());
        }
        let scheme = meta.string("scheme").unwrap_or_else(|| "dark".into());
        let name = meta
            .string("name")
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| id.clone());
        let description = meta.string("description").unwrap_or_default();

        let dark = !scheme.eq_ignore_ascii_case("light");
        // The built-in style of this scheme supplies every token the file leaves out, so a
        // partial theme renders a complete fence rather than a half-coloured one.
        let fallback = if dark { Theme::dark() } else { Theme::light() };
        let colors = resolve_colors(&self.colors, &fallback, &mut warn);
        let material = resolve_material(&self.material, colors, &mut warn);
        let motion = resolve_motion(&self.motion, &mut warn);
        let background = resolve_background(&self.background, &mut warn);
        for section in &self.unknown_sections {
            warn.push(format!("未知的顶层配置段 [{section}]，已忽略"));
        }
        if !warn.is_empty() {
            warn.flush(&id);
        }
        Ok(CustomTheme {
            meta: Meta {
                id,
                name,
                dark,
                description,
            },
            colors,
            material,
            motion,
            background,
        })
    }
}

fn resolve_colors(table: &Table, fallback: &Theme, warn: &mut Warnings) -> ThemeColors {
    let mut s = Section::new("colors", table, warn);
    s.reject_unknown(COLORS_KEYS);
    let accent = s.color("accent", fallback.accent);
    ThemeColors {
        base: s.color("base", fallback.solid_fill),
        surface: s.color("surface", fallback.solid_fill),
        surface_elevated: s.color("surface_elevated", fallback.title_fill),
        surface_hover: s.color("surface_hover", fallback.subtle_hover),
        border: s.color("border", fallback.stroke),
        // The active border is a point colour: the accent, unless the file names one.
        border_active: s.color("border_active", with_alpha(accent, 0x59)),
        accent,
        accent_bright: s.color("accent_bright", accent),
        accent_glow: s.color("accent_glow", with_alpha(accent, 0x33)),
        text_primary: s.color("text_primary", fallback.text_primary),
        text_secondary: s.color("text_secondary", fallback.text_secondary),
        text_disabled: s.color("text_disabled", fallback.text_tertiary),
        icon_stroke: s.color("icon_stroke", accent),
        selection: s.color("selection", fallback.selection_fill),
    }
}

fn resolve_material(table: &Table, colors: ThemeColors, warn: &mut Warnings) -> Material {
    let mut s = Section::new("material", table, warn);
    s.reject_unknown(MATERIAL_KEYS);
    // The three material pieces default to each other, so a theme that states only `surface`
    // still gets a gradient, a highlight and a shadow.
    let top = s.color("panel_gradient_top", colors.surface_elevated);
    let bottom = s.color("panel_gradient_bottom", colors.surface);
    let highlight = s.color("top_highlight", ColorF::from_rgba8(255, 255, 255, 10));
    let shadow = s.color("shadow", ColorF::from_rgba8(0, 0, 0, 115));
    let grain = s.clamped("grain_opacity", 0.0, 0.0..=GRAIN_CEILING);
    let corner_radius_px = s.clamped("corner_radius_px", 14.0, 8.0..=20.0);
    let blur_px = s.clamped("blur_px", 0.0, 0.0..=32.0);
    Material {
        panel_gradient_top: top,
        panel_gradient_bottom: bottom,
        grain_opacity: grain,
        top_highlight: highlight,
        shadow,
        corner_radius_px,
        blur_px,
        decor: s.flag("decor").unwrap_or(false),
    }
}

fn resolve_motion(table: &Table, warn: &mut Warnings) -> Motion {
    let mut s = Section::new("motion", table, warn);
    s.reject_unknown(MOTION_KEYS);
    let enabled = s.flag("enabled").unwrap_or(true);
    let respect_reduced_motion = s.flag("respect_reduced_motion").unwrap_or(true);
    let breath_ms = slow_period(
        &mut s,
        "breath_ms",
        MOTION_FLOOR_MS,
        "呼吸周期不足 4 秒，已停用",
    );
    let shimmer_ms = s.clamped("shimmer_ms", 0.0, 300.0..=900.0);
    let drift_s = slow_period(
        &mut s,
        "drift_s",
        DRIFT_FLOOR_S,
        "背景漂移不足 30 秒，已停用",
    );
    // Clamp and warn rather than fail: a theme that asked for 0.5 gets the ceiling.
    let raw_alpha = s.number("max_alpha");
    let max_alpha = match raw_alpha {
        None => MAX_ALPHA_CEILING,
        Some(v) if v > MAX_ALPHA_CEILING => {
            warn.push(format!(
                "[motion].max_alpha {v} 超过动效不透明度上限，已限制为 {MAX_ALPHA_CEILING}"
            ));
            MAX_ALPHA_CEILING
        }
        Some(v) => v.clamp(0.0, MAX_ALPHA_CEILING),
    };
    Motion {
        enabled,
        breath_ms,
        shimmer_ms,
        drift_s,
        max_alpha,
        respect_reduced_motion,
    }
}

/// A slow animation period: zero stays zero (off), anything under the floor becomes zero
/// rather than running fast — a fast breath is exactly the flicker the rules forbid.
fn slow_period(s: &mut Section<'_>, key: &str, floor: f32, message: &str) -> f32 {
    let Some(v) = s.number(key) else {
        return 0.0;
    };
    if v <= 0.0 {
        return 0.0;
    }
    if v < floor {
        s.warn.push(format!("[{}].{key} {v}：{message}", s.name));
        return 0.0;
    }
    v
}

fn resolve_background(table: &Table, warn: &mut Warnings) -> Background {
    // The kind is matched after the section reader is done with, so its warning can go
    // through the same list without holding a second borrow of it.
    let (kind, layer1, layer2, flake_count, fall_speed, message) = {
        let mut s = Section::new("background", table, warn);
        s.reject_unknown(BACKGROUND_KEYS);
        let raw_kind = s.string("kind");
        let layer1 = s.color("layer1", ColorF::default());
        let layer2 = s.color("layer2", ColorF::default());
        let flake_count = s.clamped("flake_count", 30.0, 0.0..=MAX_FLAKE_COUNT) as u16;
        let fall_speed = s.clamped("fall_speed", 1.0, 0.2..=3.0);
        let (kind, message) = match raw_kind.as_deref().map(str::to_ascii_lowercase) {
            None => (BackgroundKind::None, None),
            Some(k) => match k.as_str() {
                "none" => (BackgroundKind::None, None),
                "drift" => (BackgroundKind::Drift, None),
                "aurora" => (BackgroundKind::Aurora, None),
                "ink" => (BackgroundKind::Ink, None),
                "snow" => (BackgroundKind::Snow, None),
                other => (
                    BackgroundKind::None,
                    Some(format!(
                        "[background].kind \"{other}\" 不是 none/drift/aurora/ink/snow，按 none 处理"
                    )),
                ),
            },
        };
        (kind, layer1, layer2, flake_count, fall_speed, message)
    };
    if let Some(message) = message {
        warn.push(message);
    }
    Background {
        kind,
        layer1,
        layer2,
        flake_count,
        fall_speed,
    }
}

// ---------------------------------------------------------------- application

impl CustomTheme {
    /// `theme` (the built-in style of this scheme, carrying the system accent) rendered with
    /// this file's tokens. Text switches between the two inks the file defines, like a built-in
    /// theme, so a caption stays readable over a bright or a dark wallpaper.
    pub fn apply(&self, theme: Theme, system_accent: [u8; 3]) -> Theme {
        let mut out = self.to_theme(theme);
        out.accent = self.colors.accent;
        out.custom_inks = Some(self.inks(system_accent));
        out
    }

    fn to_theme(&self, mut theme: Theme) -> Theme {
        let c = &self.colors;
        let m = &self.material;
        // The theme's own `scheme` decides the mode too, so a caller that only has the parsed
        // theme (startup, `apply`, a preview) never draws a dark theme's tokens on a light base.
        theme.mode = self.mode();
        let glass = self.base_style() == ThemeStyle::LiquidGlass;
        if glass && !theme.liquid_glass {
            theme = theme.with_liquid_glass();
        }
        theme.solid_fill = c.surface;
        // Clear glass keeps only a whisper of the theme's surface over the refracted wallpaper;
        // a Fluent theme keeps the solid plate tokens the rest of the drawing path expects.
        theme.layer_fill = if glass {
            with_alpha(c.surface_elevated, 0x40)
        } else {
            c.surface
        };
        theme.glass_layer_fill = if glass {
            with_alpha(c.surface_elevated, 0x0C)
        } else {
            with_alpha(c.surface_elevated, 0x40)
        };
        theme.title_fill = c.surface_elevated;
        theme.stroke = c.border;
        theme.drop_highlight = with_alpha(c.accent_glow, 0x14);
        theme.tab_active_fill = if glass {
            with_alpha(c.surface_hover, 0x8C)
        } else {
            with_alpha(c.surface_hover, 0x99)
        };
        theme.text_primary = c.text_primary;
        theme.text_secondary = c.text_secondary;
        theme.text_tertiary = c.text_disabled;
        theme.subtle_hover = c.surface_hover;
        theme.subtle_pressed = c.surface_hover;
        theme.selection_fill = c.selection;
        theme.selection_stroke = with_alpha(c.border_active, 0x99);
        theme.selection_fill_inactive = with_alpha(c.text_primary, 0x1F);
        theme.selection_stroke_inactive = with_alpha(c.text_primary, 0x2E);
        theme.corner_radius = m.corner_radius_px;
        if !glass {
            // Liquid Glass keeps the clear, unblurred wallpaper recipe from `with_liquid_glass`
            // so the GPU refraction bends the desktop itself; Fluent themes carry their own
            // blurred, tinted backdrop recipe.
            theme.material.blur_sigma_dip = m.blur_px;
            theme.material.color = with_alpha(c.surface, 0xCC);
            theme.material.noise = m.grain_opacity;
        }
        theme.shadow = ShadowOverride {
            opacity: Some(m.shadow.a),
            blur: Some(18.0),
            // The specification's single light source: 30° from the top, so the shadow sits
            // below the panel.
            offset: Some(6.0),
        };
        // The material trio: a top-to-bottom gradient, a 1 px inner highlight and the shadow
        // above. `draw_plate` paints these on top of whatever backdrop the fence has, so a
        // custom theme reads as a material even over a plain wallpaper.
        // A glass theme lets the wallpaper show through: the theme's panel gradient stays as a
        // faint icy tint over the refracted lens instead of an opaque coloured slab.
        let glass_gradient = |mut c: ColorF| {
            c.a *= GLASS_PANEL_GRADIENT;
            c
        };
        let gradient = if glass {
            (
                glass_gradient(m.panel_gradient_top),
                glass_gradient(m.panel_gradient_bottom),
            )
        } else {
            (m.panel_gradient_top, m.panel_gradient_bottom)
        };
        theme.panel = crate::theme::PanelMaterial {
            gradient: Some(gradient),
            top_highlight: m.top_highlight,
            // The edge hairline is the accent at low alpha: the one place the theme's gold
            // touches the panel's silhouette, which is what the eye reads as "inlaid". Clear
            // glass has no inlaid line — the GPU lens already lights its own rim.
            edge_line: (!glass && c.accent.a > 0.0).then(|| with_alpha(c.accent, 0x8C)),
            // The glow is the accent glow reserved for the active state.
            glow: (m.decor && c.accent_glow.a > 0.0).then_some(c.accent_glow),
            // A theme that names a border keeps it as the plate rim; otherwise the built-in
            // rim logic stands.
            rim: (c.border.a > 0.0).then_some(c.border),
            rim_active: (m.decor && c.accent.a > 0.0).then(|| with_alpha(c.accent, 0xA6)),
        };
        // The animation budget, resolved here so the window needs no handle on the parsed
        // file. The floors live in `Motion::breath`/`drift`, so a theme asking for a two-second
        // breath contributes nothing rather than a flicker. The system's reduced-motion
        // preference is applied by the window, which is the side that can read it.
        // The interior wash: only `drift` is drawn for now (aurora and ink need their own
        // drawing passes); the colours are the two layers the theme states, which is enough
        // for a slow gold haze. A theme asking for none leaves the panel flat.
        theme.backdrop = match self.background.kind {
            BackgroundKind::Drift if m.decor => crate::theme::ThemeBackdrop {
                layer1: self.background.layer1,
                layer2: self.background.layer2,
            },
            _ => crate::theme::ThemeBackdrop::NONE,
        };
        // The icon tile is built from tokens the theme already states, so the v2 key set is
        // unchanged: the elevated surface lifts the tile off the panel, the border draws its
        // edge and the accent lights it under the pointer.
        // Falling snow is part of the decor pack too: the theme opts into the material pass and
        // then chooses `kind = "snow"`. `layer1` colours the bright near/mid crystals, `layer2`
        // the smaller far crystals; only snowflakes are drawn.
        theme.snow = if self.background.kind == BackgroundKind::Snow && m.decor {
            crate::theme::SnowBackdrop {
                near: self.background.layer1,
                far: self.background.layer2,
                count: self.background.flake_count,
                speed: self.background.fall_speed,
            }
        } else {
            crate::theme::SnowBackdrop::NONE
        };
        theme.tile = if !m.decor {
            crate::theme::TileMaterial::NONE
        } else {
            crate::theme::TileMaterial {
                // The tile must read as lifted OFF the panel, so it is built from the two
                // tokens above the panel's own surface rather than from it: a hover surface
                // on top fading to the elevated one, the same top-lit relationship the panel
                // itself has with the desktop.
                top: c.surface_hover,
                bottom: c.surface_elevated,
                border: with_alpha(c.border, 0x3D),
                border_hover: with_alpha(c.accent, 0x8C),
                highlight: with_alpha(m.top_highlight, 0x59),
                // The snow background turns each icon tile into a static frosted-acrylic glass
                // lens; other decor themes keep the plain rounded tile.
                glass: self.background.kind == BackgroundKind::Snow && m.decor,
                glass_tint: c.icon_stroke,
            }
        };
        theme.motion = crate::theme::ThemeMotion {
            breath_ms: self.motion.breath(false).map_or(0.0, |ms| ms as f32),
            shimmer_ms: self.motion.shimmer(false).map_or(0.0, |ms| ms as f32),
            drift_s: self.motion.drift(false).unwrap_or(0.0),
        };
        theme
    }

    /// The ink for a bright (index 0) and for a dark (index 1) backdrop. The file's own text
    /// tokens describe captions on its own scheme's surface; the opposite ink (a dark plate
    /// over a bright desktop, or clear glass over the other kind of wallpaper, or a fixed
    /// 图标名称颜色) uses the built-in readable light/dark text instead.
    fn inks(&self, system_accent: [u8; 3]) -> [Ink; 2] {
        let make = |mode: ThemeMode| {
            let base = match mode {
                ThemeMode::Light => Theme::light(),
                ThemeMode::Dark => Theme::dark(),
            };
            let mut themed = self.to_theme(base.with_accent(system_accent));
            themed.accent = self.colors.accent;
            if mode != self.mode() {
                themed.text_primary = base.text_primary;
                themed.text_secondary = base.text_secondary;
                themed.text_tertiary = base.text_tertiary;
                themed.control_strong = base.control_strong;
                themed.subtle_hover = base.subtle_hover;
                themed.subtle_pressed = base.subtle_pressed;
            }
            Ink::of(&themed)
        };
        [make(ThemeMode::Light), make(ThemeMode::Dark)]
    }

    /// The built-in style this theme starts from. A snow theme asks for clear glass with
    /// falling crystals, so it runs on the Liquid Glass recipe (refraction at the rim, clear
    /// face showing the wallpaper); other custom themes keep the Fluent plate.
    pub fn base_style(&self) -> ThemeStyle {
        if self.background.kind == BackgroundKind::Snow && self.material.decor {
            ThemeStyle::LiquidGlass
        } else {
            ThemeStyle::Fluent
        }
    }

    /// The scheme as a [`ThemeMode`].
    pub fn mode(&self) -> ThemeMode {
        if self.meta.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    }
}

fn with_alpha(c: ColorF, a: u8) -> ColorF {
    let v = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    ColorF::from_rgba8(v(c.r), v(c.g), v(c.b), a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backdrop::MicaTint;

    fn minimal() -> &'static str {
        r#"
[meta]
version = 2
id = "test"
name = "测试主题"
scheme = "dark"
"#
    }

    #[test]
    fn a_minimal_file_is_a_complete_theme() {
        // Every other field is optional: a file that states only [meta] must still render.
        let theme = ThemeV2::parse(minimal()).expect("minimal theme");
        assert_eq!(theme.meta.id, "test");
        assert!(theme.meta.dark);
        assert_eq!(theme.material.corner_radius_px, 14.0);
        assert_eq!(theme.motion.max_alpha, MAX_ALPHA_CEILING);
        assert_eq!(theme.background.kind, BackgroundKind::None);
        // Unstated colours come from the built-in dark style, not from nothing.
        assert_eq!(theme.colors.surface, Theme::dark().solid_fill);
    }

    #[test]
    fn version_one_and_missing_versions_are_rejected() {
        // The old JSON-era files and any "v1" TOML must not load as an all-default theme.
        for text in [
            "[meta]\nversion = 1\nid = \"old\"\n",
            "[meta]\nid = \"noversion\"\n",
            "[colors]\nbase = \"#101010\"\n",
        ] {
            let error = ThemeV2::parse(text).unwrap_err();
            assert!(error.contains("版本"), "{text} -> {error}");
        }
    }

    #[test]
    fn a_missing_id_is_an_error_but_missing_name_is_not() {
        let error = ThemeV2::parse("[meta]\nversion = 2\n").unwrap_err();
        assert!(error.contains("id"), "{error}");
        let theme = ThemeV2::parse("[meta]\nversion = 2\nid = \"x\"\n").unwrap();
        // The name falls back to the id so a picker row is never blank.
        assert_eq!(theme.meta.name, "x");
    }

    #[test]
    fn wrong_types_fall_back_to_defaults_instead_of_failing() {
        // A number written as text, a colour written as a number and a flag written as text
        // are each a warning, never a rejected file: the theme stays usable.
        let theme = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "typos"

[material]
corner_radius_px = "14"
grain_opacity = true

[colors]
surface = 12

[motion]
enabled = "yes"
"#,
        )
        .expect("wrong types must not reject the file");
        assert_eq!(theme.material.corner_radius_px, 14.0);
        assert_eq!(theme.material.grain_opacity, 0.0);
        assert_eq!(theme.colors.surface, Theme::dark().solid_fill);
        assert!(theme.motion.enabled);
    }

    #[test]
    fn out_of_range_numbers_are_clamped() {
        let theme = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "range"

[material]
grain_opacity = 0.4
corner_radius_px = 99
blur_px = -5

[motion]
max_alpha = 0.9
shimmer_ms = 5000
"#,
        )
        .unwrap();
        assert_eq!(theme.material.grain_opacity, GRAIN_CEILING);
        assert_eq!(theme.material.corner_radius_px, 20.0);
        assert_eq!(theme.material.blur_px, 0.0);
        assert_eq!(theme.motion.max_alpha, MAX_ALPHA_CEILING);
        assert_eq!(theme.motion.shimmer_ms, 900.0);
    }

    #[test]
    fn a_period_under_its_floor_turns_the_animation_off_rather_than_speeding_it_up() {
        // A two-second breath is exactly the flicker the three rules forbid, so it is dropped
        // instead of clamped up to four seconds (which would animate against the author's wish).
        let theme = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "fast"

[motion]
breath_ms = 2000
drift_s = 10
"#,
        )
        .unwrap();
        assert_eq!(theme.motion.breath_ms, 0.0);
        assert_eq!(theme.motion.drift_s, 0.0);
    }

    #[test]
    fn unknown_keys_and_sections_are_ignored() {
        // Forward compatibility: a theme written for a future build still loads here.
        let theme = ThemeV2::parse(
            r##"
[meta]
version = 2
id = "future"
future_field = "ignored"

[colors]
surface = "#16181C"
future_color = "#000000"

[noise]
level = 3
"##,
        )
        .expect("unknown keys must not reject the file");
        assert_eq!(theme.meta.id, "future");
    }

    #[test]
    fn motion_respects_the_theme_switch_and_the_system_preference() {
        let theme = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "motion"
scheme = "dark"

[motion]
enabled = true
breath_ms = 6000
shimmer_ms = 600
drift_s = 45
respect_reduced_motion = true
"#,
        )
        .unwrap();
        // Both on: everything is available.
        assert_eq!(theme.motion.breath(false), Some(6000));
        assert_eq!(theme.motion.shimmer(false), Some(600));
        assert_eq!(theme.motion.drift(false), Some(45.0));
        // The system asks for reduced motion: the theme honours it, so all of it stops.
        assert_eq!(theme.motion.breath(true), None);
        assert_eq!(theme.motion.shimmer(true), None);
        assert_eq!(theme.motion.drift(true), None);
        // The theme switch alone stops it too.
        let off = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "off"
[motion]
enabled = false
breath_ms = 6000
"#,
        )
        .unwrap();
        assert_eq!(off.motion.breath(false), None);
    }

    #[test]
    fn colours_are_read_in_every_documented_form() {
        for (text, want) in [
            ("#A1B2C3", ColorF::from_rgba8(0xA1, 0xB2, 0xC3, 0xFF)),
            ("#A1B2C380", ColorF::from_rgba8(0xA1, 0xB2, 0xC3, 0x80)),
            ("#ABC", ColorF::from_rgba8(0xAA, 0xBB, 0xCC, 0xFF)),
            ("rgb(10, 20, 30)", ColorF::from_rgba8(10, 20, 30, 0xFF)),
            (
                "rgba(10, 20, 30, 0.5)",
                ColorF::from_rgba8(10, 20, 30, 0x80),
            ),
        ] {
            assert_eq!(ThemeV2::parse_color(text), Some(want), "{text}");
        }
        for bad in ["", "10,20,30", "rgba(10,20,30,2)", "#12345", "white"] {
            assert_eq!(ThemeV2::parse_color(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_syntax_error_reports_a_line_instead_of_panicking() {
        let error = ThemeV2::parse("[meta\nversion = 2\n").unwrap_err();
        assert!(!error.is_empty());
    }

    #[test]
    fn a_light_scheme_uses_the_light_defaults() {
        let theme = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "light"
scheme = "light"
"#,
        )
        .unwrap();
        assert!(!theme.meta.dark);
        assert_eq!(theme.mode(), ThemeMode::Light);
        assert_eq!(theme.colors.surface, Theme::light().solid_fill);
    }

    #[test]
    fn the_theme_scheme_wins_over_the_base_theme_mode() {
        // A dark theme applied over a light base (as when Windows is in light mode) must still
        // be dark: its tokens are authored for its own scheme, and the mode drives the text ink,
        // shadow and menu colours.
        let dark = ThemeV2::parse(minimal()).unwrap();
        let applied = dark.apply(Theme::light(), [0x60, 0xCD, 0xFF]);
        assert_eq!(applied.mode, ThemeMode::Dark);
        let light = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "l"
scheme = "light"
"#,
        )
        .unwrap();
        let applied = light.apply(Theme::dark(), [0x60, 0xCD, 0xFF]);
        assert_eq!(applied.mode, ThemeMode::Light);
    }

    #[test]
    fn the_decor_pack_is_opt_in_per_theme() {
        // The rich pass (tiles, washes, edge glow, focus rim) lives in the renderer but each
        // theme chooses it: a theme without `decor` keeps the plain plate it was designed for.
        let plain = ThemeV2::parse(
            r##"
[meta]
version = 2
id = "plain"

[colors]
accent = "#C6A052"
accent_glow = "rgba(198, 160, 82, 0.18)"

[background]
kind = "drift"
layer1 = "rgba(198, 160, 82, 0.10)"
"##,
        )
        .unwrap();
        let plain = plain.apply(Theme::dark(), [0x60, 0xCD, 0xFF]);
        assert!(!plain.tile.is_on(), "no tiles without decor");
        assert!(!plain.backdrop.is_on(), "no washes without decor");
        assert!(plain.panel.glow.is_none(), "no edge glow without decor");
        assert!(
            plain.panel.rim_active.is_none(),
            "no focus rim without decor"
        );

        let rich = ThemeV2::parse(
            r##"
[meta]
version = 2
id = "rich"

[colors]
accent = "#C6A052"
accent_glow = "rgba(198, 160, 82, 0.18)"

[material]
decor = true

[background]
kind = "drift"
layer1 = "rgba(198, 160, 82, 0.10)"
"##,
        )
        .unwrap();
        let rich = rich.apply(Theme::dark(), [0x60, 0xCD, 0xFF]);
        assert!(rich.tile.is_on(), "decor draws the tiles");
        assert!(rich.backdrop.is_on(), "decor draws the washes");
        assert!(rich.panel.glow.is_some(), "decor lights the edge");
        assert!(
            rich.panel.rim_active.is_some(),
            "decor lights the rim on focus"
        );
    }

    #[test]
    fn the_snow_background_parses_and_clamps_its_knobs() {
        let theme = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "snow"
scheme = "dark"

[material]
decor = true

[background]
kind = "snow"
layer1 = "rgba(244, 250, 255, 0.96)"
layer2 = "rgba(150, 194, 238, 0.78)"
flake_count = 42
fall_speed = 1.6
"#,
        )
        .unwrap();
        assert_eq!(theme.background.kind, BackgroundKind::Snow);
        assert_eq!(theme.background.flake_count, 42);
        assert_eq!(theme.background.fall_speed, 1.6);
        let applied = theme.apply(Theme::dark(), [0x60, 0xCD, 0xFF]);
        assert!(applied.snow.is_on(), "decor + kind snow draws snow");
        assert_eq!(applied.snow.count, 42);
        assert_eq!(applied.snow.speed, 1.6);
        assert!(!applied.backdrop.is_on(), "snow replaces the drift washes");

        // Without the decor pack the snow stays off, like the tiles and edge glow.
        let plain = ThemeV2::parse(
            "[meta]\nversion = 2\nid = \"p\"\n[background]\nkind = \"snow\"\nlayer1 = \"#FFFFFF\"\n",
        )
        .unwrap()
        .apply(Theme::dark(), [0x60, 0xCD, 0xFF]);
        assert!(!plain.snow.is_on());
        assert!(
            !plain.liquid_glass,
            "plain snow without decor keeps the Fluent plate"
        );

        // Out-of-range knobs are clamped, never rejected.
        let clamped = ThemeV2::parse(
            "[meta]\nversion = 2\nid = \"c\"\n[background]\nkind = \"snow\"\nflake_count = 999\nfall_speed = 99\n",
        )
        .unwrap();
        assert_eq!(clamped.background.flake_count, MAX_FLAKE_COUNT as u16);
        assert_eq!(clamped.background.fall_speed, 3.0);
    }

    #[test]
    fn a_snow_theme_runs_on_the_liquid_glass_recipe_with_a_translucent_tint() {
        // Snow themes get the GPU refracted glass face; the authored panel gradient is kept
        // only as a faint tint so the wallpaper shows through, and the Fluent-only tokens
        // (blur recipe, accent hairline) stay out of the drawing path.
        let theme = ThemeV2::parse(
            r#"
[meta]
version = 2
id = "snow-glass"
scheme = "light"
[material]
decor = true
panel_gradient_top = "rgba(222, 240, 251, 0.62)"
panel_gradient_bottom = "rgba(146, 198, 232, 0.54)"
[background]
kind = "snow"
layer1 = "rgba(255, 255, 255, 0.98)"
flake_count = 12
"#,
        )
        .unwrap();
        assert_eq!(theme.base_style(), ThemeStyle::LiquidGlass);
        let applied = theme.apply(Theme::light(), [0x60, 0xCD, 0xFF]);
        assert!(applied.liquid_glass, "snow themes ask for clear glass");
        let (top, bottom) = applied.panel.gradient.expect("panel gradient stays");
        assert!(top.a < 0.25, "top tint must stay translucent: {}", top.a);
        assert!(
            bottom.a < 0.25,
            "bottom tint must stay translucent: {}",
            bottom.a
        );
        assert!(applied.glass_layer_fill.a <= 0.06, "clear face stays clear");
        assert!(
            applied.panel.edge_line.is_none(),
            "no inlaid hairline on glass"
        );
        assert_eq!(
            applied.material,
            MicaTint::LIQUID_LIGHT,
            "clear wallpaper recipe"
        );
        // Clear glass crosses both bright and dark wallpaper: the caption switches ink for
        // the other kind of backdrop, while its own scheme keeps the file's dark text.
        let bright = applied.over_glass(&crate::Image::solid(16, 16, [235; 3]));
        let dark = applied.over_glass(&crate::Image::solid(16, 16, [24; 3]));
        assert!(
            bright.text_primary.r < 0.5,
            "dark ink over a bright desktop"
        );
        assert!(dark.text_primary.r > 0.5, "light ink over a dark desktop");
        let white = applied.with_label_color(pecofence_core::LabelColor::White);
        assert!(white.text_primary.r > 0.9, "白色 selects a light caption");
        let black = applied.with_label_color(pecofence_core::LabelColor::Black);
        assert!(black.text_primary.r < 0.2, "黑色 selects a dark caption");
    }

    #[test]
    fn non_snow_themes_keep_the_fluent_plate() {
        let theme = ThemeV2::parse(
            "[meta]\nversion = 2\nid = \"plain\"\nscheme = \"dark\"\n[background]\nkind = \"drift\"\n",
        )
        .unwrap();
        assert_eq!(theme.base_style(), ThemeStyle::Fluent);
        let applied = theme.apply(Theme::dark(), [0x60, 0xCD, 0xFF]);
        assert!(!applied.liquid_glass);
    }

    #[test]
    fn a_byte_order_mark_is_tolerated() {
        // Editors on Windows still add one; the file must load all the same.
        let text = format!("\u{FEFF}{}", minimal());
        assert!(ThemeV2::parse(&text).is_ok());
    }
}
