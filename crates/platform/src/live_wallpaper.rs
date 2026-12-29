//! Live wallpapers (Wallpaper Engine, Lively, ...): another program's player window inside the
//! desktop's wallpaper layer, which hides the Windows wallpaper, and that window's pixels.

use crate::bindings::*;
use crate::desktop::{class_name, is_cloaked, is_visible, shell_window, window_pid};
use crate::window::window_rect;
use windows_core::PCWSTR;

/// The child of `parent` after `after` (the first one for `None`), of `class` if given; a null
/// handle when there is none. A `None` parent walks the top-level windows.
fn next_child(parent: Option<HWND>, after: Option<HWND>, class: Option<&str>) -> HWND {
    let wide = class.map(crate::wide::to_wide);
    let class = wide.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
    // SAFETY: the class string outlives the call.
    unsafe { FindWindowExW(parent, after, class, PCWSTR::null()) }
}

/// How deep [`windows`] looks inside the wallpaper layer. A player sits directly in Progman or
/// a WorkerW on some builds and a couple of windows deeper on others; three levels find it
/// without walking Explorer's whole window tree.
const MAX_WALK_DEPTH: u32 = 3;
/// Windows [`windows`] visits before it gives up, so a pathological tree cannot stall the poll.
const MAX_WALKED: usize = 96;

/// Visible windows of programs other than Explorer that live in the desktop's wallpaper layer,
/// with their screen rectangles: direct or nested children of Progman, of a WorkerW under
/// Progman, or of one of Explorer's top-level WorkerW windows. Windows 10 puts Lively's player
/// into the top-level WorkerW behind the icons; Windows 11 24H2+ into Progman, between the
/// icons and Explorer's own wallpaper WorkerW. Wallpaper Engine wraps its render surface in
/// further child windows, so the search descends instead of only looking at one level.
/// About 40 to 90 us.
pub fn windows() -> Vec<(HWND, RECT)> {
    let progman = shell_window();
    if progman.0.is_null() || class_name(progman) != "Progman" {
        return Vec::new();
    }
    let explorer = window_pid(progman);
    let mut out = Vec::new();
    let mut walked = 0usize;
    walk(progman, 0, explorer, &mut out, &mut walked);
    // Explorer's top-level WorkerW hosts (Windows 10 keeps the wallpaper there).
    let mut worker = next_child(None, None, Some("WorkerW"));
    while !worker.0.is_null() && walked < MAX_WALKED {
        if window_pid(worker) == explorer {
            walk(worker, 0, explorer, &mut out, &mut walked);
        }
        worker = next_child(None, Some(worker), Some("WorkerW"));
    }
    out
}

/// Collects the non-Explorer windows inside `parent`, descending into Explorer's own hosts
/// (a `WorkerW` chain) where a player may be nested.
fn walk(parent: HWND, depth: u32, explorer: u32, out: &mut Vec<(HWND, RECT)>, walked: &mut usize) {
    if depth > MAX_WALK_DEPTH {
        return;
    }
    let mut child = next_child(Some(parent), None, None);
    while !child.0.is_null() {
        *walked += 1;
        if *walked > MAX_WALKED {
            return;
        }
        if window_pid(child) == explorer {
            // Explorer's own wallpaper / icon host: never a live wallpaper, but whatever it
            // hosts may be one.
            walk(child, depth + 1, explorer, out, walked);
        } else if is_visible(child) && !is_cloaked(child) {
            out.push((child, window_rect(child)));
        }
        child = next_child(Some(parent), Some(child), None);
    }
}

/// The window of `live` covering at least 90 % of `monitor`.
pub fn covering(live: &[(HWND, RECT)], monitor: RECT) -> Option<(HWND, RECT)> {
    let area = (monitor.right - monitor.left) as i64 * (monitor.bottom - monitor.top) as i64;
    live.iter().copied().find(|(_, r)| {
        let w = (r.right.min(monitor.right) - r.left.max(monitor.left)).max(0) as i64;
        let h = (r.bottom.min(monitor.bottom) - r.top.max(monitor.top)).max(0) as i64;
        area > 0 && w * h * 10 >= area * 9
    })
}

/// The window's rectangle and what `read` makes of its current pixels (`width` x `height`
/// BGRA rows, alpha undefined), read where PrintWindow drew them: a copy of a 4K window would
/// be 33 MB. PrintWindow with PW_RENDERFULLCONTENT is the one way that gets video and web
/// players on Windows 10 and 11 without side effects; it blocks while DWM draws the window
/// (50 to 130 ms for a 4K window), so call it off the UI thread. All black when the window
/// drew nothing. `None` when the window's thread does not answer within 3 s (a player that
/// hangs, or one suspended while it pauses): PrintWindow waits for that thread, without limit.
pub fn capture<T>(hwnd: HWND, read: impl FnOnce(&[u8], u32, u32) -> T) -> Option<(RECT, T)> {
    windows_core::link!("user32.dll" "system" fn PrintWindow(hwnd: HWND, hdc: HDC, flags: u32) -> windows_core::BOOL);
    const PW_RENDERFULLCONTENT: u32 = 2;
    let rect = window_rect(hwnd);
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    // SAFETY: a message with a timeout; WM_NULL does nothing.
    let answered = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_NULL as u32,
            WPARAM(0),
            LPARAM(0),
            SMTO_BLOCK as u32,
            3000,
            None,
        )
    };
    if answered.0 == 0 {
        return None;
    }
    // SAFETY: GDI objects created and released here; the DIB's bits are read while selected.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
        let dib = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS as u32, &mut bits, None, 0);
        if dib.0.is_null() || bits.is_null() {
            let _ = DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, HGDIOBJ(dib.0));
        let drawn = PrintWindow(hwnd, dc, PW_RENDERFULLCONTENT).as_bool();
        let pixels = drawn.then(|| {
            let len = w as usize * h as usize * 4;
            read(
                std::slice::from_raw_parts(bits.cast::<u8>(), len),
                w as u32,
                h as u32,
            )
        });
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(dc);
        Some((rect, pixels?))
    }
}

/// Captures tried per monitor: the cover window and at most two of its children. Every attempt
/// costs a `PrintWindow` (50 to 130 ms for a 4K surface), and this runs on a worker.
const MAX_CAPTURE_CANDIDATES: usize = 3;
/// How deep [`capture_best`] looks for the window that actually draws.
const MAX_CAPTURE_DEPTH: u32 = 3;
/// A child this much smaller than the cover window is a widget (a control bar), not the render
/// surface, and is skipped: printing it would cost a full-size bitmap for a few pixels.
const CAPTURE_MIN_COVERAGE: i64 = 6; // six tenths

/// The window's pixels, or those of the nearest descendant that draws something usable.
///
/// A player may keep its swapchain in a child window and leave the window that sits in the
/// wallpaper layer flat (Wallpaper Engine does): printing the outer window then returns black
/// even though the monitor is covered, and the caller — which treats an empty capture as "no
/// live wallpaper" — falls back to the static picture. That fallback is what put a stale photo
/// behind a fence over a moving desktop. Trying the children of the cover window finds the
/// surface that draws. `read` returns `None` for a capture it cannot use (flat, all black), and
/// the next candidate is tried.
pub fn capture_best<T>(
    hwnd: HWND,
    read: impl Fn(&[u8], u32, u32) -> Option<T>,
) -> Option<(RECT, T)> {
    let candidates = std::iter::once(hwnd).chain(drawing_children(hwnd, MAX_CAPTURE_DEPTH));
    for candidate in candidates.take(MAX_CAPTURE_CANDIDATES) {
        if let Some((rect, Some(value))) = capture(candidate, |bgra, w, h| read(bgra, w, h)) {
            return Some((rect, value));
        }
    }
    None
}

/// Visible children of `hwnd` that cover most of it, nearest first (breadth-first, so the
/// cheapest match wins).
fn drawing_children(hwnd: HWND, depth: u32) -> Vec<HWND> {
    let mut out = Vec::new();
    let mut level = vec![hwnd];
    for _ in 0..depth {
        let mut next = Vec::new();
        for parent in level {
            let parent_rect = window_rect(parent);
            let parent_area = (parent_rect.right - parent_rect.left) as i64
                * (parent_rect.bottom - parent_rect.top) as i64;
            if parent_area <= 0 {
                continue;
            }
            let mut child = next_child(Some(parent), None, None);
            while !child.0.is_null() {
                if is_visible(child) && !is_cloaked(child) {
                    let r = window_rect(child);
                    let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
                    if area * 10 >= parent_area * CAPTURE_MIN_COVERAGE {
                        out.push(child);
                        next.push(child);
                    }
                }
                child = next_child(Some(parent), Some(child), None);
            }
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    out
}
