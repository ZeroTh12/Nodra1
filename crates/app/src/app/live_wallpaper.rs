//! Live wallpapers (Wallpaper Engine, Lively, ...) hide the Windows wallpaper behind their
//! player window, so the backdrops follow that window instead of the picture Explorer reports
//! (feedback #24). A capture is a still picture: Liquid Glass frosts it (see
//! `MonitorRecipe::show_live`), and it is taken again for a new window, when the desktop comes to
//! the front, and once a minute while a fence on that monitor can be seen.
//!
//! A live wallpaper is not the only way the reported picture goes stale, and a player's window
//! is not always capturable. Both failures used to end the same way: the fence kept showing the
//! *reported* picture, which is the wallpaper the user replaced — a photo of a different desktop
//! behind a glass panel over the real one. So the probe has a second job: when a monitor has no
//! capture, it compares the reported picture against a cheap sample of what is actually on
//! screen, and when they differ it builds the backdrop from that sample instead
//! ([`ScreenSample`]). An approximation of the right wallpaper always beats an exact picture of
//! the wrong one.

use super::visuals::{
    MonitorRecipe, SCREEN_DOWNSCALE, ScreenSample, backdrop_signature, monitor_recipes,
    wallpaper_snapshot,
};
use super::*;
use crate::commands::WM_APP_LIVE_WALLPAPER;
use pecofence_platform::live_wallpaper;
use pecofence_platform::screen_sample;

/// A visible fence's backdrop catches up with the live wallpaper this often.
pub(super) const LIVE_REFRESH: Duration = Duration::from_secs(60);
/// The desktop came to the front: no new capture if the last one is this recent.
pub(super) const LIVE_FRONT_REFRESH: Duration = Duration::from_secs(2);
/// A new window is captured again at every check (at most every `LIVE_SETTLE_REFRESH`) for
/// this long: a player that just started can show a black or half-loaded picture for seconds.
const LIVE_SETTLE: Duration = Duration::from_secs(15);
const LIVE_SETTLE_REFRESH: Duration = Duration::from_secs(3);
/// Switching to another wallpaper, a player can close a moment before the next one shows: a
/// monitor goes back to the Windows wallpaper once its window is missing this long.
const LIVE_GONE_AFTER: Duration = Duration::from_secs(2);
/// A probe whose result has not come back after this is given up (see `probe_backdrops`).
const LIVE_CAPTURE_GIVE_UP: Duration = Duration::from_secs(30);
/// Captures are kept this many times smaller than the monitor: Fluent builds its backdrop at
/// that size, and frosted glass shows no more detail.
const CAPTURE_DOWNSCALE: u32 = 4;
/// How often the reported picture is checked against the screen. Long enough to cost nothing on
/// a busy machine, short enough that switching a wallpaper app off or on is noticed quickly.
const VERIFY_REFRESH: Duration = Duration::from_secs(10);
/// The same check while no program paints the desktop: the reported picture cannot be stale
/// then, so the screen is read only as a safety net for a player that has no window of its own
/// (a wallpaper tool drawing straight into Explorers list view). Six times rarer means six
/// times less of the one cost that matters on an idle machine — a full read-back of the screen.
const VERIFY_REFRESH_IDLE: Duration = Duration::from_secs(60);
/// Cell grid of the comparison: 12 x 8 blocks over a monitor. Coarse on purpose — the tints and
/// the frost a backdrop applies must not be able to flip the verdict, while a different picture
/// always differs in several blocks.
const CELLS_X: u32 = 12;
const CELLS_Y: u32 = 8;
/// Mean difference between the reported picture and the screen (0..=255) under which they are
/// taken to be the same wallpaper. A different picture scores tens; the same one, sampled a
/// moment apart and through a slightly different colour pipeline, scores a few.
const SAME_WALLPAPER_MAX_DIFF: f32 = 12.0;

/// The live wallpaper covering one monitor.
#[derive(Clone)]
pub(super) struct LiveWallpaper {
    /// The monitor as the wallpaper snapshot lists it (virtual-screen pixels).
    pub(super) monitor: RECT,
    hwnd: isize,
    /// When `hwnd` first covered the monitor.
    since: Instant,
    /// Since when no window covers the monitor.
    missing: Option<Instant>,
    /// The last good capture of the monitor; until one works its backdrop shows the Windows
    /// wallpaper. A new window keeps the previous window's capture until its own.
    pub(super) image: Option<Arc<Image>>,
    /// The window and time of the last capture attempt.
    attempted: Option<(isize, Instant)>,
}

/// One monitor's share of a probe: what to do there before building its backdrop.
struct ProbeItem {
    recipe: MonitorRecipe,
    /// The live wallpaper window to capture, `None` when the monitor has none.
    target: Option<isize>,
    /// Whether to compare the reported picture with the screen on this monitor.
    verify: bool,
    /// Whether an existing sample is old enough to be taken again. A fresh one is kept, so a
    /// desktop whose wallpaper simply cannot be captured does not re-upload its textures on
    /// every check.
    refresh_sample: bool,
}

/// What the worker hands back.
pub(super) struct Probed {
    /// Per monitor: the recipe (with its new capture or sample), the window a capture worked
    /// for, and the backdrop image built from it.
    built: Vec<(MonitorRecipe, Option<isize>, Image)>,
    /// The monitors that really show something else, with the sample to build from.
    shown: Vec<ScreenSample>,
    /// Every monitor that was checked and whether the reported picture was what it shows.
    checked: Vec<(RECT, bool)>,
    /// Whether anything came back that a backdrop should show: a capture, a new sample, or a
    /// monitor whose verdict flipped. Without it the current backdrops are left alone.
    changed: bool,
}

/// A probe running on a worker thread, with every monitor's backdrop built from it there: the
/// Windows wallpaper of a monitor without a live one is decoded off the UI thread too.
pub(super) struct LiveCapture {
    /// The backdrops shown and `BackdropCache::generation` when it started: a rebuild since
    /// (theme, wallpaper, monitors) makes its set stale.
    shown_sig: Option<String>,
    generation: u64,
    snapshot: wallpaper::WallpaperSnapshot,
    file_signature: String,
    started: Instant,
    result: Arc<Mutex<Option<std::result::Result<Probed, String>>>>,
    thread: std::thread::JoinHandle<()>,
}

/// The window's rectangle and opaque pixels, `CAPTURE_DOWNSCALE` times smaller (see
/// `live_wallpaper::capture_best`); `None` when nothing usable was drawn.
fn capture(hwnd: isize) -> Option<(RECT, Image)> {
    live_wallpaper::capture_best(
        HWND(hwnd as *mut core::ffi::c_void),
        |bgra, width, height| {
            let mut image = Image::downscale_pixels(bgra, width, height, CAPTURE_DOWNSCALE);
            for px in image.bgra.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            draws_a_picture(&image).then_some(image)
        },
    )
}

/// Whether a capture holds a picture rather than a single flat colour.
///
/// A window whose content lives in a D3D swapchain comes back black (or flat) from
/// `PrintWindow` even while the monitor is covered, and a black "wallpaper" is not better than
/// the reported picture — worse, it would hide the fact that the monitor shows something else.
/// Such a capture is discarded so the probe falls back to the screen sample.
pub(super) fn draws_a_picture(image: &Image) -> bool {
    if image.width == 0 || image.height == 0 {
        return false;
    }
    // Every 7th pixel of a monitor/4 image: about 5 k samples for 4K, still enough to catch a
    // flat fill.
    let mut lo = [255u8; 3];
    let mut hi = [0u8; 3];
    let mut step = 0usize;
    for px in image.bgra.as_chunks::<4>().0 {
        step += 1;
        if !step.is_multiple_of(7) {
            continue;
        }
        for (channel, value) in [px[2], px[1], px[0]].into_iter().enumerate() {
            lo[channel] = lo[channel].min(value);
            hi[channel] = hi[channel].max(value);
        }
        if (0..3).any(|c| hi[c] as i32 - lo[c] as i32 > 2) {
            return true;
        }
    }
    false
}

/// `monitor`'s part of a capture of the window at `window`.
fn monitor_part(window: RECT, shot: &Image, monitor: RECT) -> Image {
    let d = CAPTURE_DOWNSCALE as i32;
    shot.crop(
        (monitor.left - window.left) / d,
        (monitor.top - window.top) / d,
        (monitor.right - monitor.left + d - 1) / d,
        (monitor.bottom - monitor.top + d - 1) / d,
    )
}

/// Fills `holes` (fences, a window covering the desktop) in from the pixels around them, so a
/// sample carries no hole where the wallpaper is only hidden, not missing.
fn filled(mut image: Image, monitor: RECT, holes: &[(i32, i32, i32, i32)]) -> Arc<Image> {
    pecofence_render::backdrop::fill_holes(
        &mut image,
        (monitor.left, monitor.top),
        SCREEN_DOWNSCALE,
        holes,
    );
    Arc::new(image)
}

/// Whether a program is painting the desktop itself right now — Wallpaper Engine, Lively, a
/// wallpaper app hosting its surface in a `WorkerW`. Only then can the picture Explorer reports
/// be the one that was replaced.
///
/// One enumeration of the shells' children (about 40 to 90 us), so a caller can decide whether
/// the screen is worth reading: that read is a full read-back of the desktop, 22 ms for
/// 2560 x 1600, and it dominates the cost of starting up.
pub(super) fn a_player_paints_the_desktop() -> bool {
    !live_wallpaper::windows().is_empty()
}

/// Where the foreground window covers the desktop, as holes for [`shown_state`]: the pixels
/// under it are that program, not the wallpaper, so they are left out of the comparison.
pub(super) fn foreground_holes() -> Vec<(i32, i32, i32, i32)> {
    foreground_rect()
        .map(|f| vec![(f.left, f.top, f.right, f.bottom)])
        .unwrap_or_default()
}

fn covers(outer: RECT, inner: RECT) -> bool {
    outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// What stands above the fences, read in one pass down the z-order: the fences no other window
/// covers, and the windows that are above them.
///
/// A window above a fence is in front of the desktop, so the screen there shows that window and
/// not the wallpaper: the fence behind it cannot be checked, and its area is left out of the
/// comparison. A window *under* a fence hides nothing, which is why the pass stops at the fence.
struct Above {
    /// Fences no window covers: the only ones worth checking.
    fences: Vec<RECT>,
    /// Windows of other programs in front of the fences, as holes for the sample.
    windows: Vec<(i32, i32, i32, i32)>,
}

fn above_the_fences(fences: &[(HWND, RECT)]) -> Above {
    let own = std::process::id();
    let shell = desktop::window_pid(desktop::shell_window());
    let mut windows: Vec<(i32, i32, i32, i32)> = Vec::new();
    let mut rects: Vec<RECT> = Vec::new();
    let mut visible = Vec::new();
    let mut left = fences.len();
    for hwnd in desktop::top_level_windows() {
        if let Some((_, rect)) = fences.iter().find(|(h, _)| *h == hwnd) {
            if !rects.iter().any(|above| covers(*above, *rect)) {
                visible.push(*rect);
            }
            left -= 1;
            if left == 0 {
                break;
            }
            continue;
        }
        let pid = desktop::window_pid(hwnd);
        if pid == own || pid == shell {
            continue;
        }
        if !desktop::is_visible(hwnd) || desktop::is_iconic(hwnd) || desktop::is_cloaked(hwnd) {
            continue;
        }
        let rect = window::window_rect(hwnd);
        if rect.right <= rect.left || rect.bottom <= rect.top {
            continue;
        }
        windows.push((rect.left, rect.top, rect.right, rect.bottom));
        rects.push(rect);
    }
    Above {
        fences: visible,
        windows,
    }
}

/// Is the picture `recipe` names the one this monitor really shows, and if it is not, the sample
/// to show instead — one screen read for both answers.
///
/// `None` when it cannot be told: no picture, a position that cannot be compared (see
/// [`MonitorRecipe::reported_cells`]), a screen sample that does not line up, or too much of the
/// screen hidden behind fences and windows to judge. A `None` always keeps the reported picture,
/// so an unreadable desktop never turns into a wrong backdrop. A screen sample that is one flat
/// colour is no answer either: Explorer has not painted the desktop yet, which is what a start
/// right after sign-in sees.
pub(super) fn shown_state(
    recipe: &MonitorRecipe,
    holes: &[(i32, i32, i32, i32)],
) -> (Option<bool>, Option<Arc<Image>>) {
    let monitor = recipe.rect();
    let Some(reference) = recipe.reported_cells(CELLS_X, CELLS_Y, holes) else {
        tracing::debug!(
            ?monitor,
            "no picture to compare; keeping the reported wallpaper"
        );
        return (None, None);
    };
    let Some(sample) = screen_sample::grab_for(monitor, SCREEN_DOWNSCALE) else {
        tracing::debug!(
            ?monitor,
            "screen not readable; keeping the reported wallpaper"
        );
        return (None, None);
    };
    let on_screen = Image {
        width: sample.width,
        height: sample.height,
        bgra: sample.bgra,
    };
    let Some((difference, comparable)) = compare(&reference, &on_screen, monitor, holes) else {
        tracing::debug!(
            ?monitor,
            "too little of the screen is clear of windows to compare; keeping the reported \
             wallpaper"
        );
        return (None, None);
    };
    let same = difference <= SAME_WALLPAPER_MAX_DIFF;
    tracing::debug!(
        ?monitor,
        difference,
        comparable,
        same,
        "compared the reported wallpaper with the screen"
    );
    if same {
        // The reported picture is what the monitor shows: the sample is dropped, not kept.
        return (Some(true), None);
    }
    if !draws_a_picture(&on_screen) {
        tracing::debug!(
            ?monitor,
            "the screen is one flat colour; keeping the reported wallpaper"
        );
        return (None, None);
    }
    (Some(false), Some(filled(on_screen, monitor, holes)))
}

/// Mean difference (0..=255) between the reported picture's cells and the same cells of `screen`,
/// and how many cells `holes` left visible. `None` when too few are visible to judge.
fn compare(
    reference: &[Option<[f32; 3]>],
    screen: &Image,
    monitor: RECT,
    holes: &[(i32, i32, i32, i32)],
) -> Option<(f32, usize)> {
    let cells = screen.masked_cells(
        CELLS_X,
        CELLS_Y,
        (monitor.left, monitor.top),
        SCREEN_DOWNSCALE,
        holes,
    );
    let comparable = cells.iter().filter(|cell| cell.is_some()).count();
    let difference = pecofence_render::backdrop::mean_cell_difference(reference, &cells)?;
    Some((difference, comparable))
}

/// On the worker: captures each monitor's target window (once per window, which may span
/// monitors), checks the reported picture where asked, and builds every monitor's backdrop
/// image. A capture that failed or came back flat leaves the recipe's previous capture.
fn probe_and_build(mut work: Vec<ProbeItem>, holes: Vec<(i32, i32, i32, i32)>) -> Result<Probed> {
    let mut shots: Vec<(isize, Option<(RECT, Image)>)> = Vec::new();
    let mut built = Vec::new();
    let mut settled = Vec::new();
    let mut shown = Vec::new();
    let mut checked = Vec::new();
    let mut changed = false;
    for item in &mut work {
        let mut captured = None;
        if let Some(hwnd) = item.target {
            if !shots.iter().any(|(h, _)| *h == hwnd) {
                shots.push((hwnd, capture(hwnd)));
            }
            let shot = shots.iter().find(|(h, _)| *h == hwnd);
            if let Some((_, Some((window, image)))) = shot {
                item.recipe
                    .show_live(Arc::new(monitor_part(*window, image, item.recipe.rect())));
                captured = Some(hwnd);
                changed = true;
            }
        }
        // A live window whose content cannot be read is exactly the case the sample exists for:
        // the monitor is covered by something that is not the reported picture.
        if captured.is_none() && item.verify {
            let monitor = item.recipe.rect();
            let had_sample = item.recipe.has_screen();
            match shown_state(&item.recipe, &holes) {
                (Some(true), _) => {
                    checked.push((monitor, true));
                    if had_sample {
                        // The reported picture is what the monitor displays: drop the sample
                        // kept from when it was not, so the sharp picture comes back.
                        item.recipe.clear_screen();
                        changed = true;
                    }
                }
                (Some(false), sampled) => {
                    checked.push((monitor, false));
                    // The sample that reached the verdict is the one to show: a second read of
                    // the screen would be the same pixels twice the work.
                    if (!had_sample || item.refresh_sample)
                        && let Some(sample) = sampled
                    {
                        item.recipe.show_screen(sample.clone());
                        shown.push(ScreenSample {
                            monitor,
                            image: sample,
                            at: Instant::now(),
                        });
                        changed = true;
                    }
                }
                // Cannot tell: keep what is already shown.
                (None, _) => {}
            }
        }
        settled.push((item.recipe.clone(), captured));
    }
    if !changed {
        // Nothing to show differently: skip the decode of every monitor's picture, which is the
        // expensive half of a probe that found nothing new.
        return Ok(Probed {
            built: Vec::new(),
            shown,
            checked,
            changed,
        });
    }
    for (recipe, captured) in settled {
        let image = recipe.build_image()?;
        built.push((recipe, captured, image));
    }
    Ok(Probed {
        built,
        shown,
        checked,
        changed,
    })
}

/// The foreground window's rectangle when it belongs to another program than Explorer and this
/// one. The fences sit under other programs' windows: it hides the fences inside it, and a
/// maximized or full-screen window every fence on its monitor.
fn foreground_rect() -> Option<RECT> {
    let root = desktop::root_ancestor(desktop::foreground_window());
    let pid = desktop::window_pid(root);
    let other = !root.0.is_null()
        && pid != std::process::id()
        && pid != desktop::window_pid(desktop::shell_window());
    other.then(|| window::window_rect(root))
}

impl App {
    /// Follows which monitors a live wallpaper covers (`live_wallpaper::windows`, ~40 us). A
    /// monitor without one goes back to the Windows wallpaper.
    pub(super) fn detect_live_wallpapers(&mut self, snapshot: &wallpaper::WallpaperSnapshot) {
        let windows = live_wallpaper::windows();
        let mut gone = std::mem::take(&mut self.live);
        for m in &snapshot.monitors {
            let known = gone.iter().position(|l| l.monitor == m.rect);
            let known = known.map(|i| gone.swap_remove(i));
            match (live_wallpaper::covering(&windows, m.rect), known) {
                (Some((hwnd, _)), known) => {
                    let entry = known.unwrap_or_else(|| {
                        let class = desktop::class_name(hwnd);
                        tracing::info!(
                            monitor = ?m.rect,
                            class = %class,
                            "live wallpaper found; backdrops follow it"
                        );
                        LiveWallpaper {
                            monitor: m.rect,
                            hwnd: 0,
                            since: Instant::now(),
                            missing: None,
                            image: None,
                            attempted: None,
                        }
                    });
                    let hwnd = hwnd.0 as isize;
                    let since = if hwnd == entry.hwnd {
                        entry.since
                    } else {
                        Instant::now()
                    };
                    self.live.push(LiveWallpaper {
                        hwnd,
                        since,
                        missing: None,
                        ..entry
                    });
                }
                (None, Some(mut entry)) => {
                    let since = *entry.missing.get_or_insert_with(Instant::now);
                    if since.elapsed() < LIVE_GONE_AFTER {
                        self.live.push(entry);
                    } else {
                        gone.push(entry);
                    }
                }
                (None, None) => {}
            }
        }
        for l in gone {
            tracing::info!(
                monitor = ?l.monitor,
                "live wallpaper gone; backdrops follow the Windows wallpaper"
            );
        }
    }

    /// Whether the reported pictures are due to be checked against the screen. Per monitor the
    /// check only runs where no capture is showing (see `probe_backdrops`): a live wallpaper
    /// that is being captured fine needs no comparison.
    fn verify_due(&self) -> bool {
        // The idle figure comes from the machine's tier: a full screen read-back on a 2012
        // laptop is several times the 22 ms it costs here, so the safety net runs less often.
        let idle = Duration::from_secs(self.ctx.tier.verify_refresh_s).max(VERIFY_REFRESH_IDLE);
        let cadence = if self.live.is_empty() {
            idle
        } else {
            VERIFY_REFRESH.min(idle)
        };
        self.shown_at.is_none_or(|at| at.elapsed() >= cadence)
    }

    /// Whether this monitor's backdrop already comes from a capture of a live wallpaper.
    fn has_capture(&self, monitor: RECT) -> bool {
        self.live
            .iter()
            .any(|l| l.monitor == monitor && l.image.is_some())
    }

    /// Starts a worker doing what is due on the monitors a fence can be seen on: capturing the
    /// live wallpapers (`min_age` applies) and checking that the reported wallpaper is really
    /// the one displayed.
    pub(super) fn probe_backdrops(&mut self, min_age: Duration) {
        let due = |l: &LiveWallpaper| {
            let min_age = if l.since.elapsed() < LIVE_SETTLE {
                min_age.min(LIVE_SETTLE_REFRESH)
            } else {
                min_age
            };
            l.attempted
                .is_none_or(|(hwnd, at)| hwnd != l.hwnd || at.elapsed() >= min_age)
        };
        // A job whose result has not come back is given up, so it cannot stop every later
        // probe. Its worker may still wait in PrintWindow for the player's thread, with a
        // full-size bitmap: while one given-up worker still waits, the next job is kept.
        let abandoned_waits = self
            .live_abandoned
            .as_ref()
            .is_some_and(|thread| !thread.is_finished());
        if let Some(job) = self.live_capture.take_if(|job| {
            job.started.elapsed() >= LIVE_CAPTURE_GIVE_UP
                && (job.thread.is_finished() || !abandoned_waits)
        }) {
            tracing::warn!("backdrop probe brought no result; starting again");
            if !job.thread.is_finished() {
                self.live_abandoned = Some(job.thread);
            }
        }
        if self.live_capture.is_some() || pecofence_core::brand::var_os("PECOFENCE_SOLID").is_some()
        {
            return;
        }
        let live_due = self.live.iter().any(due);
        let verify = self.verify_due();
        if !live_due && !verify {
            return;
        }
        // Only monitors a fence actually stands on are worth the work, and never while another
        // program covers that fence: what the screen shows there is not the wallpaper.
        let showing: Vec<(HWND, RECT)> = self
            .fences
            .values()
            .map(FenceWindow::hwnd)
            .filter(|&h| desktop::is_visible(h) && !desktop::is_cloaked(h))
            .map(|h| (h, window::window_rect(h)))
            .collect();
        let Above {
            fences,
            windows: above,
        } = above_the_fences(&showing);
        if fences.is_empty() {
            // Nothing a fence stands on can be seen, so nothing the screen shows there is the
            // wallpaper: a probe now would sample what covers the fences instead. Whatever
            // sample was *already* taken is kept, but only until the desktop comes back — the
            // next check has to look again rather than trust a sample of a covered screen.
            for sample in &mut self.shown {
                if sample.at.elapsed() < LIVE_REFRESH {
                    sample.at = sample.at.checked_sub(LIVE_REFRESH).unwrap_or(sample.at);
                }
            }
            tracing::trace!(
                visible = self.fences.len(),
                "backdrop probe skipped; every fence is covered"
            );
            return;
        }
        let now = Instant::now();
        let mut targets: Vec<(RECT, isize)> = Vec::new();
        for l in self.live.iter_mut().filter(|l| due(l)) {
            let m = l.monitor;
            if covers_any(&fences, m) {
                l.attempted = Some((l.hwnd, now));
                targets.push((m, l.hwnd));
            }
        }
        let Ok(snapshot) = wallpaper_snapshot(self.wallpaper_override.as_deref()) else {
            return;
        };
        let theme = *self.ctx.theme.borrow();
        // Everything that shows something other than the wallpaper: the fences, the windows in
        // front of them, and this program's own settings window.
        let mut holes: Vec<(i32, i32, i32, i32)> = showing
            .iter()
            .map(|(_, f)| (f.left, f.top, f.right, f.bottom))
            .collect();
        holes.extend(above);
        if let Some(host) = &self.settings {
            let r = window::window_rect(host.hwnd());
            holes.push((r.left, r.top, r.right, r.bottom));
        }
        let work: Vec<_> = monitor_recipes(&theme, &snapshot, &self.live, &self.shown)
            .into_iter()
            .map(|recipe| {
                let m = recipe.rect();
                let target = targets.iter().find(|(t, _)| *t == m).map(|(_, hwnd)| *hwnd);
                ProbeItem {
                    recipe,
                    target,
                    // Checked only where a fence stands, only while the check is due, and only
                    // when no capture already covers the monitor.
                    verify: verify && covers_any(&fences, m) && !self.has_capture(m),
                    refresh_sample: self
                        .shown
                        .iter()
                        .find(|s| s.monitor == m)
                        .is_none_or(|s| s.at.elapsed() >= LIVE_REFRESH),
                }
            })
            .collect();
        if !work.iter().any(|i| i.target.is_some() || i.verify) {
            tracing::trace!(
                live = self.live.len(),
                verify,
                "backdrop probe skipped; nothing to capture or check"
            );
            return;
        }
        self.shown_at = Some(now);
        let result = Arc::new(Mutex::new(None));
        let spawned = {
            let result = result.clone();
            let control = self.control.hwnd().0 as isize;
            std::thread::Builder::new()
                .name("pecofence-live-wallpaper".into())
                .spawn(move || {
                    let probed = pecofence_platform::com::MtaGuard::init()
                        .and_then(|_com| probe_and_build(work, holes))
                        .map_err(|error| error.to_string());
                    if let Ok(mut slot) = result.lock() {
                        *slot = Some(probed);
                    }
                    window::post_message(
                        HWND(control as *mut core::ffi::c_void),
                        WM_APP_LIVE_WALLPAPER,
                        0,
                        0,
                    );
                })
        };
        let thread = match spawned {
            Ok(thread) => thread,
            Err(error) => {
                tracing::warn!(%error, "backdrop probe thread failed to start");
                return;
            }
        };
        self.live_capture = Some(LiveCapture {
            shown_sig: self.wallpaper_sig.clone(),
            generation: self.wallpaper_cache.generation(),
            file_signature: snapshot.signature(),
            snapshot,
            started: now,
            result,
            thread,
        });
    }

    /// The worker finished: keep the captures that worked, record what the monitors really show,
    /// and display the backdrops built from them. Without a new capture or verdict the current
    /// backdrop stays; after a rebuild meanwhile the backdrops are built again.
    pub(super) fn finish_live_capture(&mut self) {
        let Some(job) = self.live_capture.take() else {
            return;
        };
        let Some(result) = job.result.lock().ok().and_then(|mut slot| slot.take()) else {
            self.live_capture = Some(job);
            return;
        };
        let Probed {
            built,
            shown,
            checked,
            changed,
        } = match result {
            Ok(probed) => probed,
            Err(error) => {
                tracing::debug!(%error, "backdrop probe failed");
                return;
            }
        };
        let mut captured = 0;
        for (recipe, hwnd, _) in &built {
            if let Some(hwnd) = *hwnd
                && let Some(live) = self
                    .live
                    .iter_mut()
                    .find(|l| l.monitor == recipe.rect() && l.hwnd == hwnd)
            {
                live.image = recipe.live.clone();
                captured += 1;
            }
        }
        if !checked.is_empty() {
            // A monitor that reports the picture now is no longer sampled; one that does not
            // keeps a fresh sample. Anything not checked keeps what it had.
            self.shown
                .retain(|s| !checked.iter().any(|(m, ok)| *m == s.monitor && *ok));
            for sample in shown {
                match self.shown.iter_mut().find(|s| s.monitor == sample.monitor) {
                    Some(existing) => existing.image = sample.image,
                    None => self.shown.push(sample),
                }
            }
        }
        tracing::debug!(
            captured,
            checked = checked.len(),
            sampled = self.shown.len(),
            elapsed_ms = job.started.elapsed().as_millis(),
            "backdrop probe finished"
        );
        if !changed {
            // Nothing was captured and no verdict flipped: the backdrops on screen are already
            // right, and re-uploading identical textures would only cost a frame.
            return;
        }
        if self.wallpaper_sig != job.shown_sig
            || self.wallpaper_cache.generation() != job.generation
            || job.snapshot.signature() != job.file_signature
        {
            self.wallpaper_sig = None;
            self.check_wallpaper("live wallpaper");
            return;
        }
        let liquid_glass = self.ctx.theme.borrow().liquid_glass;
        let set: Vec<MonitorBackdrop> = built
            .into_iter()
            .map(|(recipe, _, image)| recipe.finish(image, liquid_glass))
            .collect();
        let backdrops = Rc::new(BackdropSets {
            acrylic: Rc::new(set),
        });
        self.wallpaper_sig = Some(backdrop_signature(&job.snapshot, &self.live, &self.shown));
        *self.ctx.backdrops.borrow_mut() = backdrops.clone();
        for window in self.fences.values() {
            window.set_backdrops(backdrops.clone());
        }
    }
}

/// Whether any of `fences` stands on `monitor` (they share area).
fn covers_any(fences: &[RECT], monitor: RECT) -> bool {
    fences.iter().any(|f| {
        f.left < monitor.right
            && f.right > monitor.left
            && f.top < monitor.bottom
            && f.bottom > monitor.top
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, colour: [u8; 3]) -> Image {
        Image::solid(width, height, colour)
    }

    #[test]
    fn a_flat_capture_is_not_a_wallpaper() {
        // PrintWindow on a window whose content lives in a swapchain returns black; treating
        // that as a wallpaper would leave the fence black instead of showing the real desktop.
        assert!(!draws_a_picture(&image(64, 64, [0, 0, 0])));
        assert!(!draws_a_picture(&image(64, 64, [18, 18, 18])));
        assert!(!draws_a_picture(&image(0, 0, [0, 0, 0])));
    }

    #[test]
    fn a_picture_with_any_variation_is_accepted() {
        let mut drawn = image(64, 64, [40, 60, 90]);
        // A brighter band: a real picture is never one flat colour.
        for x in 0..64u32 {
            let i = ((10 * 64 + x) * 4) as usize;
            drawn.bgra[i + 2] = 200;
        }
        assert!(draws_a_picture(&drawn));
    }

    /// A monitor 1920 x 1080 as `shown_state` sees one: a sample `SCREEN_DOWNSCALE` smaller.
    fn monitor() -> RECT {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        }
    }

    fn sample_image(colour: [u8; 3]) -> Image {
        Image::solid(1920 / SCREEN_DOWNSCALE, 1080 / SCREEN_DOWNSCALE, colour)
    }

    /// The reported picture's cells, in the 0..=255 units `masked_cells` averages to.
    fn cells(colour: [f32; 3]) -> Vec<Option<[f32; 3]>> {
        vec![Some(colour); (CELLS_X * CELLS_Y) as usize]
    }

    #[test]
    fn a_screen_that_shows_the_reported_picture_matches_it() {
        let (difference, comparable) = compare(
            &cells([51.0, 102.0, 153.0]),
            &sample_image([51, 102, 153]),
            monitor(),
            &[],
        )
        .expect("a full screen is comparable");
        assert_eq!(comparable, (CELLS_X * CELLS_Y) as usize);
        assert!(
            difference < SAME_WALLPAPER_MAX_DIFF,
            "difference was {difference}"
        );
    }

    #[test]
    fn a_screen_showing_another_wallpaper_does_not_match_it() {
        // The bug this detection exists for: Explorer still reports the picture the user
        // replaced, and the desktop shows something else entirely.
        let (difference, _) = compare(
            &cells([230.0, 230.0, 230.0]),
            &sample_image([10, 30, 90]),
            monitor(),
            &[],
        )
        .expect("a full screen is comparable");
        assert!(
            difference > SAME_WALLPAPER_MAX_DIFF,
            "difference was {difference}"
        );
    }

    #[test]
    fn a_covered_screen_cannot_be_judged() {
        // A window of another program covering the whole monitor: every cell is a hole, so
        // there is nothing to compare and the reported picture has to stay.
        let holes = [(0, 0, 1920, 1080)];
        assert!(
            compare(
                &cells([230.0, 230.0, 230.0]),
                &sample_image([0, 0, 0]),
                monitor(),
                &holes
            )
            .is_none()
        );
    }

    #[test]
    fn a_fence_off_the_monitor_does_not_count() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let left_monitor = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert!(!covers_any(&[left_monitor], monitor));
        assert!(covers_any(
            &[RECT {
                left: 100,
                top: 100,
                right: 200,
                bottom: 200
            }],
            monitor
        ));
    }
}
