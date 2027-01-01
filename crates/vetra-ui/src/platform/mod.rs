mod clipboard;
mod file_dialog;
mod input;
mod popups;
mod scrim;
mod time;
mod window;

pub(crate) use clipboard::write_image_to_clipboard;
pub(crate) use file_dialog::{
    OpenFileDialogStrings, SavePageDialogStrings, open_path_in_os, show_file_in_os_folder,
    show_open_files_dialog_blocking, show_pick_folder_dialog_blocking,
    show_save_page_dialog_blocking,
};

pub(crate) use input::{
    ClientCursorPoll, any_mouse_button_down, capture_cursor_screen_pos, client_point_to_screen_px,
    escape_key_down, is_point_inside_hwnd_rect, left_mouse_button_down, middle_mouse_button_down,
    poll_client_cursor_logical, screen_point_to_client_logical,
};
#[cfg(all(test, target_os = "windows"))]
pub(crate) use popups::ensure_noactivate_popup_hwnd;
pub(crate) use popups::{
    align_popup_hwnd_origin_for_anchor, align_popup_hwnd_origin_for_cursor,
    configure_drag_ghost_hwnd, configure_edge_hints_overlay_hwnd,
    configure_frameless_popup_menu_hwnd_hidden, configure_owned_floating_panel_hwnd,
    configure_owned_floating_panel_hwnd_hidden, configure_owned_modal_dialog_hwnd,
    focus_owned_modal_dialog_hwnd, hide_drag_ghost_hwnd, is_app_foreground_on_current_thread,
    is_hwnd_active_or_foreground, make_popup_hwnd_clickthrough, move_drag_ghost_hwnd,
    quiesce_removed_gpui_hwnd, remove_gpui_window_cleanly, remove_gpui_window_handle_cleanly,
    resize_popup_hwnd, restore_interactive_popup_hwnd_raw, show_and_focus_owned_modal_dialog_hwnd,
    show_noactivate_popup_hwnd, show_owned_tab_modal_dialog_hwnd, sync_fullscreen_toast_hwnd,
    sync_popup_hwnd_rect, was_menu_recently_closed,
};
pub(crate) use scrim::{
    CUSTOMIZE_SCRIM_ALPHA, DimmingScrimInput, MODAL_SCRIM_ALPHA, ModalScrimGeometry,
    StagedCustomizeOverlaySync, clear_staged_customize_overlay_sync,
    compute_customize_scrim_geometry, compute_customize_scrim_geometry_4_edges,
    destroy_dimming_scrim_hwnd, ensure_dimming_scrim_hwnd, flush_staged_customize_overlay_syncs,
    focus_owner_from_modal_popup_hwnd, prepare_modal_exit_hwnds, prepare_tab_modal_exit_hwnds,
    present_dimming_scrim_hwnd_below, query_modal_scrim_geometry, set_dimming_scrim_blocking,
    set_dimming_scrim_focus_target, set_dimming_scrim_opacity_factor,
    set_dimming_scrim_passthrough, stage_customize_overlay_sync, sync_modal_overlay_hwnds,
};
#[cfg(test)]
pub(crate) use scrim::{
    compute_modal_scrim_geometry, fill_rounded_scrim_premultiplied_bgra,
    present_dimming_scrim_hwnd, present_dimming_scrim_hwnd_with_factor,
};
pub(crate) use time::local_utc_offset_minutes_for_unix_ms;
#[cfg(all(test, target_os = "windows"))]
pub(crate) use window::hit_test_window_controls_from_client_rect;
#[cfg(test)]
pub(crate) use window::window_controls_rect_contains_point;
pub(crate) use window::{
    HighResTimerGuard, SavedWin32Placement, activate_browser_window,
    apply_anonymous_window_privacy, apply_background_test_window_fullscreen,
    apply_hidden_test_window_bounds, apply_window_z_order, bring_restarted_window_to_front,
    ensure_initial_window_maximized, ensure_initial_window_minimized,
    ensure_window_controls_diag_hook, finalize_win32_fullscreen_transition,
    find_visible_dock_target_hwnd, flush_window_paint_now, get_window_client_origin_offset_px,
    get_window_outer_rect_px, hide_window_immediately_for_exit, is_cursor_over_window,
    is_hwnd_minimized, is_window_top_normal_window, move_window_pos_no_resize,
    notify_windows_taskbar_fullscreen, query_hwnd_client_logical_size, query_hwnd_minimized_state,
    raise_window_below, raise_window_to_top_noactivate, raw_window_hwnd_usize,
    request_system_window_move, restore_maximized_window_for_drag, set_side_panel_resizing,
    set_window_cloaked, set_window_enabled, show_initial_window_at_z_order,
    show_window_in_background_test_mode, sort_hwnds_by_z_order, spawn_detached_restart,
    toggle_window_maximized, update_non_minimized_windows, update_window_controls_hit_rect,
};

pub(crate) fn is_background_test_mode() -> bool {
    vetra_core::is_env_flag_enabled("VETRA_TEST_BACKGROUND")
}

pub(crate) fn is_persist_window_test_mode() -> bool {
    vetra_core::is_env_flag_enabled("VETRA_TEST_PERSIST_WINDOW")
}

pub(crate) fn should_persist_window_bounds() -> bool {
    !is_background_test_mode() || is_persist_window_test_mode()
}
