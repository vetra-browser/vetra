use gpui::{
    App, Bounds, Pixels, SharedString, TitlebarOptions, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowKind, WindowOptions, bounds, point, px, size,
};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use vetra_core::{SavedWindowPlacement, TabId};
use vetra_engine::{PumpWakeSignal, ViewportRect};

use crate::fullscreen_anim::PhysicalRect;
use crate::platform::{query_hwnd_minimized_state, raw_window_hwnd_usize};

pub(crate) const CONTENT_FULLSCREEN_EXIT_TIMEOUT: Duration = Duration::from_millis(180);
const WINDOW_VIEWPORT_TRANSITION_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct FullscreenState {
    pub(crate) browser_fullscreen: bool,
    pub(crate) content_tabs: HashSet<TabId>,
    pub(crate) pending_content_exits: HashMap<TabId, Instant>,
}

impl FullscreenState {
    pub(crate) fn is_tab_content_fullscreen(&self, tab_id: Option<TabId>) -> bool {
        tab_id.is_some_and(|id| self.content_tabs.contains(&id))
    }

    pub(crate) fn is_active(&self, active_web_tab: Option<TabId>) -> bool {
        self.browser_fullscreen || self.is_tab_content_fullscreen(active_web_tab)
    }

    pub(crate) fn on_content_fullscreen_changed(
        &mut self,
        tab_id: TabId,
        fullscreen: bool,
        active_web_tab: Option<TabId>,
    ) -> Option<(TabId, bool)> {
        if !fullscreen {
            self.content_tabs.remove(&tab_id);
            self.pending_content_exits.remove(&tab_id);
            return None;
        }
        if active_web_tab != Some(tab_id) {
            self.content_tabs.remove(&tab_id);
            self.pending_content_exits.remove(&tab_id);
            return Some((tab_id, false));
        }
        self.pending_content_exits.remove(&tab_id);
        self.content_tabs.insert(tab_id);
        None
    }

    pub(crate) fn request_exit_content_fullscreen(
        &mut self,
        tab_id: TabId,
        active_web_tab: Option<TabId>,
        now: Instant,
    ) -> (TabId, bool) {
        let is_active_tab = active_web_tab == Some(tab_id);
        let will_cause_resize = !self.browser_fullscreen && is_active_tab;
        if is_active_tab && self.content_tabs.contains(&tab_id) {
            self.pending_content_exits
                .entry(tab_id)
                .or_insert(now + CONTENT_FULLSCREEN_EXIT_TIMEOUT);
        } else {
            self.content_tabs.remove(&tab_id);
            self.pending_content_exits.remove(&tab_id);
        }
        (tab_id, will_cause_resize)
    }

    pub(crate) fn toggle_f11(
        &mut self,
        active_web_tab: Option<TabId>,
        now: Instant,
    ) -> Vec<(TabId, bool)> {
        if self.is_tab_content_fullscreen(active_web_tab) {
            let was_browser_fs = self.browser_fullscreen;
            self.browser_fullscreen = false;
            let already_pending =
                active_web_tab.is_some_and(|id| self.pending_content_exits.contains_key(&id));
            if already_pending && !was_browser_fs {
                self.pending_content_exits.clear();
                let mut exits: Vec<(TabId, bool)> =
                    self.content_tabs.drain().map(|id| (id, true)).collect();
                exits.sort_by_key(|(id, _)| id.0);
                return exits;
            }
            let mut exits: Vec<(TabId, bool)> = self
                .content_tabs
                .iter()
                .copied()
                .map(|id| (id, true))
                .collect();
            for &(id, _) in &exits {
                if Some(id) == active_web_tab {
                    self.pending_content_exits
                        .insert(id, now + CONTENT_FULLSCREEN_EXIT_TIMEOUT);
                } else {
                    self.content_tabs.remove(&id);
                    self.pending_content_exits.remove(&id);
                }
            }
            exits.sort_by_key(|(id, _)| id.0);
            return exits;
        }
        self.browser_fullscreen = !self.browser_fullscreen;
        Vec::new()
    }

    pub(crate) fn expire_pending_exits(&mut self, now: Instant) -> bool {
        if self.pending_content_exits.is_empty() {
            return false;
        }
        let expired: Vec<TabId> = self
            .pending_content_exits
            .iter()
            .filter_map(|(&id, &deadline)| (now >= deadline).then_some(id))
            .collect();
        if expired.is_empty() {
            return false;
        }
        for id in expired {
            self.pending_content_exits.remove(&id);
            self.content_tabs.remove(&id);
        }
        true
    }

    pub(crate) fn forget_tab(&mut self, tab_id: TabId) {
        self.content_tabs.remove(&tab_id);
        self.pending_content_exits.remove(&tab_id);
    }

    pub(crate) fn exit_all_for_ui_reveal(&mut self) -> Vec<(TabId, bool)> {
        self.browser_fullscreen = false;
        self.pending_content_exits.clear();
        let mut exits: Vec<(TabId, bool)> =
            self.content_tabs.drain().map(|id| (id, true)).collect();
        exits.sort_by_key(|(id, _)| id.0);
        exits
    }

    pub(crate) fn reconcile_active_web_tab(
        &mut self,
        active_web_tab: Option<TabId>,
    ) -> Vec<(TabId, bool)> {
        let stale: Vec<TabId> = self
            .content_tabs
            .iter()
            .copied()
            .filter(|&id| Some(id) != active_web_tab)
            .collect();
        if stale.is_empty() {
            return Vec::new();
        }
        let will_cause_resize = !self.browser_fullscreen;
        let mut exits = Vec::with_capacity(stale.len());
        for id in stale {
            self.content_tabs.remove(&id);
            self.pending_content_exits.remove(&id);
            exits.push((id, will_cause_resize));
        }
        exits.sort_by_key(|(id, _)| id.0);
        exits
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ViewportTransitionGuard {
    pub(crate) saved_window_size: Option<(u32, u32)>,
    pub(crate) saved_windowed_viewport: Option<ViewportRect>,
    pub(crate) awaiting_window_size: Option<((u32, u32), Instant)>,
}

impl ViewportTransitionGuard {
    pub(crate) fn begin_enter_fullscreen(
        &mut self,
        current_window_size: (u32, u32),
        current_viewport: ViewportRect,
        monitor_size: (u32, u32),
        now: Instant,
    ) -> Option<ViewportRect> {
        if current_window_size.0 > 0 && current_window_size.1 > 0 {
            self.saved_window_size = Some(current_window_size);
        }
        if current_viewport.width > 0 && current_viewport.height > 0 {
            self.saved_windowed_viewport = Some(current_viewport);
        }
        if monitor_size.0 == 0 || monitor_size.1 == 0 {
            self.awaiting_window_size = None;
            return None;
        }
        if current_window_size == monitor_size {
            self.awaiting_window_size = None;
        } else {
            self.awaiting_window_size =
                Some((monitor_size, now + WINDOW_VIEWPORT_TRANSITION_TIMEOUT));
        }
        Some(ViewportRect {
            x: 0,
            y: 0,
            width: monitor_size.0,
            height: monitor_size.1,
        })
    }

    pub(crate) fn begin_exit_fullscreen(
        &mut self,
        current_window_size: (u32, u32),
        now: Instant,
    ) -> Option<ViewportRect> {
        let restored_vp = self.saved_windowed_viewport.take();
        if let Some(target_win) = self.saved_window_size.take()
            && target_win != current_window_size
        {
            self.awaiting_window_size =
                Some((target_win, now + WINDOW_VIEWPORT_TRANSITION_TIMEOUT));
        } else {
            self.awaiting_window_size = None;
        }
        restored_vp
    }

    pub(crate) fn filter_canvas_viewport(
        &mut self,
        window_size: (u32, u32),
        candidate: ViewportRect,
        now: Instant,
    ) -> Option<ViewportRect> {
        if let Some((expected_win, deadline)) = self.awaiting_window_size {
            if window_size == expected_win || now >= deadline {
                self.awaiting_window_size = None;
            } else {
                return None;
            }
        }
        Some(candidate)
    }
}

pub(crate) fn window_physical_size(window: &Window) -> (u32, u32) {
    let scale = window.scale_factor();
    let vp = window.viewport_size();
    (
        vetra_core::num::f32_to_u32((f32::from(vp.width) * scale).max(1.0).round()),
        vetra_core::num::f32_to_u32((f32::from(vp.height) * scale).max(1.0).round()),
    )
}

pub(crate) fn window_monitor_physical_size(window: &Window, cx: &App) -> Option<(u32, u32)> {
    let display = window.display(cx)?;
    let scale = window.scale_factor();
    let bounds = display.bounds();
    let w = vetra_core::num::f32_to_u32((f32::from(bounds.size.width) * scale).round());
    let h = vetra_core::num::f32_to_u32((f32::from(bounds.size.height) * scale).round());
    (w > 0 && h > 0).then_some((w, h))
}

pub(crate) async fn wait_for_next_pump_turn(
    signal: &PumpWakeSignal,
    executor: &gpui::BackgroundExecutor,
    max_interval: Duration,
) {
    let mut parked_once = false;
    let mut active_timer: Option<(Instant, gpui::Task<()>)> = None;
    std::future::poll_fn(|task_cx| {
        let now = Instant::now();
        if !parked_once && signal.has_immediate_work(now) {
            // Yield once behind any foreground tasks queued during `on_tick` (such as
            // `window.toggle_fullscreen()`), so parent `SetWindowPos` runs right before
            // `engine.tick()` resizes the child CEF HWND in the very same frame batch.
            parked_once = true;
            task_cx.waker().wake_by_ref();
            return std::task::Poll::Pending;
        }
        parked_once = true;
        let Some(wait) = signal.poll_next_turn(now, max_interval, Some(task_cx.waker())) else {
            return std::task::Poll::Ready(());
        };
        let desired_deadline = now + wait;
        let needs_new_timer = match &active_timer {
            None => true,
            Some((timer_deadline, _)) => {
                timer_deadline.saturating_duration_since(desired_deadline)
                    > Duration::from_micros(250)
            }
        };
        if needs_new_timer {
            active_timer = Some((desired_deadline, executor.timer(wait)));
        }
        if let Some((_, ref mut timer_task)) = active_timer
            && std::pin::Pin::new(timer_task).poll(task_cx).is_ready()
        {
            return std::task::Poll::Ready(());
        }
        std::task::Poll::Pending
    })
    .await;
}

const DEFAULT_WINDOW_X: f32 = 120.0;
const DEFAULT_WINDOW_Y: f32 = 80.0;
pub(crate) const DEFAULT_WINDOW_WIDTH: f32 = 1280.0;
pub(crate) const DEFAULT_WINDOW_HEIGHT: f32 = 820.0;
const MIN_SAVED_WINDOW_WIDTH: f32 = 320.0;
const MIN_SAVED_WINDOW_HEIGHT: f32 = 240.0;
const TITLEBAR_VISIBLE_FLOOR_PX: f32 = 48.0;
const DISPLAY_CENTER_MARGIN_PX: f32 = 2.0;

#[derive(Clone)]
pub(crate) struct DisplayLayoutSnapshot {
    pub(crate) display_id: gpui::DisplayId,
    pub(crate) uuid: Option<String>,
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) visible_bounds: Bounds<Pixels>,
    pub(crate) is_primary: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ResolvedInitialWindow {
    pub(crate) window_bounds: WindowBounds,
    pub(crate) display_id: Option<gpui::DisplayId>,
    pub(crate) minimized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum SampledWindowState {
    Minimized {
        restore_to_maximized: bool,
        restore_bounds: Option<(f32, f32, f32, f32)>,
    },
    Fullscreen,
    Maximized {
        restore_bounds: (f32, f32, f32, f32),
    },
    Windowed {
        bounds: (f32, f32, f32, f32),
    },
}

pub(crate) fn wrap_window_bounds(rect: Bounds<Pixels>, maximized: bool) -> WindowBounds {
    if maximized {
        WindowBounds::Maximized(rect)
    } else {
        WindowBounds::Windowed(rect)
    }
}

pub(crate) fn resolve_initial_window_placement(
    saved: Option<&SavedWindowPlacement>,
    displays: &[DisplayLayoutSnapshot],
    workspace_coords: bool,
) -> ResolvedInitialWindow {
    let Some(win) = saved else {
        return ResolvedInitialWindow {
            window_bounds: WindowBounds::Windowed(bounds(
                point(px(DEFAULT_WINDOW_X), px(DEFAULT_WINDOW_Y)),
                size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
            )),
            display_id: None,
            minimized: false,
        };
    };

    if displays.is_empty() {
        let w = win.width.max(MIN_SAVED_WINDOW_WIDTH);
        let h = win.height.max(MIN_SAVED_WINDOW_HEIGHT);
        return ResolvedInitialWindow {
            window_bounds: wrap_window_bounds(
                bounds(point(px(win.x), px(win.y)), size(px(w), px(h))),
                win.maximized,
            ),
            display_id: None,
            minimized: win.minimized,
        };
    }

    let saved_center_x = win.x + win.width * 0.5;
    let saved_center_y = win.y + win.height * 0.5;
    let matched_by_uuid = win
        .display_uuid
        .as_deref()
        .and_then(|uuid| displays.iter().find(|d| d.uuid.as_deref() == Some(uuid)));
    let matched_by_center = matched_by_uuid.or_else(|| {
        displays.iter().find(|d| {
            let left = d.bounds.origin.x.as_f32();
            let top = d.bounds.origin.y.as_f32();
            let right = left + d.bounds.size.width.as_f32();
            let bottom = top + d.bounds.size.height.as_f32();
            (left..right).contains(&saved_center_x) && (top..bottom).contains(&saved_center_y)
        })
    });
    let matched_same_display = matched_by_center.is_some();
    let target = matched_by_center
        .or_else(|| displays.iter().find(|d| d.is_primary))
        .unwrap_or(&displays[0]);

    let mon_left = target.bounds.origin.x.as_f32();
    let mon_top = target.bounds.origin.y.as_f32();
    let mon_w = target.bounds.size.width.as_f32().max(1.0);
    let mon_h = target.bounds.size.height.as_f32().max(1.0);

    // On Windows, `GetWindowPlacement` / `SetWindowPlacement` express `rcNormalPosition` in
    // workspace coordinates (where `bounds.origin` maps to the top-left of `rcWork`), while
    // usable dimensions come from `visible_bounds.size`.
    let work_origin = if workspace_coords {
        target.bounds.origin
    } else {
        target.visible_bounds.origin
    };
    let work_left = work_origin.x.as_f32();
    let work_top = work_origin.y.as_f32();
    let work_w = target.visible_bounds.size.width.as_f32().max(1.0);
    let work_h = target.visible_bounds.size.height.as_f32().max(1.0);

    let min_width = MIN_SAVED_WINDOW_WIDTH.min(work_w);
    let min_height = MIN_SAVED_WINDOW_HEIGHT.min(work_h);
    let w = win.width.clamp(min_width, work_w);
    let h = win.height.clamp(min_height, work_h);

    let clamp_into_work = |raw_x: f32, raw_y: f32| -> (f32, f32) {
        let max_x = (work_left + work_w - w).max(work_left);
        let max_y = (work_top + work_h - h).max(work_top);
        (raw_x.clamp(work_left, max_x), raw_y.clamp(work_top, max_y))
    };

    let (x, y) = if matched_same_display {
        let max_titlebar_y = (work_top + work_h - TITLEBAR_VISIBLE_FLOOR_PX).max(work_top);
        let candidate_x = win.x;
        let candidate_y = win.y.clamp(work_top, max_titlebar_y);
        let center_x = candidate_x + w * 0.5;
        let center_y = candidate_y + h * 0.5;
        let margin_x = DISPLAY_CENTER_MARGIN_PX.min(mon_w * 0.25);
        let margin_y = DISPLAY_CENTER_MARGIN_PX.min(mon_h * 0.25);
        let center_in_monitor = center_x >= mon_left + margin_x
            && center_x <= mon_left + mon_w - margin_x
            && center_y >= mon_top + margin_y
            && center_y <= mon_top + mon_h - margin_y;
        if center_in_monitor {
            (candidate_x, candidate_y)
        } else {
            clamp_into_work(candidate_x, candidate_y)
        }
    } else {
        clamp_into_work(win.x, win.y)
    };

    ResolvedInitialWindow {
        window_bounds: wrap_window_bounds(
            bounds(point(px(x), px(y)), size(px(w), px(h))),
            win.maximized,
        ),
        display_id: Some(target.display_id),
        minimized: win.minimized,
    }
}

pub(crate) fn collect_display_snapshots(cx: &App) -> Vec<DisplayLayoutSnapshot> {
    let primary_id = cx.primary_display().map(|d| d.id());
    cx.displays()
        .into_iter()
        .map(|d| {
            let id = d.id();
            DisplayLayoutSnapshot {
                display_id: id,
                uuid: d.uuid().ok().map(|u| u.to_string()),
                bounds: d.bounds(),
                visible_bounds: d.visible_bounds(),
                is_primary: primary_id == Some(id),
            }
        })
        .collect()
}

pub(crate) fn resolve_initial_window_for_app(
    saved: Option<&SavedWindowPlacement>,
    cx: &App,
) -> ResolvedInitialWindow {
    let snapshots = collect_display_snapshots(cx);
    resolve_initial_window_placement(saved, &snapshots, cfg!(target_os = "windows"))
}

pub(crate) fn next_tracked_window_placement(
    previous: Option<&SavedWindowPlacement>,
    sampled: SampledWindowState,
    display_uuid: Option<&str>,
) -> Option<SavedWindowPlacement> {
    let fallback_uuid = || {
        display_uuid
            .map(str::to_string)
            .or_else(|| previous.and_then(|p| p.display_uuid.clone()))
    };
    match sampled {
        SampledWindowState::Fullscreen => previous.cloned(),
        SampledWindowState::Minimized {
            restore_to_maximized,
            restore_bounds,
        } => {
            if let Some(prev) = previous {
                let mut kept = prev.clone();
                kept.maximized = restore_to_maximized;
                kept.minimized = true;
                Some(kept)
            } else if let Some((x, y, w, h)) = restore_bounds {
                SavedWindowPlacement::new(x, y, w, h, restore_to_maximized, fallback_uuid())
                    .map(|p| p.with_minimized(true))
            } else {
                None
            }
        }
        SampledWindowState::Maximized {
            restore_bounds: (x, y, w, h),
        } => SavedWindowPlacement::new(x, y, w, h, true, fallback_uuid())
            .or_else(|| previous.cloned()),
        SampledWindowState::Windowed {
            bounds: (x, y, w, h),
        } => {
            // Ignore Win32 minimized sentinel (-32000) or off-screen background tile coordinates.
            if x <= -30_000.0 || y <= -30_000.0 {
                return previous.cloned();
            }
            SavedWindowPlacement::new(x, y, w, h, false, fallback_uuid())
                .or_else(|| previous.cloned())
        }
    }
}

pub(crate) fn sample_window_placement_state(
    window: &Window,
    in_app_fullscreen: bool,
) -> SampledWindowState {
    if in_app_fullscreen || window.is_fullscreen() {
        return SampledWindowState::Fullscreen;
    }

    let wb = window.window_bounds();
    let b = wb.get_bounds();
    let rect_tuple = (
        b.origin.x.as_f32(),
        b.origin.y.as_f32(),
        b.size.width.as_f32(),
        b.size.height.as_f32(),
    );

    if let Some(restore_to_maximized) = query_hwnd_minimized_state(raw_window_hwnd_usize(window)) {
        let restore_bounds = (rect_tuple.2 > 0.0 && rect_tuple.3 > 0.0).then_some(rect_tuple);
        return SampledWindowState::Minimized {
            restore_to_maximized,
            restore_bounds,
        };
    }

    match wb {
        WindowBounds::Fullscreen(_) => SampledWindowState::Fullscreen,
        WindowBounds::Maximized(_) => SampledWindowState::Maximized {
            restore_bounds: rect_tuple,
        },
        WindowBounds::Windowed(_) => SampledWindowState::Windowed { bounds: rect_tuple },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PreFullscreenGeometry {
    pub(crate) client_rect: PhysicalRect,
    pub(crate) monitor_rect: PhysicalRect,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent initial browser window creation flags"
)]
pub(crate) struct BrowserWindowOptionsSpec {
    pub(crate) resolved_initial_window: ResolvedInitialWindow,
    pub(crate) system_window_frame: bool,
    pub(crate) background_test: bool,
    pub(crate) focus_window: bool,
    pub(crate) defer_show: bool,
    pub(crate) title: SharedString,
}

pub(crate) fn browser_window_options(spec: BrowserWindowOptionsSpec) -> WindowOptions {
    let BrowserWindowOptionsSpec {
        resolved_initial_window,
        system_window_frame,
        background_test,
        focus_window,
        defer_show,
        title,
    } = spec;
    let initial_window_bounds = resolved_initial_window.window_bounds;
    let open_maximized = matches!(initial_window_bounds, WindowBounds::Maximized(_));
    let open_minimized = resolved_initial_window.minimized;
    // On Windows, `gpui_platform_windows 0.3` shows `WindowBounds::Maximized` windows at their
    // un-maximized `rcNormalPosition` first and then calls asynchronous `ShowWindowAsync(SW_MAXIMIZE)`.
    // Defer `show` on Windows for maximized/minimized windows (and during multi-window startup when
    // `defer_show` is set) so `SetWindowPlacement` / `SetWindowPos` applies the exact target state
    // and Z-order synchronously without intermediate frames or windows jumping over one another.
    let defer_win32_placement = cfg!(target_os = "windows") && (open_minimized || open_maximized);
    let hide_initially = background_test || open_minimized || defer_show || defer_win32_placement;
    WindowOptions {
        window_bounds: Some(initial_window_bounds),
        display_id: resolved_initial_window.display_id,
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            appears_transparent: !system_window_frame,
            ..Default::default()
        }),
        window_decorations: Some(if system_window_frame {
            WindowDecorations::Server
        } else {
            WindowDecorations::Client
        }),
        focus: !background_test && focus_window && !open_minimized && !defer_show,
        show: !hide_initially,
        inactive_frame_interval: None,
        app_id: Some("vetra".to_string()),
        ..Default::default()
    }
}

pub(crate) fn popup_overlay_window_options(
    popup_bounds: Bounds<Pixels>,
    app_id: &'static str,
    focus: bool,
    display_id: Option<gpui::DisplayId>,
) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(popup_bounds)),
        display_id,
        titlebar: None,
        focus,
        show: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        inactive_frame_interval: None,
        app_id: Some(app_id.to_string()),
        ..Default::default()
    }
}
