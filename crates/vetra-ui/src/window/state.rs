use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Pixels, RenderImage, ScrollHandle, Window, WindowHandle};
use vetra_core::{
    AppSettings, AwakeClock, BrowserState, FaviconCache, HistoryClearRange, HistoryEntryId,
    PanelEdge, SavedSession, SavedWindowPlacement, SavedWindowSession, Tab, TabId, ToolbarItem,
};
use vetra_engine::NavigationHistoryEntry;

use crate::dialogs::{
    CloseConfirmDialogView, CustomizeToolbarBarView, DownloadsPopupView, EmptyEdgeHintsOverlayView,
    FullscreenToastView, MenuPopupView, NavHistoryDirection, NavHistoryMenuView, SubmenuPopupView,
    TabContextMenuFlags, TabContextMenuView, ToolbarContextMenuView, ToolbarDragGhostView,
};
use crate::fullscreen_anim::DwmFullscreenAnimator;
use crate::motion::{
    CollapseMotionState, TabBarSlideState, TabFaviconOpacityState, TabScrollButtonsState,
};
use crate::platform::{ModalScrimGeometry, SavedWin32Placement};
use crate::text_input::TextInputController;
use crate::toolbar_drag::{
    PaletteDragState, ToolbarDragState, ToolbarFadeGhost, ToolbarItemKey, ToolbarSlideOffset,
};
use crate::widgets::{SmoothScrollHandle, new_smooth_scroll_handle};
use crate::window_placement::{FullscreenState, PreFullscreenGeometry};

use super::drag::{CustomizeParentGeometryKey, CustomizeToolbarSnapshot};
use super::settings::SettingsTabState;
use super::tab_drag::DetachedTabDragState;
use super::{
    CloseBatch, ClosingTabVisual, DEFAULT_EXPANDED_CHROME_BOTTOM_Y, DEFAULT_TAB_BAR_HEIGHT_PX,
    DEFAULT_URL_BAR_HEIGHT_PX, DecodedFaviconCache, HISTORY_PAGE_INITIAL_LIMIT, HistoryQueryCache,
    NavButtonPressState, ReloadIconAnim, TabFadeGhost, build_persisted_window_session,
    decode_initial_tab_favicons, resolve_initial_tracked_window_placement,
};
use crate::tab_layout::TabDragState;

#[derive(Default)]
pub(super) struct MainMenuPopupState {
    pub(super) btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<MenuPopupView>>,
    pub(super) closing_window: Option<WindowHandle<MenuPopupView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) closed_at: Option<Instant>,
}

#[derive(Default)]
pub(super) struct DownloadsPopupState {
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<DownloadsPopupView>>,
    pub(super) closing_window: Option<WindowHandle<DownloadsPopupView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) closed_at: Option<Instant>,
}

#[derive(Default)]
pub(super) struct TabContextMenuState {
    pub(super) right_pressed_tab: Option<TabId>,
    pub(super) middle_pressed_tab: Option<TabId>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<TabContextMenuView>>,
    pub(super) closing_window: Option<WindowHandle<TabContextMenuView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) rect_px: Option<(i32, i32, i32, i32, f32)>,
    pub(super) area_px: Option<(i32, i32, i32, i32)>,
    pub(super) target: Option<(TabId, TabContextMenuFlags)>,
    pub(super) submenu_opening: bool,
    pub(super) submenu_window: Option<WindowHandle<SubmenuPopupView>>,
    pub(super) closing_submenu_window: Option<WindowHandle<SubmenuPopupView>>,
    pub(super) submenu_hwnd: usize,
    pub(super) submenu_timer_gen: u64,
}

#[derive(Default)]
pub(super) struct NavHistoryMenuState {
    pub(super) back_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) fwd_btn_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) right_pressed_nav: Option<NavHistoryDirection>,
    pub(super) press_state: Option<NavButtonPressState>,
    pub(super) press_generation: u64,
    pub(super) hold_task: Rc<RefCell<Option<gpui::Task<()>>>>,
    pub(super) opening: bool,
    pub(super) open_gen: u64,
    pub(super) window: Option<WindowHandle<NavHistoryMenuView>>,
    pub(super) closing_window: Option<WindowHandle<NavHistoryMenuView>>,
    pub(super) hwnd: usize,
    pub(super) closing_hwnd: usize,
    pub(super) context: Option<(Option<TabId>, NavHistoryDirection)>,
    pub(super) closed_at: Option<(NavHistoryDirection, Instant)>,
    pub(super) cache: HashMap<TabId, (Vec<NavigationHistoryEntry>, Vec<NavigationHistoryEntry>)>,
}

#[derive(Default)]
pub(super) struct CloseConfirmState {
    pub(super) opening: bool,
    pub(super) window: Option<WindowHandle<CloseConfirmDialogView>>,
    pub(super) hwnd: usize,
    pub(super) scrim_hwnd: usize,
    pub(super) closing_window: Option<WindowHandle<CloseConfirmDialogView>>,
    pub(super) closing_hwnd: usize,
    pub(super) closing_scrim_cell: Option<Rc<Cell<usize>>>,
    pub(super) active_before_unload_tab: Option<TabId>,
    pub(super) active_close_batch: Option<CloseBatch>,
    pub(super) exit_approved_tabs: Vec<TabId>,
    pub(super) confirmed_single_window_close: bool,
    pub(super) popup_dismiss_watcher_gen: u64,
    pub(super) active_popup_hwnds: Vec<usize>,
}

pub(super) type BoundsSlot = Rc<RefCell<Option<Bounds<Pixels>>>>;

#[derive(Clone, Copy)]
pub(super) struct PanelSeamOverlayAnim {
    pub(super) slot: crate::toolbar_drag::NewPanelDropSlot,
    pub(super) seam_y: f32,
    pub(super) place_above: bool,
    pub(super) phase: f32,
    pub(super) target_visible: bool,
    pub(super) last_step: Instant,
}

#[derive(Clone, Copy)]
pub(super) struct EmptyEdgeHintAnim {
    pub(super) visibility: f32,
    pub(super) hover: f32,
    pub(super) last_step: Instant,
}

pub(super) struct ClosingPanelAnim {
    pub(super) id: String,
    pub(super) edge: PanelEdge,
    pub(super) edge_pos: usize,
    pub(super) height_px: f32,
    pub(super) slide: TabBarSlideState,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "tracks independent toolbar customize, popup-opening, and pointer-press flags"
)]
#[derive(Default)]
pub(super) struct ToolbarCustomizeState {
    pub(super) customize_active: bool,
    pub(super) customize_started_at: Option<Instant>,
    pub(super) customize_snapshot: Option<CustomizeToolbarSnapshot>,
    pub(super) drag_start_snapshot: Option<CustomizeToolbarSnapshot>,
    pub(super) undo_stack: Vec<CustomizeToolbarSnapshot>,
    pub(super) redo_stack: Vec<CustomizeToolbarSnapshot>,
    pub(super) drag: Option<ToolbarDragState>,
    pub(super) drag_generation: u64,
    pub(super) palette_drag: Option<PaletteDragState>,
    pub(super) palette_drag_generation: u64,
    pub(super) item_bounds: HashMap<ToolbarItemKey, BoundsSlot>,
    pub(super) panel_bounds: HashMap<String, BoundsSlot>,
    pub(super) drop_slot_bounds: HashMap<(PanelEdge, usize), BoundsSlot>,
    pub(super) empty_edge_hints: HashMap<PanelEdge, EmptyEdgeHintAnim>,
    pub(super) seam_overlay: Option<PanelSeamOverlayAnim>,
    pub(super) slide_offsets: HashMap<ToolbarItemKey, ToolbarSlideOffset>,
    pub(super) slide_last_step: Option<Instant>,
    pub(super) fade_ghosts: Vec<ToolbarFadeGhost>,
    pub(super) item_fade_in: HashMap<ToolbarItemKey, Instant>,
    pub(super) context_menu_opening: bool,
    pub(super) context_menu_open_gen: u64,
    pub(super) context_menu_window: Option<WindowHandle<ToolbarContextMenuView>>,
    pub(super) closing_context_menu_window: Option<WindowHandle<ToolbarContextMenuView>>,
    pub(super) context_menu_hwnd: usize,
    pub(super) closing_context_menu_hwnd: usize,
    pub(super) bar_opening: bool,
    pub(super) bar_open_gen: u64,
    pub(super) bar_window: Option<WindowHandle<CustomizeToolbarBarView>>,
    pub(super) closing_bar_window: Option<WindowHandle<CustomizeToolbarBarView>>,
    pub(super) bar_hwnd: usize,
    pub(super) closing_bar_hwnd: usize,
    pub(super) closing_scrim_cell: Option<Rc<Cell<usize>>>,
    pub(super) bar_last_anchor: Option<(i32, i32, i32, i32, f32)>,
    pub(super) bar_height_spring: gpui::SpringState,
    pub(super) bar_height_target: f32,
    pub(super) bar_height_animating: bool,
    pub(super) bar_height_updated_at: Option<Instant>,
    pub(super) bar_last_vp_bits: Option<(u32, u32)>,
    pub(super) overlay_sync_scheduled: Rc<Cell<bool>>,
    pub(super) last_parent_geom: Option<CustomizeParentGeometryKey>,
    pub(super) scrim_hwnd: usize,
    pub(super) scrim_motion: Option<crate::motion::PopupMotionState>,
    pub(super) scrim_last_synced_factor: Option<u8>,
    pub(super) scrim_last_rect: Rc<Cell<Option<ModalScrimGeometry>>>,
    pub(super) closing_scrim_motion: Option<crate::motion::PopupMotionState>,
    pub(super) closing_scrim_last_synced_factor: Option<u8>,
    pub(super) closing_scrim_last_rect: Rc<Cell<Option<ModalScrimGeometry>>>,
    pub(super) drag_ghost_opening: bool,
    pub(super) drag_ghost_window: Option<WindowHandle<ToolbarDragGhostView>>,
    pub(super) drag_ghost_hwnd: usize,
    pub(super) drag_ghost_item: Option<ToolbarItem>,
    pub(super) drag_ghost_last_screen_pos: Option<(i32, i32, f32)>,
    pub(super) edge_hints_opening: bool,
    pub(super) edge_hints_window: Option<WindowHandle<EmptyEdgeHintsOverlayView>>,
    pub(super) edge_hints_hwnd: usize,
    pub(super) edge_hints_visible: bool,
    pub(super) edge_hints_last_rect: Option<crate::fullscreen_anim::PhysicalRect>,
    pub(super) right_pressed_toolbar: bool,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "tracks independent fullscreen toast, viewport-pretarget, and applied-mode flags"
)]
pub(super) struct FullscreenUiState {
    pub(super) toast_opening: bool,
    pub(super) toast_dismissed_in_trigger: bool,
    pub(super) toast_width_px: f32,
    pub(super) toast_window: Option<WindowHandle<FullscreenToastView>>,
    pub(super) dwm_animator: DwmFullscreenAnimator,
    pub(super) transition_pending_apply: Option<bool>,
    pub(super) transition_generation: u64,
    pub(super) viewport_pretargeted: bool,
    pub(super) saved_pre_geometry: Option<PreFullscreenGeometry>,
    pub(super) chrome_reveal_started_at: Option<Instant>,
    pub(super) state: FullscreenState,
    pub(super) applied_window_fullscreen: bool,
    pub(super) applied_was_html5: bool,
}

impl FullscreenUiState {
    pub(super) fn new(allow_dwm: bool) -> Self {
        Self {
            toast_opening: false,
            toast_dismissed_in_trigger: false,
            toast_width_px: 280.0,
            toast_window: None,
            dwm_animator: DwmFullscreenAnimator::new(allow_dwm),
            transition_pending_apply: None,
            transition_generation: 0,
            viewport_pretargeted: false,
            saved_pre_geometry: None,
            chrome_reveal_started_at: None,
            state: FullscreenState::default(),
            applied_window_fullscreen: false,
            applied_was_html5: false,
        }
    }
}

pub(super) struct FaviconUiState {
    pub(super) tab_favicons: HashMap<TabId, Arc<RenderImage>>,
    pub(super) tab_favicon_opacity: RefCell<HashMap<TabId, TabFaviconOpacityState>>,
    pub(super) site_favicons: HashMap<String, Arc<RenderImage>>,
    pub(super) site_favicon_fade_in: HashMap<String, Instant>,
    pub(super) in_flight_standalone: HashSet<String>,
    pub(super) failed_standalone: HashMap<String, Instant>,
    pub(super) tab_audio_reveal: RefCell<HashMap<TabId, CollapseMotionState>>,
    pub(super) cache: FaviconCache,
    pub(super) decoded_cache: RefCell<DecodedFaviconCache<Arc<RenderImage>>>,
    pub(super) dirty_since: Option<Instant>,
    pub(super) unsaved: Arc<Mutex<Option<FaviconCache>>>,
}

impl FaviconUiState {
    pub(super) fn from_tabs(
        tabs: &[Tab],
        cache: FaviconCache,
        unsaved: Arc<Mutex<Option<FaviconCache>>>,
        now: Instant,
        cx: &App,
    ) -> Self {
        let (tab_favicons, tab_favicon_opacity) = decode_initial_tab_favicons(tabs, now, cx);
        Self {
            tab_favicons,
            tab_favicon_opacity: RefCell::new(tab_favicon_opacity),
            site_favicons: HashMap::new(),
            site_favicon_fade_in: HashMap::new(),
            in_flight_standalone: HashSet::new(),
            failed_standalone: HashMap::new(),
            tab_audio_reveal: RefCell::new(HashMap::new()),
            cache,
            decoded_cache: RefCell::new(DecodedFaviconCache::default()),
            dirty_since: None,
            unsaved,
        }
    }
}

pub(super) const EXTERNAL_FILE_DRAG_HOVER_RAISE_DWELL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TabStripFileDropTarget {
    pub(super) insert_index: usize,
    pub(super) marker_x_px: f32,
}

#[derive(Default)]
pub(super) struct ExternalFileDropState {
    pub(super) opacity_spring: gpui::SpringState,
    pub(super) x_spring: gpui::SpringState,
    pub(super) last_step: Option<Instant>,
    pub(super) target: Option<TabStripFileDropTarget>,
    pub(super) raise_task: Option<gpui::Task<()>>,
}

impl ExternalFileDropState {
    pub(super) fn step_indicator(
        &mut self,
        target: Option<TabStripFileDropTarget>,
        now: Instant,
        reduce_motion: bool,
    ) -> (f32, Option<f32>, bool) {
        let dt = self.last_step.map_or(0.0, |prev| {
            now.saturating_duration_since(prev).as_secs_f32().min(0.1)
        });
        self.last_step = Some(now);

        if let Some(t) = target {
            if self.opacity_spring.position <= 0.01 {
                self.x_spring = gpui::SpringState {
                    position: t.marker_x_px,
                    velocity: 0.0,
                };
            }
            self.target = Some(t);
        }

        let target_opacity = if target.is_some() { 1.0 } else { 0.0 };
        let target_x = target
            .map(|t| t.marker_x_px)
            .or_else(|| self.target.map(|t| t.marker_x_px));

        if reduce_motion {
            self.opacity_spring = gpui::SpringState {
                position: target_opacity,
                velocity: 0.0,
            };
            if let Some(tx) = target_x {
                self.x_spring = gpui::SpringState {
                    position: tx,
                    velocity: 0.0,
                };
            }
            if target.is_none() {
                self.target = None;
            }
            return (target_opacity, target.map(|t| t.marker_x_px), false);
        }

        let opacity_cfg = crate::motion::effects_fast_spring();
        if dt > 0.0 {
            self.opacity_spring = opacity_cfg.step(self.opacity_spring, target_opacity, dt);
        }
        let opacity_settled = opacity_cfg.is_settled(
            self.opacity_spring,
            target_opacity,
            crate::motion::SPRING_SETTLE_EPSILON,
        );
        if opacity_settled {
            self.opacity_spring = gpui::SpringState {
                position: target_opacity,
                velocity: 0.0,
            };
        }

        let mut x_settled = true;
        if let Some(tx) = target_x {
            let x_cfg = crate::motion::spatial_fast_spring();
            if dt > 0.0 {
                self.x_spring = x_cfg.step(self.x_spring, tx, dt);
            }
            x_settled = x_cfg.is_settled(self.x_spring, tx, 0.25);
            if x_settled {
                self.x_spring = gpui::SpringState {
                    position: tx,
                    velocity: 0.0,
                };
            }
        }

        let opacity = self.opacity_spring.position.clamp(0.0, 1.0);
        if target.is_none() && opacity_settled && opacity <= 0.005 {
            self.target = None;
            return (0.0, None, false);
        }
        let marker_x = target_x.map(|_| self.x_spring.position);
        (opacity, marker_x, !opacity_settled || !x_settled)
    }
}

pub(super) fn compute_tab_strip_file_drop_target(
    cursor_x: f32,
    tab_rects: &[(usize, f32, f32)],
    min_x: f32,
    max_x: f32,
    gap_px: f32,
) -> TabStripFileDropTarget {
    let clamped_max = max_x.max(min_x);
    if tab_rects.is_empty() {
        return TabStripFileDropTarget {
            insert_index: 0,
            marker_x_px: min_x,
        };
    }
    for (pos, &(tab_idx, left, right)) in tab_rects.iter().enumerate() {
        let mid = f32::midpoint(left, right);
        if cursor_x < mid {
            let raw_x = if pos == 0 {
                left - gap_px * 0.5
            } else {
                f32::midpoint(tab_rects[pos - 1].2, left)
            };
            return TabStripFileDropTarget {
                insert_index: tab_idx,
                marker_x_px: raw_x.clamp(min_x, clamped_max),
            };
        }
    }
    let &(last_idx, _, last_right) = &tab_rects[tab_rects.len() - 1];
    TabStripFileDropTarget {
        insert_index: last_idx + 1,
        marker_x_px: (last_right + gap_px * 0.5).clamp(min_x, clamped_max),
    }
}

pub(super) struct TabStripUiState {
    pub(super) scroll: ScrollHandle,
    pub(super) smooth_scroll: SmoothScrollHandle,
    pub(super) vertical_scroll: ScrollHandle,
    pub(super) vertical_smooth_scroll: SmoothScrollHandle,
    pub(super) scroll_buttons: RefCell<TabScrollButtonsState>,
    pub(super) pending_reveal_tab: Cell<Option<TabId>>,
    pub(super) scroll_hold_task: Rc<RefCell<Option<gpui::Task<()>>>>,
    pub(super) slide: TabBarSlideState,
    pub(super) widths: Rc<RefCell<HashMap<TabId, f32>>>,
    pub(super) bounds: Rc<RefCell<HashMap<TabId, Bounds<Pixels>>>>,
    pub(super) bar_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(super) viewport_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) drag: Option<TabDragState>,
    pub(super) drag_generation: u64,
    pub(super) detached_drag: Option<DetachedTabDragState>,
    pub(super) detached_drag_generation: u64,
    pub(super) slide_offsets: HashMap<TabId, ToolbarSlideOffset>,
    pub(super) extra_width: ToolbarSlideOffset,
    pub(super) slide_last_step: Option<Instant>,
    pub(super) fade_ghosts: Vec<TabFadeGhost>,
    pub(super) item_fade_in: HashMap<TabId, Instant>,
    pub(super) opening_tabs: HashMap<TabId, Option<Instant>>,
    pub(super) closing_tabs: Vec<ClosingTabVisual>,
    pub(super) tab_close_reveal: RefCell<HashMap<TabId, CollapseMotionState>>,
    pub(super) tab_title_reveal: RefCell<HashMap<TabId, CollapseMotionState>>,
    pub(super) pinned_separator_reveal: RefCell<Option<CollapseMotionState>>,
    pub(super) pinned_separator_last_index: Cell<usize>,
    pub(super) vertical_layout_reflow: RefCell<super::render_chrome::VerticalTabReflowState>,
    pub(super) external_file_drop: RefCell<ExternalFileDropState>,
}

impl TabStripUiState {
    pub(super) fn new(tab_bar_visible: bool, active_tab: Option<TabId>, now: Instant) -> Self {
        Self {
            scroll: ScrollHandle::new(),
            smooth_scroll: new_smooth_scroll_handle(),
            vertical_scroll: ScrollHandle::new(),
            vertical_smooth_scroll: new_smooth_scroll_handle(),
            scroll_buttons: RefCell::new(TabScrollButtonsState::new(now)),
            pending_reveal_tab: Cell::new(active_tab),
            scroll_hold_task: Rc::new(RefCell::new(None)),
            slide: TabBarSlideState::new(tab_bar_visible, now),
            widths: Rc::new(RefCell::new(HashMap::new())),
            bounds: Rc::new(RefCell::new(HashMap::new())),
            bar_bounds: Rc::new(Cell::new(None)),
            viewport_bounds: Rc::new(RefCell::new(None)),
            drag: None,
            drag_generation: 0,
            detached_drag: None,
            detached_drag_generation: 0,
            slide_offsets: HashMap::new(),
            extra_width: ToolbarSlideOffset::default(),
            slide_last_step: None,
            fade_ghosts: Vec::new(),
            item_fade_in: HashMap::new(),
            opening_tabs: HashMap::new(),
            closing_tabs: Vec::new(),
            tab_close_reveal: RefCell::new(HashMap::new()),
            tab_title_reveal: RefCell::new(HashMap::new()),
            pinned_separator_reveal: RefCell::new(None),
            pinned_separator_last_index: Cell::new(0),
            vertical_layout_reflow: RefCell::new(
                super::render_chrome::VerticalTabReflowState::default(),
            ),
            external_file_drop: RefCell::new(ExternalFileDropState::default()),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct SidePanelResizeState {
    pub(super) panel_id: String,
    pub(super) edge: PanelEdge,
    pub(super) start_screen_x: i32,
    pub(super) start_width_px: f32,
    pub(super) pre_resize_snapshot: Option<super::drag::CustomizeToolbarSnapshot>,
}

#[derive(Default)]
pub(super) struct SidePanelOverlaySlot {
    pub(super) opening: bool,
    pub(super) window: Option<WindowHandle<super::render_viewport::SidePanelOverlayView>>,
    pub(super) hwnd: usize,
    pub(super) visible: bool,
    pub(super) last_rect: Option<crate::fullscreen_anim::PhysicalRect>,
    pub(super) last_origin_logical: (f32, f32),
    pub(super) frame_clip: super::render_viewport::SidePanelOverlayFrameClip,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "tracks independent hover flags for all four window edges"
)]
pub(super) struct ChromeMetricsState {
    pub(super) pointer_near_top: bool,
    pub(super) pointer_near_bottom: bool,
    pub(super) pointer_near_left: bool,
    pub(super) pointer_near_right: bool,
    pub(super) left_hover_entered_at: Option<Instant>,
    pub(super) right_hover_entered_at: Option<Instant>,
    pub(super) left_hover_left_at: Option<Instant>,
    pub(super) right_hover_left_at: Option<Instant>,
    pub(super) expanded_chrome_bottom_y: Rc<RefCell<f32>>,
    pub(super) bottom_chrome_top_y: Rc<RefCell<Option<f32>>>,
    pub(super) real_bottom_chrome_top_y: Rc<RefCell<Option<f32>>>,
    pub(super) left_chrome_right_x: Rc<RefCell<Option<f32>>>,
    pub(super) real_left_chrome_right_x: Rc<RefCell<Option<f32>>>,
    pub(super) left_chrome_y_bounds: Rc<RefCell<Option<(f32, f32)>>>,
    pub(super) right_chrome_left_x: Rc<RefCell<Option<f32>>>,
    pub(super) real_right_chrome_left_x: Rc<RefCell<Option<f32>>>,
    pub(super) right_chrome_y_bounds: Rc<RefCell<Option<(f32, f32)>>>,
    pub(super) side_panel_resize: Option<SidePanelResizeState>,
    pub(super) side_panel_resize_generation: u64,
    pub(super) left_overlay: SidePanelOverlaySlot,
    pub(super) right_overlay: SidePanelOverlaySlot,
    pub(super) side_panels_collapsing_from_customize: HashSet<String>,
    pub(super) latest_viewport_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(super) panel_slides: HashMap<String, TabBarSlideState>,
    pub(super) panel_rail_slides: HashMap<String, TabBarSlideState>,
    pub(super) panel_slides_initialized: bool,
    pub(super) prev_panel_layout: Vec<(String, PanelEdge, usize)>,
    pub(super) closing_panels: Vec<ClosingPanelAnim>,
    pub(super) panel_heights: HashMap<String, Rc<Cell<f32>>>,
    pub(super) measured_tab_bar_height: Rc<Cell<f32>>,
    pub(super) measured_url_bar_height: Rc<Cell<f32>>,
    pub(super) window_controls_bounds: BoundsSlot,
    pub(super) window_controls_max_bounds: BoundsSlot,
    pub(super) tab_bar_width_sample: Rc<Cell<(f32, f32)>>,
    pub(super) measured_new_tab_btn_width: Rc<Cell<f32>>,
    pub(super) reload_spin_nonce: u64,
    pub(super) reload_btn_was_stop: Cell<bool>,
    pub(super) reload_btn_swap_nonce: Cell<u64>,
    pub(super) reload_last_anim: Cell<ReloadIconAnim>,
}

impl Default for ChromeMetricsState {
    fn default() -> Self {
        Self {
            pointer_near_top: false,
            pointer_near_bottom: false,
            pointer_near_left: false,
            pointer_near_right: false,
            left_hover_entered_at: None,
            right_hover_entered_at: None,
            left_hover_left_at: None,
            right_hover_left_at: None,
            expanded_chrome_bottom_y: Rc::new(RefCell::new(DEFAULT_EXPANDED_CHROME_BOTTOM_Y)),
            bottom_chrome_top_y: Rc::new(RefCell::new(None)),
            real_bottom_chrome_top_y: Rc::new(RefCell::new(None)),
            left_chrome_right_x: Rc::new(RefCell::new(None)),
            real_left_chrome_right_x: Rc::new(RefCell::new(None)),
            left_chrome_y_bounds: Rc::new(RefCell::new(None)),
            right_chrome_left_x: Rc::new(RefCell::new(None)),
            real_right_chrome_left_x: Rc::new(RefCell::new(None)),
            right_chrome_y_bounds: Rc::new(RefCell::new(None)),
            side_panel_resize: None,
            side_panel_resize_generation: 0,
            left_overlay: SidePanelOverlaySlot::default(),
            right_overlay: SidePanelOverlaySlot::default(),
            side_panels_collapsing_from_customize: HashSet::new(),
            latest_viewport_bounds: Rc::new(Cell::new(None)),
            panel_slides: HashMap::new(),
            panel_rail_slides: HashMap::new(),
            panel_slides_initialized: false,
            prev_panel_layout: Vec::new(),
            closing_panels: Vec::new(),
            panel_heights: HashMap::new(),
            measured_tab_bar_height: Rc::new(Cell::new(DEFAULT_TAB_BAR_HEIGHT_PX)),
            measured_url_bar_height: Rc::new(Cell::new(DEFAULT_URL_BAR_HEIGHT_PX)),
            window_controls_bounds: Rc::new(RefCell::new(None)),
            window_controls_max_bounds: Rc::new(RefCell::new(None)),
            tab_bar_width_sample: Rc::new(Cell::new((0.0, 0.0))),
            measured_new_tab_btn_width: Rc::new(Cell::new(0.0)),
            reload_spin_nonce: 0,
            reload_btn_was_stop: Cell::new(false),
            reload_btn_swap_nonce: Cell::new(0),
            reload_last_anim: Cell::new(ReloadIconAnim::None),
        }
    }
}

pub(super) struct InternalPagesUiState {
    pub(super) settings_tabs: HashMap<TabId, SettingsTabState>,
    pub(super) settings_slider_dragging: bool,
    pub(super) history_search: TextInputController,
    pub(super) history_scroll: ScrollHandle,
    pub(super) history_smooth_scroll: SmoothScrollHandle,
    pub(super) history_clear_range: HistoryClearRange,
    pub(super) history_selected_ids: HashSet<HistoryEntryId>,
    pub(super) history_selection_anchor: Option<HistoryEntryId>,
    pub(super) history_visible_limit: usize,
    pub(super) history_query_cache: Option<HistoryQueryCache>,
    pub(super) tab_active_visit: HashMap<TabId, (usize, HistoryEntryId, bool)>,
    pub(super) downloads_search: TextInputController,
    pub(super) downloads_scroll: ScrollHandle,
    pub(super) downloads_smooth_scroll: SmoothScrollHandle,
    pub(super) downloads_filter: vetra_core::DownloadFilter,
    pub(super) extensions_search: TextInputController,
    pub(super) extensions_scroll: ScrollHandle,
    pub(super) extensions_smooth_scroll: SmoothScrollHandle,
    pub(super) bookmarks: super::BookmarksPageUiState,
    pub(super) about_scroll: ScrollHandle,
    pub(super) about_smooth_scroll: SmoothScrollHandle,
    pub(super) credits_scroll: ScrollHandle,
    pub(super) credits_smooth_scroll: SmoothScrollHandle,
    pub(super) credits_expanded: HashSet<String>,
}

impl InternalPagesUiState {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            settings_tabs: HashMap::new(),
            settings_slider_dragging: false,
            history_search: TextInputController::new("", now),
            history_scroll: ScrollHandle::new(),
            history_smooth_scroll: new_smooth_scroll_handle(),
            history_clear_range: HistoryClearRange::default(),
            history_selected_ids: HashSet::new(),
            history_selection_anchor: None,
            history_visible_limit: HISTORY_PAGE_INITIAL_LIMIT,
            history_query_cache: None,
            tab_active_visit: HashMap::new(),
            downloads_search: TextInputController::new("", now),
            downloads_scroll: ScrollHandle::new(),
            downloads_smooth_scroll: new_smooth_scroll_handle(),
            downloads_filter: vetra_core::DownloadFilter::All,
            extensions_search: TextInputController::new("", now),
            extensions_scroll: ScrollHandle::new(),
            extensions_smooth_scroll: new_smooth_scroll_handle(),
            bookmarks: super::BookmarksPageUiState::new(now),
            about_scroll: ScrollHandle::new(),
            about_smooth_scroll: new_smooth_scroll_handle(),
            credits_scroll: ScrollHandle::new(),
            credits_smooth_scroll: new_smooth_scroll_handle(),
            credits_expanded: HashSet::new(),
        }
    }
}

pub(super) struct SessionPersistenceState {
    pub(super) background_test_saved_window: Arc<Mutex<Option<SavedWin32Placement>>>,
    pub(super) tracked_window_placement: Option<SavedWindowPlacement>,
    pub(super) last_saved_session: SavedSession,
    pub(super) pending_session: SavedSession,
    pub(super) dirty_since: Option<Instant>,
    pub(super) last_periodic_stage_at: Option<Instant>,
    pub(super) awake_clock: AwakeClock,
    pub(super) last_sweep_awake: Duration,
}

impl SessionPersistenceState {
    pub(super) fn load_and_init(
        state: &BrowserState,
        settings: &AppSettings,
        session_path: &std::path::Path,
        restored_window: Option<&SavedWindowSession>,
        is_anonymous: bool,
        window: &Window,
        cx: &App,
    ) -> Self {
        let existing_disk_session = SavedSession::load_from_file(session_path).unwrap_or_default();
        let tracked_window_placement = resolve_initial_tracked_window_placement(
            restored_window,
            &existing_disk_session,
            window,
            cx,
        );
        let now = Instant::now();
        let initial_session = SavedSession::from_windows(vec![build_persisted_window_session(
            state,
            tracked_window_placement.clone(),
            settings,
        )]);
        let dirty_since = if !is_anonymous && initial_session != existing_disk_session {
            Some(now)
        } else {
            None
        };
        Self {
            background_test_saved_window: Arc::new(Mutex::new(None)),
            tracked_window_placement,
            last_saved_session: existing_disk_session,
            pending_session: initial_session,
            dirty_since,
            last_periodic_stage_at: Some(now),
            awake_clock: AwakeClock::new(now),
            last_sweep_awake: Duration::ZERO,
        }
    }
}
