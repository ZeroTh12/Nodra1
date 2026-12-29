//! Hover-name target / arming / show / hide (TME_HOVER + TTDT_RESHOW + auto-pop emulation).
//! The name is drawn by the fence itself (see `FenceChrome::draw_content`), not by a window.

use super::*;

/// Infotip delay: the full hover delay normally; the short comctl32 TTDT_RESHOW delay when a
/// tip was hidden less than one hover delay ago (sweeping across neighbouring items).
pub(super) fn tip_delay_ms(hover_ms: u32, reshow_ms: u32, hidden_ago: Option<Duration>) -> u32 {
    match hidden_ago {
        Some(ago) if ago < Duration::from_millis(hover_ms as u64) => reshow_ms,
        _ => hover_ms,
    }
}

/// What the infotip describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TipTarget {
    Item(usize),
    Tab(usize),
    Up,
}

/// TME_HOVER rectangle test: has the pointer left the `rect` (SPI_GETMOUSEHOVERWIDTH x
/// SPI_GETMOUSEHOVERHEIGHT, physical px) centred on where the infotip timer was armed? The delay
/// restarts when it has, so a tip appears only once the pointer rests.
pub(super) fn tip_hover_moved(anchor: (i32, i32), pt: (i32, i32), rect: (i32, i32)) -> bool {
    (pt.0 - anchor.0).abs() >= (rect.0 / 2).max(1) || (pt.1 - anchor.1).abs() >= (rect.1 / 2).max(1)
}

/// `SPI_GETMOUSEHOVERTIME`: how long Explorer waits before an infotip (default 400 ms).
pub(super) fn hover_delay_ms() -> u32 {
    pecofence_platform::sysparams::mouse_hover_time_ms()
}

/// comctl32 `TTDT_RESHOW` default: `GetDoubleClickTime() / 5` (100 ms) — the delay before a
/// tip re-shows when the pointer moves onto a neighbouring target while one was just up.
fn reshow_delay_ms() -> u32 {
    (pecofence_platform::sysparams::double_click_time_ms() / 5).clamp(50, 500)
}

impl FenceViewState {
    /// What an infotip at a client-pixel point would describe. `hit` is the hover-filtered
    /// item hit (None over the scrollbar hot zone / title controls), so the tip can never
    /// name an item the hover logic does not consider under the pointer.
    pub(super) fn tip_target_at(
        &self,
        x_px: i32,
        y_px: i32,
        hit: Option<usize>,
    ) -> Option<TipTarget> {
        if self.up_button_at(x_px, y_px) {
            return Some(TipTarget::Up);
        }
        if let Some(t) = self.tab_at(x_px, y_px) {
            return Some(TipTarget::Tab(t));
        }
        hit.map(TipTarget::Item)
    }

    /// NOTE: this runs inside the message handler with `view` borrowed, so it must only touch
    /// state and timers; the frame clock repaints the name on the next tick.
    pub(super) fn hide_tip(&mut self) {
        window::kill_timer(self.hwnd, TIMER_TIP);
        window::kill_timer(self.hwnd, TIMER_TIP_HIDE);
        if self.tip_shown {
            self.tip_shown = false;
            self.tip_hidden_at = Some(Instant::now());
            self.request_hover_name_redraw();
        }
        self.tip_target = None;
        self.tip_armed = false;
    }

    /// Auto-pop (TIMER_TIP_HIDE): the name goes away but the target stays, so it does not come
    /// back until the pointer moves onto something else (comctl32 after TTDT_AUTOPOP).
    pub(super) fn autopop_tip(&mut self) {
        if self.tip_shown {
            self.tip_shown = false;
            self.tip_hidden_at = Some(Instant::now());
            self.request_hover_name_redraw();
        }
    }

    /// One content frame: the name is painted on the content surface, so a repaint is needed
    /// whenever it appears, changes or goes away.
    fn request_hover_name_redraw(&mut self) {
        self.content_busy = true;
        self.frames.request();
    }

    /// Pointer moved to client px (`x`, `y`): re-arm the infotip when it settles on something
    /// else, and restart the delay while it keeps moving over the same thing (TME_HOVER: the
    /// tip appears only after the pointer has rested inside the SM_C[XY]MOUSEHOVER box for
    /// SPI_GETMOUSEHOVERTIME). Moving straight from one tipped thing to the next re-shows
    /// after the short TTDT_RESHOW delay. A tip already shown / auto-popped never re-arms.
    pub(super) fn update_tip_target(&mut self, target: Option<TipTarget>, x: i32, y: i32) {
        if !self.behavior.hover_name.get() {
            if self.tip_target.is_some() || self.tip_armed || self.tip_shown {
                self.hide_tip();
            }
            return;
        }
        if target == self.tip_target {
            if self.tip_armed
                && tip_hover_moved(
                    self.tip_anchor,
                    (x, y),
                    pecofence_platform::sysparams::mouse_hover_rect(),
                )
            {
                window::kill_timer(self.hwnd, TIMER_TIP);
                self.arm_tip_timer(x, y);
            }
            return;
        }
        self.hide_tip();
        self.tip_target = target;
        if target.is_some() {
            self.arm_tip_timer(x, y);
        }
    }

    pub(super) fn arm_tip_timer(&mut self, x: i32, y: i32) {
        let delay = tip_delay_ms(
            hover_delay_ms(),
            reshow_delay_ms(),
            self.tip_hidden_at.map(|t| t.elapsed()),
        );
        window::set_timer(self.hwnd, TIMER_TIP, delay);
        self.tip_anchor = (x, y);
        self.tip_armed = true;
    }

    /// Hover text: items get their name only; a shrunken tab pill its full caption; the portal
    /// up button "向上".
    pub(super) fn tip_text(&self) -> Option<String> {
        match self.tip_target? {
            TipTarget::Up => Some(pecofence_core::i18n::text("向上").to_string()),
            TipTarget::Tab(i) => {
                let t = self.tabs.get(i)?;
                let fits = if self.tabs_on_rail() {
                    // A row of the left column is as wide as the column, whatever its height.
                    let active = t.id == self.active;
                    let colored = self.tabs.iter().any(|t| t.color.is_some());
                    let folders = self.tabs.iter().any(|t| t.folder_icon);
                    let badge = self.tab_badge(t.id);
                    let up = active && self.deco.up_button;
                    let room = self.chrome.rail_title_room(
                        self.rail_w(),
                        colored,
                        folders,
                        badge.as_deref(),
                        up,
                    );
                    self.chrome
                        // Collapsed to the column, the shown tab is drawn like the others.
                        .rail_title_fits(
                            &t.title,
                            room,
                            t.title_size,
                            active && !self.column_collapsed,
                        )
                } else {
                    let (_, w) = *self.tab_rects().get(i)?;
                    self.chrome.tab_title_fits(
                        &t.title,
                        w,
                        t.title_size,
                        t.folder_icon,
                        &self.theme,
                    )
                };
                (!fits).then(|| t.title.clone())
            }
            TipTarget::Item(i) => self.items.get(i).map(|it| it.name.clone()),
        }
    }

    /// The name to paint at the bottom of the content area, when a hover name is showing and
    /// the setting is on. Rolled-up fences have no content area, so nothing is drawn there.
    pub(super) fn hover_name_text(&self) -> Option<String> {
        if !self.behavior.hover_name.get() || !self.tip_shown || self.rolled_up {
            return None;
        }
        self.tip_text()
    }

    /// Height (DIPs) of the dedicated hover-name bar reserved at the bottom of the content
    /// area while 「悬停显示名称」 is on: the label line plus padding. The items, scrolling and
    /// scrollbar are laid out above this band, so a name can never be covered by an icon or by
    /// the fence's bottom edge.
    pub(super) fn hover_name_bar_dip(&self) -> f32 {
        if self.behavior.hover_name.get() {
            hover_name_bar_h(self.chrome.label_line_h())
        } else {
            0.0
        }
    }

    pub(super) fn show_tip(&mut self) {
        if !self.behavior.hover_name.get() || self.tip_shown || self.tip_text().is_none() {
            return;
        }
        self.tip_shown = true;
        self.tip_armed = false;
        self.request_hover_name_redraw();
        window::set_timer(
            self.hwnd,
            TIMER_TIP_HIDE,
            pecofence_platform::sysparams::message_duration_secs() * 1000,
        );
    }
}
