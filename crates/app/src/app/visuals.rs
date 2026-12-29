//! Theme / accent / backdrop / icon-variant / shadow / tray-glyph helpers and visual refresh.

use super::live_wallpaper::{LIVE_REFRESH, LiveWallpaper};
use super::wallpaper_refresh::{LIVE_MARK, SCREEN_MARK};
use super::*;

/// The theme for `mode`, retinted with the user's accent when it could be read (WinUI
/// AccentFillColorDefault: AccentLight2 on dark, AccentDark1 on light). A custom theme v2
/// defines its own colours, so its tokens win over the system accent; the accent still decides
/// whether the Liquid Glass backdrop recipe or the Fluent one is used.
pub(super) fn theme_for(
    mode: ThemeMode,
    style: pecofence_core::ThemeStyle,
    custom: Option<&CustomTheme>,
    accent: Option<&systheme::AccentPalette>,
) -> Theme {
    let style = custom.map_or(style, |c| c.base_style());
    let mut theme = Theme::for_mode(mode);
    if style == pecofence_core::ThemeStyle::LiquidGlass {
        theme = theme.with_liquid_glass();
    }
    let system_accent = accent.map(|p| {
        if mode == ThemeMode::Dark {
            p.light2
        } else {
            p.dark1
        }
    });
    if let Some(rgb) = system_accent {
        theme = theme.with_accent(rgb);
    }
    match custom {
        // A custom theme's own tokens decide the look; the system accent it was started from
        // only reaches the text ink, which the theme derives from its own colours.
        Some(c) => c.apply(theme, system_accent.unwrap_or([0x60, 0xCD, 0xFF])),
        None => theme,
    }
}

/// The custom theme the settings name: None when no theme is chosen. The four shipped themes
/// are embedded in the executable (see `BUNDLED_THEMES`); a file of the same name in the
/// `themes` folder is a user's own theme or edit and wins over the embedded one. A missing or
/// invalid theme is an error (also written to the log); the fences then keep the built-in
/// style — a broken theme never blanks them.
pub(super) fn load_custom_theme(
    state: &AppState,
) -> std::result::Result<Option<CustomTheme>, String> {
    let Some(name) = state.config.settings.custom_theme.as_deref() else {
        return Ok(None);
    };
    // A name with a path separator would read outside the folder.
    if name.contains(['/', '\\']) {
        return Err("主题名不能包含路径分隔符".to_string());
    }
    read_theme(name, &state.themes_dir()).map(Some)
}

/// Resolves theme `name` from `dir` (a user TOML file) or, when no such file is there, from
/// the embedded themes. Split from `load_custom_theme` so it can be tested without an AppState.
fn read_theme(name: &str, dir: &Path) -> std::result::Result<CustomTheme, String> {
    let path = dir.join(format!("{name}.toml"));
    let (origin, result) = match std::fs::read_to_string(&path) {
        Ok(text) => (
            path.display().to_string(),
            pecofence_render::ThemeV2::parse(&text),
        ),
        Err(file_error) => match embedded_theme_text(name) {
            Some(text) => (
                format!("内置主题 {name}"),
                pecofence_render::ThemeV2::parse(text),
            ),
            None => (
                path.display().to_string(),
                Err(format!("无法读取主题文件：{file_error}")),
            ),
        },
    };
    if let Err(error) = &result {
        tracing::warn!(origin = %origin, %error, "custom theme not loaded");
    }
    result
}

/// The themes Settings lists: the embedded themes of the executable first, then the user's
/// `.toml` files in the `themes` folder. Each entry is `(file stem, display name)`.
///
/// The stem is the key the settings store and the loader resolve, so it stays stable when an
/// author renames their theme; `[meta].name` is what the picker shows. A file that cannot be
/// parsed is still listed, with its stem standing in for the missing name — a broken theme must
/// be visible so the author can see which file to fix. A user file whose stem matches an
/// embedded theme replaces that entry (it shadows the embedded theme on load too).
pub(super) fn custom_theme_names(state: &AppState) -> Vec<(String, String)> {
    merged_theme_names(&state.themes_dir())
}

/// The embedded themes plus the user files of `dir` (see `custom_theme_names`).
fn merged_theme_names(dir: &Path) -> Vec<(String, String)> {
    let mut themes: Vec<(String, String)> = BUNDLED_THEMES
        .iter()
        .map(|(stem, text)| {
            let display = pecofence_render::ThemeV2::parse(text)
                .ok()
                .map(|t| t.meta.name)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| (*stem).to_string());
            ((*stem).to_string(), display)
        })
        .collect();
    for (stem, display) in folder_theme_names(dir) {
        if let Some(slot) = themes.iter_mut().find(|(s, _)| *s == stem) {
            slot.1 = display;
        } else {
            themes.push((stem, display));
        }
    }
    themes.sort_by_key(|(stem, _)| stem.to_lowercase());
    themes
}

/// The user's own `.toml` theme files in `dir`: `(file stem, display name)`. A missing folder
/// lists nothing.
fn folder_theme_names(dir: &Path) -> Vec<(String, String)> {
    let mut themes: Vec<(String, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("toml"))
        })
        .filter_map(|p| {
            let stem = p.file_stem()?.to_string_lossy().into_owned();
            // Reading the name costs one small file read per theme, once per settings push.
            let display = std::fs::read_to_string(&p)
                .ok()
                .and_then(|text| pecofence_render::ThemeV2::parse(&text).ok())
                .map(|t| t.meta.name)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| stem.clone());
            Some((stem, display))
        })
        .collect();
    themes.sort_by_key(|(stem, _)| stem.to_lowercase());
    themes
}

/// The themes that ship with the application, embedded in the executable: they are always
/// available to pick and never need a file in the `themes` folder. The stem is the key stored in
/// `settings.customTheme`.
const BUNDLED_THEMES: [(&str, &str); 4] = [
    (
        "xuanjin-royal",
        include_str!("../../../../themes/xuanjin-royal.toml"),
    ),
    (
        "liuli-aurora",
        include_str!("../../../../themes/liuli-aurora.toml"),
    ),
    (
        "moxuan-cinnabar",
        include_str!("../../../../themes/moxuan-cinnabar.toml"),
    ),
    (
        "shuyin-dawn",
        include_str!("../../../../themes/shuyin-dawn.toml"),
    ),
];

/// Text of the embedded theme named `name`, if there is one.
fn embedded_theme_text(name: &str) -> Option<&'static str> {
    BUNDLED_THEMES
        .iter()
        .find(|(stem, _)| *stem == name)
        .map(|(_, text)| *text)
}

/// Normalises a theme file's text for comparison: an editor may have rewritten a copy with a
/// BOM, CRLF line endings or trailing whitespace without changing its content.
fn theme_text_key(text: &str) -> String {
    text.trim_start_matches('\u{FEFF}')
        .replace("\r\n", "\n")
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Removes unmodified copies of the embedded themes that earlier versions wrote into `dir`
/// (the shipped themes now live in the executable alone, not as loose files). A file whose
/// content differs from the embedded theme — the user's own theme, or an edited copy — is
/// never touched. Returns how many copies were removed.
pub(super) fn remove_bundled_theme_copies(dir: &Path) -> usize {
    let mut removed = 0;
    for (stem, text) in BUNDLED_THEMES {
        let path = dir.join(format!("{stem}.toml"));
        let Ok(existing) = std::fs::read_to_string(&path) else {
            continue;
        };
        if theme_text_key(&existing) != theme_text_key(text) {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => removed += 1,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "bundled theme copy not removed")
            }
        }
    }
    removed
}

pub(super) fn pick_theme_mode(setting: ThemeSetting, args: &Args) -> ThemeMode {
    if args.light {
        return ThemeMode::Light;
    }
    if args.dark {
        return ThemeMode::Dark;
    }
    match setting {
        ThemeSetting::Light => ThemeMode::Light,
        ThemeSetting::Dark => ThemeMode::Dark,
        ThemeSetting::FollowAppMode => {
            if systheme::apps_use_light_theme() {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            }
        }
        ThemeSetting::FollowWindowsMode => {
            if systheme::system_uses_light_theme() {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            }
        }
    }
}

/// Developer knob: `PECOFENCE_ACRYLIC="tint_alpha,luminosity_opacity,blur_sigma_px"` overrides the
/// acrylic recipe so the material can be tuned without rebuilding.
fn tuned_tint(
    mut tint: pecofence_render::backdrop::MicaTint,
) -> pecofence_render::backdrop::MicaTint {
    if let Ok(spec) = pecofence_core::brand::var("PECOFENCE_ACRYLIC") {
        let parts: Vec<f32> = spec
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect();
        if let [a, lum, sigma, rest @ ..] = &parts[..] {
            let (a, lum, sigma) = (*a, *lum, *sigma);
            tint.color.a = a;
            tint.luminosity_opacity = lum;
            tint.blur_sigma_dip = sigma;
            if let Some(c) = rest.first() {
                tint.chroma = *c;
            }
            tracing::info!(
                a,
                lum,
                sigma,
                chroma = tint.chroma,
                "acrylic recipe overridden via PECOFENCE_ACRYLIC"
            );
        }
    }
    tint
}

pub(super) fn wallpaper_snapshot(
    wallpaper_override: Option<&str>,
) -> Result<wallpaper::WallpaperSnapshot> {
    let mut snapshot = wallpaper::query()?;
    if let Some(p) = wallpaper_override {
        for m in &mut snapshot.monitors {
            m.path = Some(PathBuf::from(p));
        }
    }
    Ok(snapshot)
}

/// Size and last-write time of a wallpaper file (None when it cannot be read).
fn file_stamp(path: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::windows::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.file_size(), meta.last_write_time()))
}

/// How much smaller than the monitor a screen sample is taken. The backdrop is blurred anyway,
/// and a coarser sample keeps the masking/filling cheap on a machine with several 4K monitors.
pub(super) const SCREEN_DOWNSCALE: u32 = 8;

/// A sample of what one monitor really displays, taken by the backdrop probe because the
/// picture `IDesktopWallpaper` reports is not it (a live wallpaper that cannot be captured, a
/// wallpaper app that paints over Explorer's own).
#[derive(Clone)]
pub(super) struct ScreenSample {
    pub(super) monitor: RECT,
    pub(super) image: Arc<Image>,
    /// When it was taken: an old sample is refreshed on the live-wallpaper cadence.
    pub(super) at: Instant,
}

/// Everything needed to build one monitor's backdrop. `Send`, so another virtual desktop's
/// wallpaper can be decoded on a worker thread.
///
/// Where its pixels come from is decided by what is set on it, in this order: a capture of the
/// live wallpaper window when there is one, then a sample of the screen when the picture Windows
/// reports is demonstrably not what is displayed, and only then that picture. The middle source
/// exists because the reported picture can be stale (a wallpaper app that paints over it, a
/// slideshow mid-swap): showing it behind a glass panel over a different desktop was the
/// "wrong wallpaper" glitch.
#[derive(Clone)]
pub(super) struct MonitorRecipe {
    path: Option<PathBuf>,
    position: WallpaperPosition,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    /// The bounding box of all monitors, which a Span picture covers.
    span: RECT,
    background: [u8; 3],
    tint: pecofence_render::backdrop::MicaTint,
    downscale: u32,
    decode_divisor: u32,
    /// A capture of the live wallpaper covering this monitor, shown instead of the picture.
    pub(super) live: Option<Arc<Image>>,
    /// A sample of what this monitor really shows, when the reported picture is not it.
    screen: Option<Arc<Image>>,
    /// Liquid Glass: the blur that frosts a capture (see `show_live`), at this monitor's DPI.
    frost_blur: Option<f32>,
    /// The blur this recipe was created with, so `clear_screen` can undo `show_screen`.
    natural_blur: f32,
}

impl MonitorRecipe {
    /// Shows `capture` instead of the picture. A capture is a still picture: through clear
    /// glass it would not line up with the video moving around the fence, so Liquid Glass
    /// frosts it like Fluent does, and drops the detail the frost hides.
    pub(super) fn show_live(&mut self, capture: Arc<Image>) {
        if let Some(blur) = self.frost_blur {
            self.tint.blur_sigma_dip = blur;
            self.downscale = 4;
        }
        self.live = Some(capture);
    }

    /// Shows a sample of the screen instead of the picture: the reported picture is not what
    /// this monitor displays. Treated like a live capture — it is an approximation under the
    /// fences, so it is frosted rather than pretending to be sharp.
    pub(super) fn show_screen(&mut self, sample: Arc<Image>) {
        if let Some(blur) = self.frost_blur {
            self.tint.blur_sigma_dip = blur;
        }
        self.screen = Some(sample);
    }

    /// Whether this recipe is showing a screen sample rather than the reported picture.
    pub(super) fn has_screen(&self) -> bool {
        self.screen.is_some()
    }

    /// Back to the reported picture: the check found it is what the monitor really shows.
    pub(super) fn clear_screen(&mut self) {
        self.screen = None;
        self.tint.blur_sigma_dip = self.natural_blur;
    }

    /// The picture Windows reports for this monitor, mapped the way this recipe maps it, then
    /// averaged into a `cols` x `rows` grid with `holes` (the fences) left out: what a screen
    /// sample is compared against to decide whether that picture is really displayed.
    ///
    /// `None` when there is no readable picture, or when the position makes an honest
    /// comparison impractical: `Center` and `Tile` place the picture pixel for pixel, so a
    /// reduced decode would compare a different crop, and `Span` stretches one picture across
    /// every monitor. Those keep the reported picture — the check must never guess a mismatch.
    pub(super) fn reported_cells(
        &self,
        cols: u32,
        rows: u32,
        holes: &[(i32, i32, i32, i32)],
    ) -> Option<Vec<Option<[f32; 3]>>> {
        let path = self.path.as_deref()?;
        if matches!(
            self.position,
            WallpaperPosition::Center | WallpaperPosition::Tile | WallpaperPosition::Span
        ) {
            return None;
        }
        let (w, h) = (self.width as u32, self.height as u32);
        let decoded = wallpaper::decode_scaled(
            path,
            (w / SCREEN_DOWNSCALE).max(1),
            (h / SCREEN_DOWNSCALE).max(1),
        )
        .ok()?;
        let mapped = pecofence_render::backdrop::map_wallpaper(
            &Image {
                width: decoded.width,
                height: decoded.height,
                bgra: decoded.bgra,
            },
            self.position,
            w,
            h,
            SCREEN_DOWNSCALE,
            self.background,
        );
        Some(mapped.masked_cells(cols, rows, (self.left, self.top), SCREEN_DOWNSCALE, holes))
    }

    pub(super) fn rect(&self) -> RECT {
        RECT {
            left: self.left,
            top: self.top,
            right: self.left + self.width,
            bottom: self.top + self.height,
        }
    }

    /// Decode, map, blur and tint: the expensive part (~360 ms for a 4K picture).
    pub(super) fn build_image(&self) -> Result<Image> {
        let decoded;
        let (image, position) = match (&self.live, &self.screen, &self.path) {
            // A capture of the live wallpaper is this monitor's part of the window already.
            (Some(live), _, _) => (&**live, WallpaperPosition::Stretch),
            // A screen sample covers the monitor the same way.
            (None, Some(screen), _) => (&**screen, WallpaperPosition::Stretch),
            (None, None, Some(p)) => {
                let (w, h) = (self.width as u32, self.height as u32);
                let span = &self.span;
                let (span_w, span_h) = (
                    (span.right - span.left) as u32,
                    (span.bottom - span.top) as u32,
                );
                let d = match self.position {
                    // One picture pixel is one screen pixel: a smaller decode would shrink it.
                    WallpaperPosition::Center | WallpaperPosition::Tile => {
                        wallpaper::decode_native(
                            p,
                            w,
                            h,
                            self.position == WallpaperPosition::Center,
                        )?
                    }
                    WallpaperPosition::Span => wallpaper::decode_scaled(
                        p,
                        (span_w / self.decode_divisor).max(1),
                        (span_h / self.decode_divisor).max(1),
                    )?,
                    _ => wallpaper::decode_scaled(
                        p,
                        (w / self.decode_divisor).max(1),
                        (h / self.decode_divisor).max(1),
                    )?,
                };
                let picture = Image {
                    width: d.width,
                    height: d.height,
                    bgra: d.bgra,
                };
                if self.position == WallpaperPosition::Span {
                    // This monitor's part, already at the backdrop's size.
                    decoded = pecofence_render::backdrop::map_span(
                        &picture,
                        span_w,
                        span_h,
                        (self.left - span.left) as u32,
                        (self.top - span.top) as u32,
                        w,
                        h,
                        self.downscale,
                        self.background,
                    );
                    (&decoded, WallpaperPosition::Stretch)
                } else {
                    decoded = picture;
                    (&decoded, self.position)
                }
            }
            (None, None, None) => {
                decoded = Image::solid(1, 1, self.background);
                (&decoded, self.position)
            }
        };
        let MonitorBackdrop { image, .. } = MonitorBackdrop::build(
            image,
            position,
            self.left,
            self.top,
            self.width,
            self.height,
            self.background,
            self.tint,
            self.downscale,
        );
        Ok(image)
    }

    /// Bytes a set with this monitor adds to the backdrop cache (see `BackdropCache`).
    fn estimated_bytes(&self) -> usize {
        let w = (self.width as usize).div_ceil(self.downscale as usize);
        let h = (self.height as usize).div_ceil(self.downscale as usize);
        let full = w * h * 4;
        if self.frost_blur.is_some() {
            // Clear glass: the image the GPU upload takes plus its 8x sampling copy.
            full + w.div_ceil(8) * h.div_ceil(8) * 4
        } else {
            full
        }
    }

    /// The backdrop around an image from [`MonitorRecipe::build_image`]. Clear glass keeps the
    /// half-resolution pixels (a solid colour is monitor-sized too) only until the GPU upload;
    /// contrast sampling uses a copy 8x smaller. Uploading again (device loss) re-decodes.
    pub(super) fn finish(self, image: Image, liquid_glass: bool) -> MonitorBackdrop {
        let backdrop = MonitorBackdrop {
            left: self.left,
            top: self.top,
            width: self.width,
            height: self.height,
            downscale: self.downscale,
            image,
            gpu: None,
        };
        if !liquid_glass {
            return backdrop;
        }
        // A rebuild must reproduce these pixels: a file rewritten in place since is a new
        // wallpaper (the next check replaces the whole set), not this one.
        let stamp = self.path.as_deref().map(file_stamp);
        backdrop.into_gpu_backed(8, move || {
            if self.path.as_deref().map(file_stamp) != stamp {
                tracing::info!("wallpaper file changed; not rebuilding the old set");
                return None;
            }
            match self.build_image() {
                Ok(image) => Some(image),
                Err(error) => {
                    tracing::warn!(%error, "wallpaper rebuild for GPU upload failed");
                    None
                }
            }
        })
    }
}

/// One recipe per live monitor of `snapshot`, with the captures of `live` wallpapers and the
/// screen samples of `shown` monitors (see [`ScreenSample`]).
pub(super) fn monitor_recipes(
    theme: &Theme,
    snapshot: &wallpaper::WallpaperSnapshot,
    live: &[LiveWallpaper],
    shown: &[ScreenSample],
) -> Vec<MonitorRecipe> {
    let position = match snapshot.position {
        wallpaper::Position::Center => WallpaperPosition::Center,
        wallpaper::Position::Tile => WallpaperPosition::Tile,
        wallpaper::Position::Stretch => WallpaperPosition::Stretch,
        wallpaper::Position::Fit => WallpaperPosition::Fit,
        wallpaper::Position::Fill => WallpaperPosition::Fill,
        wallpaper::Position::Span => WallpaperPosition::Span,
    };
    let infos = monitors::enumerate();
    // The bounding box of the monitors (not the disconnected outputs, see below).
    let span = snapshot
        .monitors
        .iter()
        .map(|m| m.rect)
        .filter(|r| r.right > r.left && r.bottom > r.top)
        .reduce(|a, b| RECT {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for m in &snapshot.monitors {
        let w = m.rect.right - m.rect.left;
        let h = m.rect.bottom - m.rect.top;
        // IDesktopWallpaper also lists disconnected outputs with an empty rectangle.
        // They must not become a spurious 1px texture over the live monitor's origin.
        if w <= 0 || h <= 0 {
            continue;
        }
        // Blur is specified in DIPs: scale to this monitor's DPI (200 % → twice the pixels).
        let (cx, cy) = (
            (m.rect.left + m.rect.right) / 2,
            (m.rect.top + m.rect.bottom) / 2,
        );
        let dpi = infos
            .iter()
            .find(|i| {
                cx >= i.bounds.left
                    && cx < i.bounds.right
                    && cy >= i.bounds.top
                    && cy < i.bounds.bottom
            })
            .map(|i| i.dpi)
            .unwrap_or(96)
            .max(96);
        let mut tint = if theme.liquid_glass {
            theme.acrylic_tint()
        } else {
            tuned_tint(theme.acrylic_tint())
        };
        let scale = dpi as f32 / 96.0;
        tint.blur_sigma_dip *= scale;
        let mut recipe = MonitorRecipe {
            path: m.path.clone(),
            position,
            left: m.rect.left,
            top: m.rect.top,
            width: w,
            height: h,
            span,
            background: snapshot.background,
            tint,
            // Clear glass keeps wallpaper detail for refraction, at half the monitor's
            // resolution (a quarter of the texture memory; the GPU scales it up with linear
            // filtering, which the glass shows no sharper). Acrylic discards the detail. A
            // picture scaled to the monitor is decoded at most at the monitor's size (Acrylic:
            // half of it); Center and Tile decode it at its own scale (`build_image`).
            downscale: if theme.liquid_glass { 2 } else { 4 },
            decode_divisor: if theme.liquid_glass { 1 } else { 2 },
            live: None,
            screen: None,
            frost_blur: theme.liquid_glass.then_some(
                pecofence_render::backdrop::MicaTint::ACRYLIC_DARK.blur_sigma_dip * scale,
            ),
            natural_blur: tint.blur_sigma_dip,
        };
        if let Some(image) = live
            .iter()
            .find(|l| l.monitor == m.rect)
            .and_then(|l| l.image.clone())
        {
            recipe.show_live(image);
        }
        // A capture wins over a sample: the live window is the real thing, the sample is what
        // could be scraped off the screen around the fences. Keeping both means a monitor that
        // has a known-good sample already shows the right wallpaper while its first capture is
        // still pending.
        if let Some(sample) = shown.iter().find(|s| s.monitor == m.rect) {
            recipe.show_screen(sample.image.clone());
        }
        out.push(recipe);
    }
    out
}

/// `snapshot`'s signature, plus the monitors whose backdrop does not come from the picture it
/// names: a live wallpaper's capture, or a sample of the screen (see [`ScreenSample`]).
pub(super) fn backdrop_signature(
    snapshot: &wallpaper::WallpaperSnapshot,
    live: &[LiveWallpaper],
    shown: &[ScreenSample],
) -> String {
    let mut signature = snapshot.signature();
    for m in live.iter().filter(|l| l.image.is_some()).map(|l| l.monitor) {
        signature.push_str(&format!(
            "{LIVE_MARK}{},{},{},{}",
            m.left, m.top, m.right, m.bottom
        ));
    }
    for m in shown.iter().map(|s| s.monitor) {
        signature.push_str(&format!(
            "{SCREEN_MARK}{},{},{},{}",
            m.left, m.top, m.right, m.bottom
        ));
    }
    signature
}

/// E_PENDING: the monitor topology or the wallpaper is not ready yet.
fn pending() -> windows_core::Error {
    windows_core::Error::from_hresult(windows_core::HRESULT(0x8000000Au32 as i32))
}

/// Build from the snapshot we fingerprinted, rather than querying a possibly newer desktop.
/// A transient decode failure leaves the last good background on screen and is retried.
fn build_backdrops(
    theme: &Theme,
    snapshot: &wallpaper::WallpaperSnapshot,
    live: &[LiveWallpaper],
    shown: &[ScreenSample],
) -> Result<Vec<MonitorBackdrop>> {
    let started = std::time::Instant::now();
    let mut out = Vec::new();
    for recipe in monitor_recipes(theme, snapshot, live, shown) {
        let image = recipe.build_image()?;
        out.push(recipe.finish(image, theme.liquid_glass));
    }
    if out.is_empty() {
        return Err(pending());
    }
    tracing::info!(
        position = ?snapshot.position,
        elapsed_ms = started.elapsed().as_millis(),
        count = out.len(),
        "backdrops ready"
    );
    Ok(out)
}

/// All fences share one material. A missing wallpaper or the diagnostic override uses the
/// renderer's solid fallback without introducing a second user-facing material.
fn build_snapshot_backdrops(
    theme: &Theme,
    snapshot: &wallpaper::WallpaperSnapshot,
    live: &[LiveWallpaper],
    shown: &[ScreenSample],
    signature: &str,
) -> Result<Rc<BackdropSets>> {
    if pecofence_core::brand::var_os("PECOFENCE_SOLID").is_some() {
        return Ok(Rc::new(BackdropSets::default()));
    }
    let backdrops = build_backdrops(theme, snapshot, live, shown)?;
    if signature != backdrop_signature(snapshot, live, shown) {
        // Explorer finished replacing the image while WIC read it. Do not cache that read
        // under the old metadata, or a later desktop round trip could resurrect it.
        return Err(pending());
    }
    Ok(Rc::new(BackdropSets {
        acrylic: Rc::new(backdrops),
    }))
}

/// What the startup worker read and decoded.
struct StartupResult {
    snapshot: wallpaper::WallpaperSnapshot,
    /// `snapshot.signature()` as read right after the query (see `take`).
    signature: String,
    recipes: Vec<MonitorRecipe>,
    images: Vec<Image>,
}

/// How long `StartupBackdrops::finish` waits for Explorer to answer the wallpaper query before
/// the fences go up with the solid backdrop. A responsive Explorer answers within a few ms; at
/// logon or after a large copy it has taken seconds.
const STARTUP_WALLPAPER_WAIT: Duration = Duration::from_millis(150);

/// Shared between the startup worker and the UI thread. One lock covers both fields, so exactly
/// one side acts on the outcome: `finish` takes it when it is already there, otherwise it leaves
/// the control window for the worker to post to.
#[derive(Default)]
struct StartupSlot {
    outcome: Option<std::result::Result<StartupResult, String>>,
    /// The control window (`HWND` as isize) to post `WM_APP_STARTUP_BACKDROPS` to; 0 while
    /// `finish` still waits.
    notify: isize,
}

/// The startup backdrops: the wallpaper query (a COM call into Explorer) and the decode run on
/// a worker thread while the rest of startup runs. `finish` waits for them before the first
/// fence window is created, unless Explorer is slow to answer: the fences then start with the
/// solid backdrop and `App::finish_startup_backdrops` swaps the glass in when it arrives.
pub(super) struct StartupBackdrops {
    slot: Arc<Mutex<StartupSlot>>,
    /// One message when the query has been answered, one when the decode is done.
    stages: std::sync::mpsc::Receiver<()>,
    /// `BackdropCache::generation` when `finish` gave up waiting: a theme or layout change
    /// since makes the late result stale.
    pub(super) generation: u64,
}

impl StartupBackdrops {
    pub(super) fn start(theme: &Theme, wallpaper_override: Option<&str>) -> Self {
        let slot: Arc<Mutex<StartupSlot>> = Arc::default();
        let (stage_tx, stages) = std::sync::mpsc::channel();
        let theme = *theme;
        let wallpaper_override = wallpaper_override.map(str::to_string);
        let work = {
            let slot = slot.clone();
            move || {
                let outcome = pecofence_platform::com::MtaGuard::init().and_then(|_com| {
                    let snapshot = wallpaper_snapshot(wallpaper_override.as_deref());
                    let _ = stage_tx.send(());
                    let snapshot = snapshot?;
                    let signature = snapshot.signature();
                    let mut recipes = if pecofence_core::brand::var_os("PECOFENCE_SOLID").is_some()
                    {
                        Vec::new()
                    } else {
                        monitor_recipes(&theme, &snapshot, &[], &[])
                    };
                    // The picture Explorer reports is the wallpaper the user set, which a
                    // player painting over the desktop leaves behind: it is used here only
                    // where the screen still shows it. Doing it before the decode also means a
                    // stale report is never decoded at full size for the first frame.
                    //
                    // Reading the screen costs one full read-back (22 ms for 2560 x 1600, and
                    // several times that on an old machine): the largest cost between process
                    // start and the first fence, which is the whole reason startup is timed. So
                    // it happens only while a window that paints the desktop is actually there —
                    // the only situation in which the reported file can be out of date. A static
                    // wallpaper draws that file straight away, and the periodic check still
                    // compares it against the screen for the rare player that has no window.
                    //
                    // No fence exists yet, so the only thing that can hide the wallpaper now is
                    // a window of another program; its area is left out of the comparison and
                    // filled in from around it.
                    if wallpaper_override.is_none()
                        && super::live_wallpaper::a_player_paints_the_desktop()
                    {
                        let holes = super::live_wallpaper::foreground_holes();
                        for recipe in &mut recipes {
                            if let (Some(false), Some(sample)) =
                                super::live_wallpaper::shown_state(recipe, &holes)
                            {
                                tracing::info!(
                                    monitor = ?recipe.rect(),
                                    "the reported picture is not on screen; the first backdrop comes from the screen itself"
                                );
                                recipe.show_screen(sample);
                            }
                        }
                    }
                    let images = recipes
                        .iter()
                        .map(MonitorRecipe::build_image)
                        .collect::<Result<Vec<_>>>()?;
                    Ok(StartupResult {
                        snapshot,
                        signature,
                        recipes,
                        images,
                    })
                });
                let notify = match slot.lock() {
                    Ok(mut slot) => {
                        slot.outcome = Some(outcome.map_err(|error| error.to_string()));
                        slot.notify
                    }
                    Err(_) => 0,
                };
                let _ = stage_tx.send(());
                if notify != 0 {
                    window::post_message(
                        HWND(notify as *mut core::ffi::c_void),
                        WM_APP_STARTUP_BACKDROPS,
                        0,
                        0,
                    );
                }
            }
        };
        if let Err(error) = std::thread::Builder::new()
            .name("pecofence-wallpaper-startup".into())
            .spawn(work)
        {
            tracing::warn!(%error, "wallpaper startup thread failed to start");
        }
        Self {
            slot,
            stages,
            generation: 0,
        }
    }

    /// What `build_backdrop_sets` returns, plus the snapshot, from the worker's result. `None`
    /// when Explorer has not answered the query within `STARTUP_WALLPAPER_WAIT`: the worker
    /// then posts `WM_APP_STARTUP_BACKDROPS` to `control` when it is done.
    pub(super) fn finish(
        &mut self,
        theme: &Theme,
        control: HWND,
    ) -> Option<Result<(Rc<BackdropSets>, wallpaper::WallpaperSnapshot, String)>> {
        use std::sync::mpsc::RecvTimeoutError;
        let started = std::time::Instant::now();
        match self.stages.recv_timeout(STARTUP_WALLPAPER_WAIT) {
            Ok(()) => {}
            Err(RecvTimeoutError::Disconnected) => return Some(self.take(theme, started)),
            Err(RecvTimeoutError::Timeout) => {
                let waiting = match self.slot.lock() {
                    Ok(mut slot) if slot.outcome.is_none() => {
                        slot.notify = control.0 as isize;
                        true
                    }
                    _ => false,
                };
                if waiting {
                    tracing::info!(
                        waited_ms = started.elapsed().as_millis(),
                        "wallpaper not answered yet; fences start with the solid backdrop"
                    );
                    return None;
                }
                // The worker finished just now (the lock decides, so it will not post as well).
                return Some(self.take(theme, started));
            }
        }
        // Explorer answered: the decode is waited for as before, so the fences come up with
        // the glass in place.
        let _ = self.stages.recv();
        Some(self.take(theme, started))
    }

    /// Builds the sets from the finished worker's result.
    pub(super) fn take(
        &mut self,
        theme: &Theme,
        started: std::time::Instant,
    ) -> Result<(Rc<BackdropSets>, wallpaper::WallpaperSnapshot, String)> {
        let failed = |message: String| {
            windows_core::Error::new(windows_core::HRESULT(0x8000_4005_u32 as i32), message)
        };
        let result = self
            .slot
            .lock()
            .ok()
            .and_then(|mut slot| slot.outcome.take())
            .ok_or_else(|| failed("wallpaper worker ended without a result".into()))?;
        let StartupResult {
            snapshot,
            signature,
            recipes,
            images,
        } = result.map_err(failed)?;
        if pecofence_core::brand::var_os("PECOFENCE_SOLID").is_some() {
            return Ok((Rc::new(BackdropSets::default()), snapshot, signature));
        }
        let backdrops: Vec<MonitorBackdrop> = recipes
            .into_iter()
            .zip(images)
            .map(|(recipe, image)| recipe.finish(image, theme.liquid_glass))
            .collect();
        if backdrops.is_empty() {
            return Err(pending());
        }
        tracing::info!(
            position = ?snapshot.position,
            waited_ms = started.elapsed().as_millis(),
            count = backdrops.len(),
            "backdrops ready"
        );
        if signature != snapshot.signature() {
            // Explorer finished replacing the image while WIC read it (as in
            // `build_snapshot_backdrops`).
            return Err(pending());
        }
        Ok((
            Rc::new(BackdropSets {
                acrylic: Rc::new(backdrops),
            }),
            snapshot,
            signature,
        ))
    }
}

/// Reads the wallpaper again on a worker thread and asks the control window for a wallpaper
/// check (`WM_APP_WALLPAPER`) when it no longer matches `signature` or cannot be read.
pub(super) fn verify_wallpaper_later(control: HWND, signature: String) {
    let control = control.0 as isize;
    let post = move || {
        window::post_message(
            HWND(control as *mut core::ffi::c_void),
            WM_APP_WALLPAPER,
            0,
            0,
        );
    };
    let spawned = std::thread::Builder::new()
        .name("pecofence-wallpaper-verify".into())
        .spawn(move || {
            let same = pecofence_platform::com::MtaGuard::init()
                .ok()
                .and_then(|_com| wallpaper::signature())
                .is_some_and(|current| current == signature);
            if !same {
                post();
            }
        });
    if spawned.is_err() {
        post();
    }
}

pub(super) fn build_backdrop_sets(
    theme: &Theme,
    wallpaper_override: Option<&str>,
    live: &[LiveWallpaper],
    shown: &[ScreenSample],
) -> Result<(Rc<BackdropSets>, String)> {
    let snapshot = wallpaper_snapshot(wallpaper_override)?;
    let signature = backdrop_signature(&snapshot, live, shown);
    let backdrops = build_snapshot_backdrops(theme, &snapshot, live, shown, &signature)?;
    Ok((backdrops, signature))
}

/// Another virtual desktop's wallpaper, decoded on a worker thread ahead of a switch there:
/// a cache miss at switch time (a 4K decode) outlasts the switch animation, so the fences
/// would arrive showing the previous desktop's picture.
pub(super) struct PrewarmJob {
    signature: String,
    /// `BackdropCache::generation` and material when the job started.
    generation: u64,
    liquid_glass: bool,
    snapshot: wallpaper::WallpaperSnapshot,
    recipes: Vec<MonitorRecipe>,
    result: Arc<Mutex<Option<std::result::Result<Vec<Image>, String>>>>,
}

/// The other virtual desktops' pictures laid out like `current` (same position, colour and
/// monitors), nearest desktop first since Ctrl+Win+Arrow moves one step. Desktops without a
/// picture of their own, and a picture already listed (in any spelling), are skipped.
fn other_desktop_snapshots(
    current: &wallpaper::WallpaperSnapshot,
    desktops: &[([u8; 16], Option<PathBuf>)],
    current_id: Option<[u8; 16]>,
) -> Vec<wallpaper::WallpaperSnapshot> {
    let here = current_id
        .and_then(|id| desktops.iter().position(|(d, _)| *d == id))
        .unwrap_or(0) as isize;
    let mut order: Vec<(isize, &PathBuf)> = desktops
        .iter()
        .enumerate()
        .filter_map(|(i, (_, path))| Some((i as isize - here, path.as_ref()?)))
        .filter(|(distance, _)| *distance != 0)
        .collect();
    // Nearest first; to the right before to the left at the same distance.
    order.sort_by_key(|(distance, _)| (distance.abs(), *distance < 0));
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (_, path) in order {
        let key = path.to_string_lossy().to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let mut snapshot = current.clone();
        for m in &mut snapshot.monitors {
            if m.rect.right > m.rect.left && m.rect.bottom > m.rect.top {
                m.path = Some(path.clone());
            }
        }
        out.push(snapshot);
    }
    out
}

pub(super) fn backdrop_mode_for(b: pecofence_core::Backdrop) -> BackdropMode {
    match b {
        pecofence_core::Backdrop::Acrylic => BackdropMode::Acrylic,
    }
}

pub(super) fn icon_variant_for(s: &pecofence_core::IconSettings) -> IconVariant {
    IconVariant {
        tint: s.tint_rgb,
        tint_strength: (s.tint_strength.clamp(0.0, 1.0) * 100.0).round() as u8,
        chameleon: s.chameleon,
        shortcut_arrows: s.shortcut_arrows,
    }
}

pub(super) fn fence_style_for(f: &pecofence_core::Fence) -> FenceStyle {
    let a = f.appearance.as_ref();
    let rgb = |c: [u8; 3]| pecofence_render::ColorF::from_rgba8(c[0], c[1], c[2], 0xFF);
    FenceStyle {
        tint: a.and_then(|a| a.tint_rgb).map(rgb),
        tint_title_only: a.is_some_and(|a| a.tint_title_only),
        title_color: a.and_then(|a| a.title_rgb).map(rgb),
        title_size: match a.and_then(|a| a.title_size).unwrap_or_default() {
            TitleSize::Small => 0,
            TitleSize::Normal => 1,
            TitleSize::Large => 2,
            TitleSize::ExtraLarge => 3,
        },
        // Global (标题对齐, 标签栏位置, the count and chevron): the window takes them from
        // `Behavior` at draw time.
        title_align: pecofence_core::TitleAlign::Left,
        tab_rail: 0.0,
        hide_count_and_chevron: false,
    }
}

pub(super) fn shadow_style_for(theme: &Theme) -> ShadowStyle {
    let mut shadow = match theme.mode {
        ThemeMode::Dark => ShadowStyle::DARK,
        ThemeMode::Light => ShadowStyle::LIGHT,
    };
    if theme.liquid_glass {
        shadow.sigma = 12.0;
        shadow.offset_y = 5.0;
    }
    shadow.radius = theme.corner_radius;
    let custom = theme.shadow;
    shadow.opacity = custom.opacity.unwrap_or(shadow.opacity);
    shadow.sigma = custom.blur.unwrap_or(shadow.sigma);
    shadow.offset_y = custom.offset.unwrap_or(shadow.offset_y);
    shadow
}

pub(super) fn tray_icon_image(size: i32, _accent: [u8; 3], _dark: bool) -> Vec<u8> {
    // The product icon: the shipped Nodra icon as 64×64 straight BGRA
    // (`assets/nodra-64.bgra`, rendered full-bleed from Nodra.svg by the icon script),
    // premultiplied once, box-filtered down to the asked size and clipped to the rounded
    // plate (corners of 22 % of the side, transparent outside), so the footprint of the
    // icon is unchanged. The tray and the settings caption ask for 16–48 px at the DPI in
    // play; sizes above the source keep its 64 px. Premultiplied BGRA out.
    const SRC: usize = 64;
    const MARK: &[u8; SRC * SRC * 4] = include_bytes!("../../assets/nodra-64.bgra");
    let dst = size.clamp(8, SRC as i32) as usize;
    let mut plate = [0u8; SRC * SRC * 4];
    for (px, src) in plate
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(MARK.as_chunks::<4>().0.iter())
    {
        let a = src[3] as u32;
        for c in 0..3 {
            px[c] = ((src[c] as u32 * a + 127) / 255) as u8;
        }
        px[3] = src[3];
    }
    let mut out = vec![0u8; dst * dst * 4];
    for y in 0..dst {
        let sy0 = y * SRC / dst;
        let sy1 = ((y + 1) * SRC / dst).max(sy0 + 1).min(SRC);
        for x in 0..dst {
            let sx0 = x * SRC / dst;
            let sx1 = ((x + 1) * SRC / dst).max(sx0 + 1).min(SRC);
            let (mut sum, mut count) = ([0u32; 4], 0u32);
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let i = (sy * SRC + sx) * 4;
                    for c in 0..4 {
                        sum[c] += plate[i + c] as u32;
                    }
                    count += 1;
                }
            }
            let o = (y * dst + x) * 4;
            for c in 0..4 {
                out[o + c] = (sum[c] / count) as u8;
            }
        }
    }
    // The plate mask: the rounded square the replaced glyph sat on, applied at the output
    // resolution so the edge stays one antialiased pixel wide.
    let (half, radius) = (dst as f32 / 2.0, 0.22 * dst as f32);
    for y in 0..dst {
        for x in 0..dst {
            let dx = (x as f32 + 0.5 - half).abs() - (half - radius);
            let dy = (y as f32 + 0.5 - half).abs() - (half - radius);
            let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let coverage = (0.5 - distance).clamp(0.0, 1.0);
            if coverage < 1.0 {
                let i = (y * dst + x) * 4;
                for c in 0..4 {
                    out[i + c] = (out[i + c] as f32 * coverage).round() as u8;
                }
            }
        }
    }
    out
}

impl App {
    /// Starts decoding the nearest other virtual desktop's wallpaper that is not cached yet,
    /// if the cache has room for it without evicting a visited desktop.
    pub(super) fn prewarm_wallpapers(&mut self) {
        if self.prewarm.is_some()
            || self.wallpaper_override.is_some()
            || pecofence_core::brand::var_os("PECOFENCE_SOLID").is_some()
        {
            return;
        }
        let Some(current) = self.wallpaper_sig.clone() else {
            return;
        };
        let Ok(snapshot) = wallpaper::query() else {
            return;
        };
        if snapshot.signature() != current {
            // A switch or a wallpaper change in progress: its signal re-arms this.
            return;
        }
        let theme = *self.ctx.theme.borrow();
        let candidates = other_desktop_snapshots(
            &snapshot,
            &wallpaper::desktop_wallpapers(),
            wallpaper::desktop_id(),
        );
        for candidate in candidates {
            if candidate
                .monitors
                .iter()
                .filter_map(|m| m.path.as_deref())
                .any(|p| !p.is_file())
            {
                continue;
            }
            let signature = candidate.signature();
            if signature.eq_ignore_ascii_case(&current) || self.wallpaper_cache.contains(&signature)
            {
                continue;
            }
            let recipes = monitor_recipes(&theme, &candidate, &[], &[]);
            let bytes = recipes.iter().map(MonitorRecipe::estimated_bytes).sum();
            if recipes.is_empty() || !self.wallpaper_cache.has_room(bytes) {
                tracing::debug!(bytes, "no room to prepare another desktop's wallpaper");
                return;
            }
            let result = Arc::new(Mutex::new(None));
            let spawned = {
                let recipes = recipes.clone();
                let result = result.clone();
                let control = self.control.hwnd().0 as isize;
                std::thread::Builder::new()
                    .name("pecofence-wallpaper-prewarm".into())
                    .spawn(move || {
                        let images = pecofence_platform::com::MtaGuard::init()
                            .and_then(|_com| {
                                recipes
                                    .iter()
                                    .map(MonitorRecipe::build_image)
                                    .collect::<Result<Vec<_>>>()
                            })
                            .map_err(|error| error.to_string());
                        if let Ok(mut slot) = result.lock() {
                            *slot = Some(images);
                        }
                        window::post_message(
                            HWND(control as *mut core::ffi::c_void),
                            WM_APP_PREWARM_DONE,
                            0,
                            0,
                        );
                    })
            };
            if let Err(error) = spawned {
                tracing::warn!(%error, "wallpaper prewarm thread failed to start");
                return;
            }
            tracing::debug!(%signature, "preparing another desktop's wallpaper");
            self.prewarm = Some(PrewarmJob {
                signature,
                generation: self.wallpaper_cache.generation(),
                liquid_glass: theme.liquid_glass,
                snapshot: candidate,
                recipes,
                result,
            });
            return;
        }
    }

    /// The startup wallpaper worker finished after the fences went up with the solid backdrop
    /// (Explorer was slow to answer): the glass comes in now, as for a wallpaper change.
    pub(super) fn finish_startup_backdrops(&mut self) {
        let Some(mut job) = self.startup_backdrops.take() else {
            return;
        };
        let control = self.control.hwnd();
        if job.generation != self.wallpaper_cache.generation() || self.wallpaper_sig.is_some() {
            // A theme or layout change, or a wallpaper check, got there first (as in
            // `finish_prewarm`): a read from before it must not be cached or shown.
            tracing::debug!("startup wallpaper arrived late and is stale; discarded");
            if self.wallpaper_sig.is_none() {
                window::post_message(control, WM_APP_WALLPAPER, 0, 0);
            }
            return;
        }
        let theme = *self.ctx.theme.borrow();
        match job.take(&theme, Instant::now()) {
            Ok((backdrops, snapshot, signature)) => {
                self.wallpaper_cache.insert(signature, backdrops);
                self.follow_snapshot(&snapshot, "startup");
                // The registry watchers were up before this snapshot was taken, so only the
                // other desktops are left to prepare (as the normal startup path does).
                window::set_timer(control, TIMER_WALLPAPER_PREWARM, WALLPAPER_PREWARM_DELAY_MS);
            }
            Err(error) => {
                tracing::warn!(%error, "wallpaper unavailable at startup; solid backdrop");
                // Not readable: keep trying as for a signal (as the normal startup path does).
                window::post_message(control, WM_APP_WALLPAPER, 0, 0);
            }
        }
    }

    /// The worker finished: cache the set (uploading clear glass right away, so its pixels
    /// leave process memory) unless the theme, layout or file changed meanwhile, then
    /// prepare the next desktop.
    pub(super) fn finish_prewarm(&mut self) {
        let Some(job) = self.prewarm.take() else {
            return;
        };
        let Some(result) = job.result.lock().ok().and_then(|mut slot| slot.take()) else {
            self.prewarm = Some(job);
            return;
        };
        let images = match result {
            Ok(images) => images,
            Err(error) => {
                tracing::debug!(%error, "another desktop's wallpaper could not be prepared");
                return;
            }
        };
        let liquid_glass = self.ctx.theme.borrow().liquid_glass;
        if job.generation != self.wallpaper_cache.generation()
            || job.liquid_glass != liquid_glass
            || job.snapshot.signature() != job.signature
        {
            tracing::debug!("prepared wallpaper is stale; discarded");
            self.prewarm_wallpapers();
            return;
        }
        let set: Rc<Vec<MonitorBackdrop>> = Rc::new(
            job.recipes
                .into_iter()
                .zip(images)
                .map(|(recipe, image)| recipe.finish(image, liquid_glass))
                .collect(),
        );
        let backdrops = Rc::new(BackdropSets {
            acrylic: set.clone(),
        });
        if !self
            .wallpaper_cache
            .insert_if_room(job.signature, backdrops)
        {
            return;
        }
        if liquid_glass
            && let Err(error) = self
                .ctx
                .bitmaps
                .borrow_mut()
                .preload_wallpaper(&self.ctx.stack, &set)
        {
            // The first draw uploads it instead.
            tracing::debug!(%error, "prepared wallpaper upload deferred");
        }
        tracing::info!("wallpaper prepared for another desktop");
        self.prewarm_wallpapers();
    }

    /// A wallpaper signal or the 5 s poll: follows the Windows wallpaper and the live
    /// wallpapers over it, and captures those that are due.
    pub(super) fn check_wallpaper(&mut self, reason: &str) {
        let Ok(snapshot) = wallpaper_snapshot(self.wallpaper_override.as_deref()) else {
            return;
        };
        self.follow_snapshot(&snapshot, reason);
    }

    /// `TIMER_WALLPAPER_POLL`: the 5 s safety net for changes that raise no notification
    /// (a slideshow rewriting its picture in place, a wallpaper app).
    ///
    /// Explorer is asked on a worker: `IDesktopWallpaper` is a cross-process call, and this
    /// poll lands every five seconds — if Explorer is busy (a large copy, a slideshow swap, a
    /// wallpaper app importing a picture) that call would stall the UI thread right then. The
    /// UI thread only hears about it (`WM_APP_WALLPAPER`) when the fingerprint really changed.
    /// A live wallpaper's capture is refreshed on this cadence and needs the snapshot every
    /// tick, so that case keeps reading synchronously.
    pub(super) fn poll_wallpaper(&mut self) {
        // The backdrop probe has its own cadence (`verify_due`): ticking it here is what makes a
        // wallpaper that changes without any notification — a player that paints over Explorer,
        // a stale registry entry — get noticed at all. It returns at once when nothing is due.
        self.probe_backdrops(LIVE_REFRESH);
        // A live wallpaper can start with no wallpaper notification behind it (a player window
        // simply appears over the desktop), and its capture is refreshed on this cadence: that
        // case needs the snapshot every tick, so it keeps reading here. `windows()` is a plain
        // top-level-window enumeration (~40 us), no shell round trip.
        if !self.live.is_empty() || !pecofence_platform::live_wallpaper::windows().is_empty() {
            self.check_wallpaper("poll");
            return;
        }
        let ordering = std::sync::atomic::Ordering::AcqRel;
        if self.wallpaper_polling.swap(true, ordering) {
            // The previous poll still waits for Explorer; a skipped tick is harmless.
            return;
        }
        let expected = self.wallpaper_sig.clone();
        let control = self.control.hwnd().0 as isize;
        let pending = self.wallpaper_polling.clone();
        let spawned = std::thread::Builder::new()
            .name("pecofence-wallpaper-poll".into())
            .spawn(move || {
                let changed = pecofence_platform::com::MtaGuard::init()
                    .ok()
                    .and_then(|_com| wallpaper::signature())
                    .is_some_and(|current| Some(current) != expected);
                // A store cannot use AcqRel (it would panic in `atomic_store`); `swap` above can.
                pending.store(false, std::sync::atomic::Ordering::Release);
                if changed {
                    window::post_message(
                        HWND(control as *mut core::ffi::c_void),
                        WM_APP_WALLPAPER,
                        0,
                        0,
                    );
                }
            });
        if spawned.is_err() {
            // No worker: read on this thread, as before.
            self.wallpaper_polling
                .store(false, std::sync::atomic::Ordering::Release);
            self.check_wallpaper("poll");
        }
    }

    /// What a check does once the wallpaper has been read (also run on the startup snapshot,
    /// whose read happened on a worker).
    pub(super) fn follow_snapshot(
        &mut self,
        snapshot: &wallpaper::WallpaperSnapshot,
        reason: &str,
    ) {
        self.detect_live_wallpapers(snapshot);
        self.drop_stale_samples(snapshot);
        self.show_wallpaper(snapshot, reason);
        self.probe_backdrops(LIVE_REFRESH);
    }

    /// A new wallpaper makes every screen sample wrong at once: they were taken of the previous
    /// picture, so keeping one would show the old wallpaper until the next check.
    fn drop_stale_samples(&mut self, snapshot: &wallpaper::WallpaperSnapshot) {
        let signature = snapshot.signature();
        if self.shown_snapshot.as_deref() == Some(signature.as_str()) {
            return;
        }
        if !self.shown.is_empty() {
            tracing::info!(
                dropped = self.shown.len(),
                "wallpaper changed; screen samples dropped"
            );
        }
        self.shown.clear();
        self.shown_at = None;
        self.shown_snapshot = Some(signature);
    }

    /// Wallpaper-only refresh: reuse a recent desktop's pixels and preserve icon/geometry
    /// caches. Failed reads must not advance the signature, so the next check can retry.
    fn show_wallpaper(&mut self, snapshot: &wallpaper::WallpaperSnapshot, reason: &str) {
        let signature = backdrop_signature(snapshot, &self.live, &self.shown);
        if self.wallpaper_sig.as_ref() == Some(&signature) {
            return;
        }
        // The same files with new contents: the old set can never be shown again. Drop it
        // before inserting the new one so the byte cap does not evict another desktop's set.
        if let Some(old) = self.wallpaper_sig.as_deref()
            && supersedes(old, &signature)
        {
            self.wallpaper_cache.remove(old);
        }
        let started = Instant::now();
        let cached = self.wallpaper_cache.get(&signature);
        let cache_hit = cached.is_some();
        let backdrops = match cached {
            Some(backdrops) => backdrops,
            None => match build_snapshot_backdrops(
                &self.ctx.theme.borrow(),
                snapshot,
                &self.live,
                &self.shown,
                &signature,
            ) {
                Ok(backdrops) => {
                    self.wallpaper_cache
                        .insert(signature.clone(), backdrops.clone());
                    backdrops
                }
                Err(error) => {
                    tracing::debug!(reason, %error, "wallpaper not ready; retaining last backdrop");
                    return;
                }
            },
        };
        self.wallpaper_sig = Some(signature);
        *self.ctx.backdrops.borrow_mut() = backdrops.clone();
        for window in self.fences.values() {
            window.set_backdrops(backdrops.clone());
        }
        tracing::info!(
            reason,
            cache_hit,
            elapsed_ms = started.elapsed().as_millis(),
            "wallpaper refreshed"
        );
    }

    pub(super) fn on_system_settings_changed(&mut self) {
        self.refresh_language();
        self.ctx
            .motion
            .set_enabled(sysparams::client_area_animation());
        self.ctx
            .behavior
            .wheel_lines
            .set(sysparams::wheel_scroll_lines());
        self.apply_fonts();
        // Any broadcast that reaches us after the work area moved (taskbar, DPI, resolution
        // races) must re-layout, or every later set_fence_bounds normalizes against a stale
        // work area and the saved geometry drifts by the taskbar height. Once the monitors
        // settled, like a display change.
        let fresh = work_areas();
        if fresh != self.state.work_areas {
            tracing::info!("work areas changed behind a settings broadcast; re-laying out");
            window::set_timer(self.control.hwnd(), TIMER_WORKAREA, DISPLAY_SETTLE_MS);
            return;
        }
        self.refresh_visuals(false);
    }

    /// Icon labels follow the desktop's icon-title font (`SPI_GETICONTITLELOGFONT` times the
    /// Accessibility text-size factor, both re-read on WM_SETTINGCHANGE); titles follow the
    /// chrome's own title font. A theme file no longer names fonts: the v2 format is colours,
    /// material and motion only, so the system stays the single source of type.
    pub(super) fn apply_fonts(&mut self) {
        let titles = self.ctx.chrome.set_title_font(None, None).unwrap_or(false);
        let system = sysparams::icon_title_font();
        let text_scale = sysparams::text_scale_percent() as f32 / 100.0;
        let family = system.as_ref().map(|f| f.family.clone());
        let labels = family.as_ref().is_some_and(|family| {
            let size = system.as_ref().map(|f| f.size_dip).unwrap_or(12.0) * text_scale;
            let weight = system.as_ref().map(|f| f.weight).unwrap_or(400);
            self.ctx
                .chrome
                .set_icon_title_font(family, size, pecofence_render::FontWeight(weight))
                .unwrap_or(false)
        });
        if !titles && !labels {
            return;
        }
        tracing::info!(label = ?family, "fonts changed");
        let ids: Vec<FenceId> = self.fences.keys().copied().collect();
        for id in ids {
            if let Some(w) = self.fences.get(&id) {
                w.on_icon_font_changed();
            }
            self.apply_auto_height(id);
        }
    }

    /// Watches the `themes` folder once it exists; a watcher ends when its folder goes away.
    pub(super) fn sync_theme_watcher(&mut self) {
        if self.theme_watcher.as_ref().is_some_and(|w| w.is_running()) {
            return;
        }
        self.theme_watcher = None;
        let dir = self.state.themes_dir();
        if !dir.is_dir() {
            return;
        }
        let control = self.control.hwnd().0 as isize;
        let watcher = DirWatcher::start(&dir, move |_| {
            window::post_message(
                HWND(control as *mut core::ffi::c_void),
                WM_APP_THEMES_CHANGED,
                0,
                0,
            );
        });
        match watcher {
            Ok(w) => self.theme_watcher = Some(w),
            Err(e) => tracing::warn!(dir = %dir.display(), error = %e, "themes watcher failed"),
        }
    }

    /// A theme file was saved, added or removed: the fences take the chosen file as it is now,
    /// and Settings lists the folder again.
    pub(super) fn on_themes_changed(&mut self) {
        self.refresh_visuals(false);
        self.push_settings_state();
    }

    pub(super) fn refresh_visuals(&mut self, force: bool) {
        let mode = self.theme_override.unwrap_or_else(|| {
            pick_theme_mode(
                self.state.config.settings.theme,
                &Args {
                    light: false,
                    dark: false,
                    wallpaper_override: None,
                    portable: false,
                    no_hide_icons: false,
                    exit_after_ms: None,
                    dump_stats: false,
                    open_settings: false,
                    portal: None,
                    test_script: None,
                    instance: None,
                },
            )
        });
        let accent = systheme::accent_palette();
        let accent_changed = accent != self.accent;
        let loaded = load_custom_theme(&self.state);
        self.custom_theme_error = loaded.as_ref().err().cloned();
        let custom = loaded.ok().flatten();
        // A custom theme states its own `scheme` (`dark` or `light`): its tokens are authored
        // for that scheme, so following the Windows mode would render a dark theme on a light
        // system with mismatched ink. `--light` / `--dark` still force a mode for testing.
        let custom_mode = self
            .theme_override
            .or_else(|| custom.as_ref().map(|c| c.mode()));
        let mode = custom_mode.unwrap_or(mode);
        let style = custom
            .as_ref()
            .map_or(self.state.config.settings.theme_style, |c| c.base_style());
        let style_changed = self.ctx.theme.borrow().liquid_glass
            != (style == pecofence_core::ThemeStyle::LiquidGlass)
            || custom != self.custom_theme;
        if mode == self.theme_mode && !style_changed && !accent_changed && !force {
            return;
        }
        let theme_changed = mode != self.theme_mode || style_changed;
        let theme = theme_for(mode, style, custom.as_ref(), accent.as_ref());
        self.custom_theme = custom;
        if style_changed {
            // Before the fences take the theme, so their title rows lay out in its font.
            self.apply_fonts();
        }
        // The wallpaper sets are accent-independent and expensive: rebuild them only for a
        // mode change (or a forced refresh), not for a Settings › Colours retint.
        let backdrops = if theme_changed || force {
            // Theme/DPI/layout changes invalidate cached material recipes and coordinates.
            self.wallpaper_cache.clear();
            window::set_timer(
                self.control.hwnd(),
                TIMER_WALLPAPER_PREWARM,
                WALLPAPER_PREWARM_DELAY_MS,
            );
            match build_backdrop_sets(
                &theme,
                self.wallpaper_override.as_deref(),
                &self.live,
                &self.shown,
            ) {
                Ok((backdrops, signature)) => {
                    self.wallpaper_cache
                        .insert(signature.clone(), backdrops.clone());
                    self.wallpaper_sig = Some(signature);
                    backdrops
                }
                Err(error) => {
                    tracing::warn!(%error, "backdrop refresh deferred until wallpaper is readable");
                    self.wallpaper_sig = None;
                    window::post_message(self.control.hwnd(), WM_APP_WALLPAPER, 0, 0);
                    self.ctx.backdrops.borrow().clone()
                }
            }
        } else {
            self.ctx.backdrops.borrow().clone()
        };
        if mode != self.theme_mode {
            tray::set_dark_menus(mode == ThemeMode::Dark);
        }
        self.theme_mode = mode;
        self.accent = accent;
        *self.ctx.theme.borrow_mut() = theme;
        *self.ctx.backdrops.borrow_mut() = backdrops.clone();
        // Icon bitmaps are accent-independent: an accent-only change (Settings > Colours)
        // keeps them; a mode change or a forced refresh re-extracts them.
        if theme_changed || force {
            // Wallpaper uploads follow their backdrop set: a rebuilt set uploads afresh.
            self.ctx.bitmaps.borrow_mut().clear_keyed();
        }
        let shadow = shadow_style_for(&theme);
        self.ctx.shadow_style.set(shadow);
        if let Some(h) = &self.settings {
            if theme_changed {
                h.set_theme(mode, theme.liquid_glass);
            }
            self.push_settings_state();
        }
        for w in self.fences.values() {
            w.set_theme(theme, backdrops.clone(), shadow);
        }
        // The theme's micro-animation budget reaches the fences through the shared `Motion`:
        // both it and the system's reduced-motion switch decide whether anything breathes.
        self.ctx
            .motion
            .set_theme(self.custom_theme.as_ref().map(|c| c.motion));
        // Leaving Liquid Glass stops the draws that would otherwise release old textures.
        self.ctx.bitmaps.borrow_mut().prune_wallpapers();
        if style_changed {
            // Liquid Glass needs about 60 MB more GPU memory than Fluent: the next idle point
            // reads the new style's baseline instead of rebuilding the render stack for it.
            self.gpu_baseline = None;
        }
        tracing::info!(?mode, ?style, accent = ?accent.map(|a| a.accent), "theme refreshed");
    }

    /// Global icon tint / chameleon / shortcut arrows changed: flush the caches and let icons
    /// reload processed.
    pub(super) fn apply_icon_variant(&mut self) {
        let variant = icon_variant_for(&self.state.config.settings.icons);
        if self.ctx.icons.borrow_mut().set_variant(variant) {
            self.ctx.bitmaps.borrow_mut().clear_keyed();
            for w in self.fences.values() {
                w.drop_icons();
            }
        }
    }
}

#[cfg(test)]
mod bundled_theme_tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nodra-theme-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_bundled_themes_are_valid_v2_files() {
        // The four files embedded in the executable are always available to pick; a broken one
        // would show an error as soon as it is selected.
        for (stem, text) in BUNDLED_THEMES {
            let parsed = pecofence_render::ThemeV2::parse(text)
                .unwrap_or_else(|e| panic!("bundled theme {stem} does not parse: {e}"));
            assert_eq!(parsed.meta.id, stem);
        }
    }

    #[test]
    fn embedded_themes_load_without_a_folder_and_user_files_shadow_them() {
        let dir = temp_dir("load");
        for (stem, text) in BUNDLED_THEMES {
            let theme = read_theme(stem, &dir).unwrap_or_else(|e| panic!("{stem}: {e}"));
            assert_eq!(theme.meta.id, stem);
            assert!(theme.meta.name == pecofence_render::ThemeV2::parse(text).unwrap().meta.name);
        }
        // A user theme in the folder loads by its file stem, and a user file named like an
        // embedded theme takes precedence over it.
        let custom =
            "[meta]\nversion = 2\nid = \"mine\"\nname = \"Mine\"\n[colors]\naccent = \"#123456\"\n"
                .to_string();
        std::fs::write(dir.join("my-theme.toml"), &custom).unwrap();
        let mine = read_theme("my-theme", &dir).unwrap();
        assert_eq!(mine.meta.name, "Mine");
        assert_eq!(
            mine.colors.accent,
            pecofence_render::ThemeV2::parse_color("#123456").unwrap()
        );
        std::fs::write(dir.join("xuanjin-royal.toml"), &custom).unwrap();
        let shadowed = read_theme("xuanjin-royal", &dir).unwrap();
        assert_eq!(shadowed.meta.name, "Mine");
        // A missing theme still reports that it cannot be read.
        assert!(read_theme("does-not-exist", &dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_list_merges_embedded_themes_with_user_files() {
        let dir = temp_dir("list");
        // No folder at all: the four embedded themes are listed.
        let none = dir.join("missing");
        let names = merged_theme_names(&none);
        assert_eq!(names.len(), BUNDLED_THEMES.len());
        for (stem, _) in BUNDLED_THEMES {
            assert!(names.iter().any(|(s, _)| s == stem), "missing {stem}");
        }
        // A user theme joins the list; a user file named like an embedded one replaces its
        // display name instead of adding a duplicate.
        let custom = "[meta]\nversion = 2\nid = \"mine\"\nname = \"Mine\"\n";
        std::fs::write(dir.join("my-theme.toml"), custom).unwrap();
        std::fs::write(
            dir.join("liuli-aurora.toml"),
            "[meta]\nversion = 2\nid = \"liuli-aurora\"\nname = \"My Aurora\"\n",
        )
        .unwrap();
        let names = merged_theme_names(&dir);
        assert_eq!(names.len(), BUNDLED_THEMES.len() + 1);
        assert!(names.iter().any(|(s, n)| s == "my-theme" && n == "Mine"));
        assert!(names.iter().filter(|(s, _)| s == "liuli-aurora").count() == 1);
        assert!(
            names
                .iter()
                .any(|(s, n)| s == "liuli-aurora" && n == "My Aurora")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_bundled_copies_are_removed_and_edited_ones_kept() {
        let dir = temp_dir("stale");
        // Every embedded theme written as a loose file (as earlier versions did): all removed.
        for (stem, text) in BUNDLED_THEMES {
            std::fs::write(dir.join(format!("{stem}.toml")), text).unwrap();
        }
        assert_eq!(remove_bundled_theme_copies(&dir), BUNDLED_THEMES.len());
        for (stem, _) in BUNDLED_THEMES {
            assert!(!dir.join(format!("{stem}.toml")).exists());
        }
        // A copy that differs from the embedded theme is a user's edit and must stay; a copy
        // whose only difference is line endings / BOM / trailing whitespace is still removed.
        std::fs::write(dir.join("xuanjin-royal.toml"), "# mine\n").unwrap();
        let (stem, text) = BUNDLED_THEMES[1];
        std::fs::write(
            dir.join(format!("{stem}.toml")),
            format!("\u{FEFF}{}", text.replace('\n', "\r\n")),
        )
        .unwrap();
        let user = dir.join("my-theme.toml");
        std::fs::write(&user, "[meta]\nversion = 2\nid = \"mine\"\n").unwrap();
        assert_eq!(remove_bundled_theme_copies(&dir), 1);
        assert_eq!(
            std::fs::read_to_string(dir.join("xuanjin-royal.toml")).unwrap(),
            "# mine\n"
        );
        assert!(!dir.join(format!("{stem}.toml")).exists());
        assert!(user.exists());
        // Running again with no stale copies changes nothing.
        assert_eq!(remove_bundled_theme_copies(&dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod prewarm_tests {
    use super::other_desktop_snapshots;
    use pecofence_platform::RECT;
    use pecofence_platform::wallpaper::{MonitorWallpaper, Position, WallpaperSnapshot};
    use std::path::PathBuf;

    #[test]
    fn other_desktops_nearest_first_each_picture_once() {
        let rect = |right| RECT {
            left: 0,
            top: 0,
            right,
            bottom: 10,
        };
        let current = WallpaperSnapshot {
            position: Position::Fill,
            background: [0, 0, 0],
            monitors: vec![
                MonitorWallpaper {
                    monitor_id: "live".into(),
                    rect: rect(10),
                    path: Some("C:/here.jpg".into()),
                },
                // Disconnected output: stays without a picture.
                MonitorWallpaper {
                    monitor_id: "gone".into(),
                    rect: rect(0),
                    path: None,
                },
            ],
        };
        let desk = |n: u8, path: Option<&str>| ([n; 16], path.map(PathBuf::from));
        let desktops = [
            desk(0, Some("C:/a.jpg")),
            desk(1, Some("C:/b.jpg")),
            desk(2, Some("C:/here.jpg")),
            desk(3, None),
            desk(4, Some("C:/A.JPG")),
            desk(5, Some("C:/c.jpg")),
        ];
        let paths: Vec<Vec<Option<PathBuf>>> =
            other_desktop_snapshots(&current, &desktops, Some([2; 16]))
                .into_iter()
                .map(|s| s.monitors.into_iter().map(|m| m.path).collect())
                .collect();
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(
            paths,
            vec![
                // The current desktop (2) and desktop 3 (no picture of its own) are skipped;
                // desktop 4's picture is desktop 0's in another spelling, listed once.
                vec![p("C:/b.jpg"), None],
                vec![p("C:/A.JPG"), None],
                vec![p("C:/c.jpg"), None],
            ]
        );
    }
}

#[cfg(test)]
mod tray_icon_tests {
    use super::tray_icon_image;

    /// Premultiplied, with the rounded plate of the replaced glyph: transparent corners, an
    /// opaque centre (the picture is fully opaque).
    #[test]
    fn tray_icon_is_premultiplied_with_rounded_corners() {
        for size in [16, 20, 24, 32, 48] {
            let px = tray_icon_image(size, [0, 0, 0], true);
            assert_eq!(px.len(), (size * size * 4) as usize);
            assert!(px.chunks(4).any(|c| c[3] > 0), "empty mark at {size}");
            for c in px.chunks(4) {
                assert!(
                    c[0] <= c[3] && c[1] <= c[3] && c[2] <= c[3],
                    "not premultiplied"
                );
            }
            assert!(
                px[3] < 40,
                "corner pixel must be (nearly) transparent at {size}"
            );
            let centre = (((size / 2) * size + size / 2) * 4) as usize;
            assert_eq!(px[centre + 3], 255, "plate must be opaque at {size}");
        }
    }

    /// Writes raw BGRA dumps for a visual check: `cargo test -p pecofence tray_icon_dump -- --ignored`.
    #[test]
    #[ignore]
    fn tray_icon_dump() {
        for size in [16, 20, 24, 32, 48, 64] {
            let px = tray_icon_image(size, [0, 0, 0], true);
            std::fs::write(format!("../../.cache/tray-{size}.bgra"), px).unwrap();
        }
    }
}
