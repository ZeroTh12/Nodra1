//! Per-frame plumbing: the client-tween tick and the window-height animation phases.

use super::*;

impl FenceViewState {
    /// Advances client-side tweens and per-frame auto-scroll for one frame: the scroll glide,
    /// marquee / drag edge auto-scroll, the scrollbar's width and alpha, and the state fades.
    /// Each surface is redrawn at most once, only when something on it moved. Returns true
    /// while anything still moves (the caller then requests another frame). Must not change
    /// window geometry or send messages synchronously (posting is fine) — the caller does
    /// that with no borrow held.
    pub(super) fn tick(&mut self, now: Instant, draw_chrome: bool) -> bool {
        let mut more = self.tick_shadow_alpha(now);
        let mut content = false;
        let mut glide_done = false;
        if let Some(t) = self.scroll_anim {
            self.scroll_y = t.value_at(now);
            let done = t.is_done(now);
            if done {
                // Exactly the (pixel-snapped) destination, whatever the eased sample was.
                self.scroll_y = t.target();
                self.scroll_anim = None;
                glide_done = true;
            }
            content = true;
            more |= !done;
        }
        if self.marquee_autoscroll(now) {
            content = true;
            more = true;
        }
        if self.drag_autoscroll(now) {
            content = true;
            more = true;
        }
        if self.tab_strip_autoscroll(now) {
            more = true;
        }
        if self.sb_busy {
            content = true;
            self.sb_arrow_fades.prune(now, |_| true);
            self.sb_busy = !self.sb_width.is_done(now)
                || !self.sb_alpha.is_done(now)
                || !self.sb_parts.is_done(now)
                || self.sb_arrow_fades.busy(now);
            more |= self.sb_busy;
        }
        if self.content_busy {
            content = true;
        }
        if self.rolled_up && self.roll_anim.is_none() {
            // Rolled: nothing is visible, and a glide must not keep moving the hidden offset.
            self.content_busy = false;
            self.scroll_anim = None;
            content = false;
        }
        if content {
            if glide_done {
                self.note_scroll_activity();
                self.request_hover_refresh();
            }
            if self.marquee.is_some() {
                self.update_marquee_selection();
            }
            let before = self.scroll_y;
            let _ = self.redraw_content();
            if self.scroll_y != before {
                // The draw clamped the offset (content shrank mid-glide): drop the glide.
                self.scroll_anim = None;
            }
            more |= self.content_busy;
        }
        let mut drew_chrome = false;
        if self.chrome_busy && draw_chrome {
            let _ = self.draw_chrome_panel();
            drew_chrome = true;
            more |= self.chrome_busy;
        }
        // The ambient animation is the only frame this app draws with the pointer still. It
        // used to be requested at the end of `draw_chrome_panel`, which only ran when something
        // else had already asked for a frame — so a custom theme's breath and drift drew one
        // frame and then stopped. The frame tick now drives it: while the theme animates and the
        // fence is visible and expanded, one pacing interval after each ambient draw a one-shot
        // timer asks for the next frame (12 Hz, or 6 Hz on a low-end machine), so the frame clock
        // stays disarmed in between and the loop runs until the fence hides or rolls up.
        if draw_chrome && !self.chrome_busy && !drew_chrome {
            let ambient_ok = !self.rolled_up
                && self.theme.motion.animates()
                && self.motion.enabled()
                && desktop::is_visible(self.hwnd);
            if ambient_ok {
                if self.ambient.wants_frame(now) {
                    let _ = self.draw_chrome_panel();
                }
                let interval = self.ambient.frame_interval().as_millis().max(1) as u32;
                window::set_timer(self.hwnd, TIMER_AMBIENT, interval);
            } else {
                window::kill_timer(self.hwnd, TIMER_AMBIENT);
            }
        }
        // 贴边隐藏逐帧推进：Hidden（60Hz 轮询感应区）、Hiding / Showing（SetWindowPos 缓动）。
        more |= self.edge_hide.tick(self.hwnd, now);
        more
    }
}

impl FenceWindow {
    /// One compositor frame: advances the roll / auto-height animation and every other client
    /// tween. Returns true while something still moves (the app then asks the frame clock for
    /// the next frame). Re-entrancy: the window is resized with no borrow held.
    pub fn on_frame(&self, now: Instant) -> bool {
        let hwnd = self.hwnd();
        let moved = flush_window_drag(&self.view, hwnd, now, None);
        // Phase 1: compute under a short borrow.
        let (height, more) = {
            let mut guard = self.view.borrow_mut();
            let Some(v) = guard.as_mut() else {
                return false;
            };
            // A collapse to a left tab column (or an expand from it) also moves the width.
            let width = v
                .roll_anim
                .as_ref()
                .and_then(|a| a.width)
                .map(|t| t.value_at(now).round() as i32);
            let height = v
                .roll_anim
                .as_ref()
                .map(|a| (a.height, Some(a.rolled_at_end)))
                .or_else(|| v.height_anim.map(|t| (t, None)))
                .map(|(t, rolled)| (t.value_at(now).round() as i32, t.is_done(now), rolled));
            // If the size changes, WM_SIZE will render the new chrome. Drawing hover
            // feedback here would first publish the same frame at the previous size.
            let draw_chrome = !moved
                && height.is_none_or(|(h, _, _)| {
                    let (cur_w, cur_h) = window::window_rect_size(hwnd);
                    h == cur_h && width.is_none_or(|w| w == cur_w)
                });
            let more = v.tick(now, draw_chrome);
            (
                height.map(|(h, done, rolled)| (width, h, done, rolled)),
                more,
            )
        };
        // Phase 2: window geometry with no borrow held (WM_SIZE re-enters the handler; while
        // an animation runs it only redraws the chrome and moves the shadow).
        let Some((w, h, done, rolled_at_end)) = height else {
            return more;
        };
        let r = window::window_rect(hwnd);
        let w = w.unwrap_or(r.right - r.left);
        let _ = window::set_window_bounds(hwnd, r.left, r.top, w, h);
        if !done {
            return true;
        }
        // Phase 3: final geometry — lay the frozen content out once and rasterise everything.
        let (queue, behavior) = {
            let mut guard = self.view.borrow_mut();
            let Some(v) = guard.as_mut() else {
                return more;
            };
            v.roll_anim = None;
            v.height_anim = None;
            if let Some(rolled) = rolled_at_end {
                v.rolled_up = rolled;
                v.content_panel.visual.set_opacity(1.0);
                v.content_panel.visual.set_visible(!rolled);
            }
            // The resting window gets a crop cut for its final rect (one crop + upload per
            // animation, in the pass that redraws everything anyway).
            v.update_backdrop();
            let (w, h) = window::window_rect_size(hwnd);
            if let Err(e) = v.layout_panels(w, h).and_then(|_| v.redraw()) {
                tracing::error!(error = %e, "redraw after height animation failed");
            }
            v.update_shadow_now();
            (v.queue.clone(), v.behavior.clone())
        };
        queue_bounds_changed(&queue, &behavior, self.id, hwnd);
        more
    }
}
