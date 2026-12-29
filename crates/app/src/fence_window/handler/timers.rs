//! WM_TIMER arms (one per TIMER_* id) and the menu-loop bracket that gates the peek timers.

use super::*;

pub(super) fn on_timer_composition_finish(
    h: &HandlerCtx,
    hwnd: HWND,
    timer: usize,
    _lparam: isize,
) -> Option<isize> {
    let Ok(guard) = h.view.try_borrow() else {
        // An owned popup can re-enter us while the view is borrowed.
        window::set_timer(hwnd, timer, 16);
        return Some(0);
    };
    let Some(v) = guard.as_ref() else {
        return Some(0);
    };
    let (deadline, generation) = if timer == TIMER_VISIBILITY_FINISH {
        (v.vis_deadline, v.vis_gen)
    } else {
        (v.swap_deadline, v.swap_gen)
    };
    let Some(deadline) = deadline else {
        window::kill_timer(hwnd, timer);
        return Some(0);
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    if !remaining.is_zero() {
        // A timer message queued before a reversal must not finish the new transition.
        window::set_timer(hwnd, timer, remaining.as_millis() as u32 + 1);
        return Some(0);
    }
    drop(guard);
    if timer == TIMER_VISIBILITY_FINISH {
        super::misc::on_app_fade_done(h, hwnd, generation, 0)
    } else {
        super::misc::on_app_tab_swap_done(h, hwnd, generation, 0)
    }
}

pub(super) fn on_timer_rename(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, queue, .. } = h;
    window::kill_timer(hwnd, TIMER_RENAME);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
        && let Some(id) = v.pending_rename.take()
        && let Some(i) = v.items.iter().position(|it| it.id == id)
        && v.selected.len() == 1
        && v.selected.contains(&i)
        && !window::key_down(msg::VK_LBUTTON)
    {
        queue.push(Command::RenameItem {
            fence: v.active,
            item: id,
        });
    }
    Some(0)
}

pub(super) fn on_timer_tip(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    window::kill_timer(hwnd, TIMER_TIP);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
    {
        // Fired (or suppressed by a gesture): no longer armed either way.
        v.tip_armed = false;
        if v.tip_target.is_some()
            && v.drag.is_none()
            && v.marquee.is_none()
            && v.tab_drag.is_none()
            && v.scroll_drag.is_none()
            && !v.ole_drag
        {
            v.show_tip();
        }
    }
    Some(0)
}

pub(super) fn on_timer_tip_hide(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    window::kill_timer(hwnd, TIMER_TIP_HIDE);
    // try_borrow_mut: TTM_TRACKACTIVATE sends TTN_POP synchronously.
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
    {
        v.autopop_tip();
    }
    Some(0)
}

pub(super) fn on_timer_scroll_repeat(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    let Ok(mut guard) = view.try_borrow_mut() else {
        return Some(0);
    };
    let Some(v) = guard.as_mut() else {
        return Some(0);
    };
    let Some(side) = v.page_repeat else {
        window::kill_timer(hwnd, TIMER_SCROLL_REPEAT);
        return Some(0);
    };
    // Hit-test against the thumb at the glide's destination, so paging
    // pauses as soon as the thumb is going to sit under the pointer (Win32
    // pauses while the hit test differs, the pointer sliding off the bar
    // included, and resumes). An arrow keeps stepping one row while the
    // pointer stays on it. Repeat steps use the 83 ms cap so the offset
    // reaches each page / row before the next 50 ms tick (Win32 pages at
    // once); a 333 ms glide retargeted every tick would trail the thumb by
    // pages and keep moving after the button is released.
    let pt = window::screen_to_client(hwnd, window::cursor_pos());
    let target = v.scroll_target();
    let row_step = v.scroll_extent().0.row_step();
    match v.scrollbar_hit_for(pt.x, pt.y, target) {
        Some((hit, g)) if hit == side => {
            let step = scroll_step_for(hit, g.view_h, row_step);
            let at_end = (step < 0.0 && target <= 0.0) || (step > 0.0 && target >= g.max_scroll);
            if at_end {
                // Keep the repeat armed and drop this step: the content can still move (wheel,
                // a longer list), and the press must resume without releasing the button.
                window::set_timer(hwnd, TIMER_SCROLL_REPEAT, SCROLL_PAGE_REPEAT_MS);
            } else {
                v.scroll_to(target + step, motion::FASTER);
                if v.scroll_anim.is_none() {
                    let _ = v.redraw_content();
                }
                window::set_timer(hwnd, TIMER_SCROLL_REPEAT, SCROLL_PAGE_REPEAT_MS);
            }
        }
        // Another part or off the bar: paused, it resumes once the pointer is back on `side`
        // (the thumb that caught up with the pointer, or the pointer dragged further along).
        _ => window::set_timer(hwnd, TIMER_SCROLL_REPEAT, SCROLL_PAGE_REPEAT_MS),
    }
    Some(0)
}

pub(super) fn on_timer_scrollbar_expand(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    window::kill_timer(hwnd, TIMER_SCROLLBAR_EXPAND);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
        && v.scrollbar_hot
        && v.scrollbar_geometry().is_some()
    {
        v.scrollbar_width_to(ScrollbarDraw::EXPANDED_WIDTH);
    }
    Some(0)
}

pub(super) fn on_timer_scrollbar_contract(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    window::kill_timer(hwnd, TIMER_SCROLLBAR_CONTRACT);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
        && !v.scrollbar_hot
        && !v.scrollbar_pressed()
    {
        v.scrollbar_width_to(ScrollbarDraw::REST_WIDTH);
    }
    Some(0)
}

pub(super) fn on_timer_peek_open(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx {
        view,
        peek_armed,
        in_size_move,
        ..
    } = h;
    window::kill_timer(hwnd, TIMER_PEEK_OPEN);
    peek_armed.set(false);
    if in_size_move.get() || window::key_down(msg::VK_LBUTTON) {
        // Modal move/size loop (or a press about to start one) owns the
        // window rect: do not fight it with a peek animation.
        return Some(0);
    }
    let mut opened = false;
    {
        let mut guard = view.borrow_mut();
        if let Some(v) = guard.as_mut()
            && !v.retired
            && v.rolled_up
            && !v.peeking
            && v.roll_anim.is_none()
            && v.title_hover
        {
            v.peeking = true;
            if v.expanded_h_px <= v.title_h_px() {
                v.expanded_h_px = v.title_h_px() + (200.0 * v.scale()) as i32;
            }
            v.start_roll_anim(false);
            opened = true;
        }
    }
    if opened {
        // 展开动画进行中就开始看门狗：鼠标在 333ms 的展开动画中途离开时，收起请求会被
        // 动画挡住（以前直接丢弃 → 一直停在展开状态），而 WM_MOUSELEAVE 也不一定送到。
        window::set_timer(hwnd, TIMER_PEEK_CLOSE, PEEK_WATCH_MS);
    }
    Some(0)
}

// A drag rested on a rolled fence for the hover delay: unroll it (peek) so
// the drop can target its folders / insertion slots. No button / title
// hover guards here — OLE owns the pointer, which is exactly why
// TIMER_PEEK_OPEN cannot be reused.
pub(super) fn on_timer_drag_peek(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx {
        view, in_size_move, ..
    } = h;
    window::kill_timer(hwnd, TIMER_DRAG_PEEK);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
    {
        v.drag_peek_armed = false;
        if !v.retired
            && v.rolled_up
            && !v.peeking
            && v.roll_anim.is_none()
            && (v.drop_hover || v.drop_tab.is_some())
            && !in_size_move.get()
        {
            v.peeking = true;
            if v.expanded_h_px <= v.title_h_px() {
                v.expanded_h_px = v.title_h_px() + (200.0 * v.scale()) as i32;
            }
            v.start_roll_anim(false);
        }
    }
    Some(0)
}

/// The pointer rested on another tab for the hover delay: switch to it the way a wheel notch
/// does, unless it moved off, a press or drag began, or the setting went off meanwhile.
pub(super) fn on_timer_tab_hover(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx {
        view,
        fence_id,
        queue,
        behavior,
        in_size_move,
        ..
    } = h;
    window::kill_timer(hwnd, TIMER_TAB_HOVER);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
        && let Some(i) = v.tab_hover_switch.take()
    {
        let target = hover_switch_target(
            v.tab_hover.filter(|&i| v.tab_fully_shown(i)),
            v.active_index(),
            v.tabs.len(),
            behavior.switch_tab_on_hover.get(),
            v.title_renaming,
        );
        if !v.retired
            && target == Some(i)
            && v.pressed.is_none()
            && v.tab_drag.is_none()
            && v.roll_anim.is_none()
            && !in_size_move.get()
            && !window::key_down(msg::VK_LBUTTON)
        {
            queue.push(Command::SwitchTab {
                host: *fence_id,
                tab: v.tabs[i].id,
            });
        }
    }
    Some(0)
}

pub(super) fn on_timer_scrollbar(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    window::kill_timer(hwnd, TIMER_SCROLLBAR);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
    {
        // Linger over: fade the indicator out (83 ms) unless something
        // still wants it shown.
        v.sync_scrollbar_alpha();
    }
    Some(0)
}

pub(super) fn on_timer_shadow(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    window::kill_timer(hwnd, TIMER_SHADOW);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
    {
        v.update_shadow_now();
    }
    Some(0)
}

/// Lays the cell grid out for the size the resize throttle (`nc::on_size`) postponed: between
/// `WM_SIZE` messages the fence edge already followed the pointer, and this catches the content
/// up without ever blocking the system size loop.
pub(super) fn on_timer_resize_settle(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    window::kill_timer(hwnd, TIMER_RESIZE_SETTLE);
    if let Ok(mut guard) = view.try_borrow_mut()
        && let Some(v) = guard.as_mut()
        && let Some((nw, nh)) = v.resize_pending.take()
    {
        if let Err(error) = v.layout_panels(nw, nh).and_then(|_| v.redraw()) {
            tracing::warn!(%error, "resize settle layout failed");
        }
        v.resize_content_at = Some(Instant::now());
    }
    Some(0)
}

pub(super) fn on_entermenuloop(
    h: &HandlerCtx,
    _hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { menu_open, .. } = h;
    menu_open.set(true);
    None
}

pub(super) fn on_exitmenuloop(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx {
        view, menu_open, ..
    } = h;
    menu_open.set(false);
    // The popup was part of the peeked fence: its close countdown starts
    // now, not while the menu was up (WM_MOUSEMOVE inside still cancels).
    let peeking = view
        .try_borrow()
        .ok()
        .is_some_and(|g| g.as_ref().is_some_and(|v| v.peeking));
    if peeking {
        window::kill_timer(hwnd, TIMER_PEEK_CLOSE);
        window::set_timer(hwnd, TIMER_PEEK_CLOSE, PEEK_CLOSE_MS);
    }
    None
}

pub(super) fn on_timer_peek_close(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx {
        view,
        menu_open,
        in_size_move,
        ..
    } = h;
    window::kill_timer(hwnd, TIMER_PEEK_CLOSE);
    if in_size_move.get() || window::key_down(msg::VK_LBUTTON) {
        // Never roll up under the user's hands (resize/drag in progress).
        window::set_timer(hwnd, TIMER_PEEK_CLOSE, PEEK_CLOSE_MS);
        return Some(0);
    }
    // A spring-loaded container never closes under its own popup: the
    // context menu and the rename edit count as part of the fence
    // (WinUI keeps the expanded state while a flyout is open).
    let popup = menu_open.get()
        || view.try_borrow().ok().is_some_and(|g| {
            g.as_ref()
                .is_some_and(|v| v.renaming.is_some() || v.title_renaming)
        });
    // A Peek search holds it open; ending the search restarts this countdown.
    if view
        .try_borrow()
        .ok()
        .is_some_and(|g| g.as_ref().is_some_and(|v| v.search_expanded))
    {
        return Some(0);
    }
    let pt = window::cursor_pos();
    let r = window::window_rect(hwnd);
    // A fence this one pushed out of its way counts as inside: moving onto it must not make it
    // slide back from under the pointer.
    let inside = (pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom)
        || h.behavior.holds_open(hwnd, pt);
    let peeking = view
        .try_borrow()
        .ok()
        .is_some_and(|g| g.as_ref().is_some_and(|v| v.peeking));
    if inside || popup {
        // Keep one check running while the peek is up: WM_MOUSELEAVE is not always delivered
        // (SetCapture during a drag, a window resize in flight, the pointer handed to another
        // window), and without it the fence would stay expanded for good. A menu can stay open
        // for a long time, so it gets the relaxed pace; the plain hover case is re-checked
        // PEEK_WATCH_MS so a lost leave still rolls up at once.
        if peeking {
            let retry = if popup { PEEK_CLOSE_MS } else { PEEK_WATCH_MS };
            window::set_timer(hwnd, TIMER_PEEK_CLOSE, retry);
        }
        return Some(0);
    }
    // The pointer is gone: roll up now. A peek that is still opening is reversed mid-flight
    // (`start_roll_anim` retargets a running tween), so a fast pass never leaves the fence
    // expanded under a pointer that has already left.
    let mut held = false;
    {
        let mut guard = view.borrow_mut();
        if let Some(v) = guard.as_mut()
            && !v.retired
            && v.peeking
        {
            if v.drag.is_none() && !v.ole_drag && v.marquee.is_none() {
                v.peeking = false;
                v.start_roll_anim(true);
            } else {
                // A drag / marquee owns the pointer: keep checking while it lasts.
                held = true;
            }
        }
    }
    if held {
        window::set_timer(hwnd, TIMER_PEEK_CLOSE, PEEK_WATCH_MS);
    }
    Some(0)
}

/// TIMER_EDGE_HIDE_LINGER / TIMER_EDGE_HIDE_PROBE: 贴边隐藏两阶段定时器。
///   - LINGER (800ms): 鼠标离开栅栏后触发 → 启动 Hiding 缓动（帧驱动）。
///   - PROBE  (300ms): 鼠标在感应区停留够久 → 启动 Showing 缓动（帧驱动）。
///
/// 两个 timer 都只负责"切换状态 + 启缓动"，SetWindowPos 逐帧推进交给 FrameClock
/// （见 FenceViewState::tick → EdgeHideState::tick）。
///
/// TIMER_AMBIENT: one pacing interval has passed since the last ambient draw; ask the frame
/// clock for the next frame. The pump re-arms itself from `tick` while the theme animates and
/// the window is visible and expanded.
pub(super) fn on_timer_ambient(
    h: &HandlerCtx,
    hwnd: HWND,
    _wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    window::kill_timer(hwnd, TIMER_AMBIENT);
    let HandlerCtx { view, .. } = h;
    if let Ok(guard) = view.try_borrow()
        && let Some(v) = guard.as_ref()
        && v.theme.motion.animates()
        && v.motion.enabled()
        && !v.rolled_up
        && desktop::is_visible(hwnd)
    {
        v.frames.request();
    }
    Some(0)
}

pub(super) fn on_timer_edge_hide(
    h: &HandlerCtx,
    hwnd: HWND,
    wparam: usize,
    _lparam: isize,
) -> Option<isize> {
    let HandlerCtx { view, .. } = h;
    // timer 可能在 fence 正在被销毁或状态机已经转移时才到达 → kill 掉以防重入。
    if wparam == TIMER_EDGE_HIDE_LINGER {
        window::kill_timer(hwnd, TIMER_EDGE_HIDE_LINGER);
    } else if wparam == TIMER_EDGE_HIDE_PROBE {
        window::kill_timer(hwnd, TIMER_EDGE_HIDE_PROBE);
    }
    // 菜单打开期间（WM_ENTERMENULOOP..WM_EXITMENULOOP）绝不启动贴边隐藏：
    // TrackPopupMenuEx 是模态循环，菜单还开着时把栅栏拖出屏幕，会让 owner
    // 窗口被移走 → 点不到"重命名"、右键即卡死崩溃。这里直接吞掉该次触发。
    if h.menu_open.get() {
        return Some(0);
    }
    let Ok(mut guard) = view.try_borrow_mut() else {
        // 和 TIMER_RENAME 等一样：如果此时 WndProc 正在被我们自己持有，延迟重试。
        // POLL 是低频轮询，重试也必须保持它的节奏，不能变成 16ms 的空转。
        let retry = if wparam == TIMER_EDGE_HIDE_POLL {
            EDGE_HIDE_POLL_MS
        } else {
            16
        };
        window::set_timer(hwnd, wparam, retry);
        return Some(0);
    };
    let Some(v) = guard.as_mut() else {
        return Some(0);
    };
    let before = v.edge_hide.state;
    v.edge_hide.on_timer(hwnd, wparam);
    // 状态机进入缓动（Hiding / Showing）：帧时钟开始逐帧驱动 SetWindowPos。
    // Hidden / Probing 不走帧时钟（见 EdgeHideState::tick），由 TIMER_EDGE_HIDE_POLL 低频轮询。
    let after = v.edge_hide.state;
    if after != before && matches!(after, EdgeHide::Hiding | EdgeHide::Showing) {
        v.frames.request();
    }
    Some(0)
}
