use gpui::{Context, Pixels, Window};
use std::sync::atomic::Ordering;
use tracing::debug;
use vetra_core::InternalPage;

use crate::platform::{
    OpenFileDialogStrings, activate_browser_window, show_open_files_dialog_blocking,
};
use crate::window::{TabStripFileDropTarget, VetraWindow, compute_tab_strip_file_drop_target};

impl VetraWindow {
    pub(in crate::window) fn resolve_tab_strip_file_drop_target(
        &self,
        mouse_pos: gpui::Point<Pixels>,
        gap_px: f32,
    ) -> Option<TabStripFileDropTarget> {
        let bar_bounds = self.tab_strip.bar_bounds.get()?;
        if !tab_strip_file_drop_hit_contains(bar_bounds, mouse_pos) {
            return None;
        }
        let bar_left = f32::from(bar_bounds.origin.x);
        let bar_right = bar_left + f32::from(bar_bounds.size.width);
        let (min_x, max_x) = if let Some(vp) = *self.tab_strip.viewport_bounds.borrow() {
            let vp_left = f32::from(vp.origin.x);
            let vp_right = vp_left + f32::from(vp.size.width);
            (
                vp_left.max(bar_left + 1.5),
                (vp_right + gap_px * 0.5).min(bar_right - 1.5),
            )
        } else {
            (bar_left + 1.5, bar_right - 1.5)
        };
        let bounds_map = self.tab_strip.bounds.borrow();
        let tab_rects: Vec<(usize, f32, f32)> = self
            .state
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(idx, tab)| {
                let b = bounds_map.get(&tab.id)?;
                let left = f32::from(b.origin.x);
                Some((idx, left, left + f32::from(b.size.width)))
            })
            .collect();
        Some(compute_tab_strip_file_drop_target(
            f32::from(mouse_pos.x),
            &tab_rects,
            min_x,
            max_x,
            gap_px,
        ))
    }

    pub(in crate::window) fn handle_external_paths_drop(
        &mut self,
        paths: &[std::path::PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        let mouse_pos = window.mouse_position();
        let tab_strip_target = if self.toolbar.customize_active {
            None
        } else {
            let gap_px = self
                .resolve_chrome_style(Some("tab-bar"), &[])
                .gap
                .unwrap_or(6.0);
            self.resolve_tab_strip_file_drop_target(mouse_pos, gap_px)
        };
        let (reuse_empty_newtab, insert_at) = resolve_external_file_drop_policy(tab_strip_target);
        {
            self.tab_strip.external_file_drop.borrow_mut().raise_task = None;
        }
        debug!(
            file_count = paths.len(),
            ?insert_at,
            reuse_empty_newtab,
            mouse_x = f32::from(mouse_pos.x),
            mouse_y = f32::from(mouse_pos.y),
            "Scheduling deferred external file drop"
        );
        // Defer browser/tab creation and window activation until after OLE `IDropTarget::Drop`
        // returns to the drag source (e.g. Explorer) so creating a CEF child HWND never contends
        // with an in-flight `DoDragDrop` modal loop. Use `activate_browser_window` instead of
        // `gpui::Window::activate_window()` because `gpui_platform_windows 0.3` synthesizes
        // `SendInput(VK_MENU)` (Alt) which falls through to `DefWindowProcW(SC_KEYMENU)` and
        // enters an invisible modal menu loop that stalls CEF navigation until focus changes.
        let dropped_paths = paths.to_vec();
        let hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        cx.spawn_in(window, async move |this, cx| {
            let opened = this
                .update_in(cx, |view, _window, cx| {
                    view.open_local_files(&dropped_paths, reuse_empty_newtab, insert_at, cx)
                })
                .unwrap_or(false);
            if opened {
                activate_browser_window(hwnd_raw);
            }
        })
        .detach();
    }

    pub(in crate::window) fn open_local_files(
        &mut self,
        paths: &[std::path::PathBuf],
        reuse_empty_newtab: bool,
        insert_at: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let active_is_empty_newtab = self
            .state
            .active_tab()
            .is_some_and(|t| t.internal_page() == Some(InternalPage::NewTab));
        let plan = plan_open_local_files(
            paths,
            active_is_empty_newtab,
            self.is_popup_window,
            reuse_empty_newtab,
        );
        if plan.is_empty() {
            return false;
        }
        if let Some(url) = plan.navigate_active {
            self.navigate_active(&url, cx);
        }
        let before_id = insert_at.and_then(|idx| self.state.tabs.get(idx).map(|t| t.id));
        for url in plan.open_new_tabs {
            if before_id.is_some() {
                self.open_new_tab_before(before_id, url, cx);
            } else {
                self.open_new_tab(url, cx);
            }
        }
        true
    }

    pub(in crate::window) fn prompt_and_open_files(&mut self, cx: &mut Context<Self>) {
        let s = self.settings.language.strings();
        let dialog_strings = OpenFileDialogStrings {
            title: s.open_file_dialog_title.to_string(),
            filter_all: s.open_file_filter_all.to_string(),
        };
        let owner_hwnd_raw = self.window_hwnd.load(Ordering::Relaxed);
        let pick_task = cx
            .background_executor()
            .spawn(async move { show_open_files_dialog_blocking(owner_hwnd_raw, dialog_strings) });
        cx.spawn(async move |this, cx| {
            let paths = pick_task.await;
            if paths.is_empty() {
                return;
            }
            let _ = this.update(cx, |view, cx| {
                view.open_local_files(&paths, true, None, cx);
            });
        })
        .detach();
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::window) struct LocalFilesOpenPlan {
    pub(in crate::window) navigate_active: Option<String>,
    pub(in crate::window) open_new_tabs: Vec<String>,
}

impl LocalFilesOpenPlan {
    pub(in crate::window) fn is_empty(&self) -> bool {
        self.navigate_active.is_none() && self.open_new_tabs.is_empty()
    }
}

pub(in crate::window) fn plan_open_local_files(
    paths: &[std::path::PathBuf],
    active_is_empty_newtab: bool,
    is_popup_window: bool,
    reuse_empty_newtab: bool,
) -> LocalFilesOpenPlan {
    let mut urls = Vec::with_capacity(paths.len());
    for path in paths {
        let abs = if path.is_absolute() {
            path.clone()
        } else {
            match std::path::absolute(path) {
                Ok(p) => p,
                Err(_) => continue,
            }
        };
        if let Some(url) = vetra_core::file_path_to_url(&abs) {
            urls.push(url);
        }
    }
    if urls.is_empty() {
        return LocalFilesOpenPlan::default();
    }
    if is_popup_window {
        return LocalFilesOpenPlan {
            navigate_active: Some(urls.remove(0)),
            open_new_tabs: Vec::new(),
        };
    }
    if reuse_empty_newtab && active_is_empty_newtab {
        let first = urls.remove(0);
        LocalFilesOpenPlan {
            navigate_active: Some(first),
            open_new_tabs: urls,
        }
    } else {
        LocalFilesOpenPlan {
            navigate_active: None,
            open_new_tabs: urls,
        }
    }
}

const TAB_STRIP_FILE_DROP_HIT_PAD_X_PX: f32 = 4.0;
const TAB_STRIP_FILE_DROP_HIT_PAD_Y_PX: f32 = 6.0;

pub(in crate::window) fn resolve_external_file_drop_policy(
    tab_strip_target: Option<TabStripFileDropTarget>,
) -> (bool, Option<usize>) {
    match tab_strip_target {
        Some(target) => (false, Some(target.insert_index)),
        None => (true, None),
    }
}

pub(in crate::window) fn tab_strip_file_drop_hit_contains(
    bar_bounds: gpui::Bounds<Pixels>,
    mouse_pos: gpui::Point<Pixels>,
) -> bool {
    let left = f32::from(bar_bounds.origin.x) - TAB_STRIP_FILE_DROP_HIT_PAD_X_PX;
    let right = f32::from(bar_bounds.origin.x)
        + f32::from(bar_bounds.size.width)
        + TAB_STRIP_FILE_DROP_HIT_PAD_X_PX;
    let top = f32::from(bar_bounds.origin.y) - TAB_STRIP_FILE_DROP_HIT_PAD_Y_PX;
    let bottom = f32::from(bar_bounds.origin.y)
        + f32::from(bar_bounds.size.height)
        + TAB_STRIP_FILE_DROP_HIT_PAD_Y_PX;
    let x = f32::from(mouse_pos.x);
    let y = f32::from(mouse_pos.y);
    (left..=right).contains(&x) && (top..=bottom).contains(&y)
}

#[cfg(test)]
mod open_local_files_tests {
    use super::*;
    use gpui::px;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    #[test]
    fn reuses_empty_new_tab_when_allowed_and_opens_rest_in_new_tabs() {
        let paths = vec![
            PathBuf::from(r"C:\tmp\photo.png"),
            PathBuf::from(r"C:\tmp\archive.mhtml"),
            PathBuf::from(r"C:\tmp\script.js"),
        ];
        let plan = plan_open_local_files(&paths, true, false, true);
        assert_eq!(
            plan,
            LocalFilesOpenPlan {
                navigate_active: Some("file:///C:/tmp/photo.png".to_string()),
                open_new_tabs: vec![
                    "file:///C:/tmp/archive.mhtml".to_string(),
                    "file:///C:/tmp/script.js".to_string(),
                ],
            }
        );
    }

    #[test]
    fn opens_all_in_new_tabs_when_active_is_not_new_tab_or_dropped_on_tab_strip() {
        let paths = vec![
            PathBuf::from(r"C:\tmp\photo.png"),
            PathBuf::from(r"C:\tmp\script.js"),
        ];
        // Active tab is a website or settings page -> never overwrite it.
        let plan_busy = plan_open_local_files(&paths, false, false, true);
        assert_eq!(plan_busy.navigate_active, None);
        assert_eq!(plan_busy.open_new_tabs.len(), 2);

        // Dropped onto tab strip -> always open new tabs even on an empty NewTab.
        let plan_strip = plan_open_local_files(&paths, true, false, false);
        assert_eq!(plan_strip.navigate_active, None);
        assert_eq!(plan_strip.open_new_tabs.len(), 2);
    }

    #[test]
    fn navigates_single_file_in_popup_window_and_ignores_empty_list() {
        let paths = vec![
            PathBuf::from(r"C:\tmp\first.html"),
            PathBuf::from(r"C:\tmp\second.html"),
        ];
        let plan = plan_open_local_files(&paths, false, true, true);
        assert_eq!(
            plan,
            LocalFilesOpenPlan {
                navigate_active: Some("file:///C:/tmp/first.html".to_string()),
                open_new_tabs: Vec::new(),
            }
        );
        assert!(plan_open_local_files(&[], true, false, true).is_empty());
    }

    #[test]
    fn tab_strip_file_drop_target_picks_nearest_gap_and_clamps_marker() {
        let tabs = vec![(0, 10.0, 110.0), (1, 116.0, 216.0), (2, 222.0, 322.0)];
        // Left half of first tab -> before index 0
        let t0 = compute_tab_strip_file_drop_target(30.0, &tabs, 8.0, 400.0, 6.0);
        assert_eq!(t0.insert_index, 0);
        assert!((t0.marker_x_px - 8.0).abs() < 0.01);

        // Right half of first tab -> between 0 and 1 (index 1, midpoint of 110..116 = 113)
        let t1 = compute_tab_strip_file_drop_target(90.0, &tabs, 8.0, 400.0, 6.0);
        assert_eq!(t1.insert_index, 1);
        assert!((t1.marker_x_px - 113.0).abs() < 0.01);

        // Left half of second tab -> also index 1
        let t1b = compute_tab_strip_file_drop_target(140.0, &tabs, 8.0, 400.0, 6.0);
        assert_eq!(t1b.insert_index, 1);
        assert!((t1b.marker_x_px - 113.0).abs() < 0.01);

        // Empty trailing space past last tab -> append at end (index 3, right after 322 + 3 = 325)
        let t_end = compute_tab_strip_file_drop_target(380.0, &tabs, 8.0, 400.0, 6.0);
        assert_eq!(t_end.insert_index, 3);
        assert!((t_end.marker_x_px - 325.0).abs() < 0.01);

        // Non-contiguous measured indices still map to the original tab-strip indices.
        let sparse = vec![(0, 10.0, 90.0), (3, 96.0, 176.0)];
        let t_mid = compute_tab_strip_file_drop_target(100.0, &sparse, 8.0, 400.0, 6.0);
        assert_eq!(t_mid.insert_index, 3);
        let t_after = compute_tab_strip_file_drop_target(250.0, &sparse, 8.0, 400.0, 6.0);
        assert_eq!(t_after.insert_index, 4);

        // Empty strip -> index 0 at min_x
        let empty = compute_tab_strip_file_drop_target(50.0, &[], 12.0, 400.0, 6.0);
        assert_eq!(empty.insert_index, 0);
        assert!((empty.marker_x_px - 12.0).abs() < 0.01);
    }

    #[test]
    fn external_file_drop_policy_uses_strip_index_when_hit_and_reuses_newtab_otherwise() {
        let target = TabStripFileDropTarget {
            insert_index: 1,
            marker_x_px: 113.0,
        };
        assert_eq!(
            resolve_external_file_drop_policy(Some(target)),
            (false, Some(1))
        );
        assert_eq!(resolve_external_file_drop_policy(None), (true, None));
    }

    #[test]
    fn external_file_drop_indicator_snaps_initial_x_slides_smoothly_and_fades_out() {
        let mut state = crate::window::state::ExternalFileDropState::default();
        let t0 = Instant::now();
        let target_a = TabStripFileDropTarget {
            insert_index: 1,
            marker_x_px: 120.0,
        };
        let (op0, x0, anim0) = state.step_indicator(Some(target_a), t0, false);
        assert_eq!(x0, Some(120.0));
        assert!(op0 < 0.05);
        assert!(anim0);

        let t1 = t0 + Duration::from_millis(60);
        let (op1, x1, _) = state.step_indicator(Some(target_a), t1, false);
        assert!(op1 > 0.2);
        assert_eq!(x1, Some(120.0));

        // Moving to another slot slides x smoothly rather than jumping immediately.
        let target_b = TabStripFileDropTarget {
            insert_index: 2,
            marker_x_px: 240.0,
        };
        let t2 = t1 + Duration::from_millis(16);
        let (_, x2, anim2) = state.step_indicator(Some(target_b), t2, false);
        let x2_val = x2.expect("marker x");
        assert!(x2_val > 120.0 && x2_val < 240.0);
        assert!(anim2);

        // Reduced motion snaps immediately and clears target when hidden.
        let (op_rm, x_rm, anim_rm) = state.step_indicator(Some(target_b), t2, true);
        assert_eq!(op_rm, 1.0);
        assert_eq!(x_rm, Some(240.0));
        assert!(!anim_rm);

        let (op_hide, x_hide, anim_hide) = state.step_indicator(None, t2, true);
        assert_eq!(op_hide, 0.0);
        assert_eq!(x_hide, None);
        assert!(!anim_hide);
        assert!(state.target.is_none());
    }

    #[test]
    fn tab_strip_file_drop_hit_includes_bar_row_padding() {
        let bar = gpui::Bounds::new(
            gpui::point(px(40.0), px(8.0)),
            gpui::size(px(300.0), px(28.0)),
        );
        assert!(tab_strip_file_drop_hit_contains(
            bar,
            gpui::point(px(120.0), px(20.0))
        ));
        // Inside top/bottom tab-bar row padding (within 6px) still counts as over the strip.
        assert!(tab_strip_file_drop_hit_contains(
            bar,
            gpui::point(px(120.0), px(3.0))
        ));
        assert!(tab_strip_file_drop_hit_contains(
            bar,
            gpui::point(px(120.0), px(41.0))
        ));
        // Well below the tab bar (address bar / content area) does not.
        assert!(!tab_strip_file_drop_hit_contains(
            bar,
            gpui::point(px(120.0), px(48.0))
        ));
    }
}
