mod clipboard;
mod file_dialog;
mod input;
mod popups;
mod scrim;
mod window;

pub(crate) use clipboard::write_image_to_clipboard;
pub(crate) use file_dialog::{
    SavePageDialogStrings, open_path_in_os, show_file_in_os_folder,
    show_pick_folder_dialog_blocking, show_save_page_dialog_blocking,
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
    configure_drag_ghost_hwnd, configure_frameless_popup_menu_hwnd_hidden,
    configure_owned_floating_panel_hwnd, configure_owned_floating_panel_hwnd_hidden,
    configure_owned_modal_dialog_hwnd, focus_owned_modal_dialog_hwnd, hide_drag_ghost_hwnd,
    make_popup_hwnd_clickthrough, move_drag_ghost_hwnd, quiesce_removed_gpui_hwnd,
    remove_gpui_window_cleanly, resize_popup_hwnd, restore_interactive_popup_hwnd_raw,
    show_and_focus_owned_modal_dialog_hwnd, show_noactivate_popup_hwnd, sync_fullscreen_toast_hwnd,
    sync_popup_hwnd_rect, was_menu_recently_closed,
};
pub(crate) use scrim::{
    CUSTOMIZE_SCRIM_ALPHA, DimmingScrimInput, MODAL_SCRIM_ALPHA, ModalScrimGeometry,
    compute_customize_scrim_geometry, destroy_dimming_scrim_hwnd, ensure_dimming_scrim_hwnd,
    focus_owner_from_modal_popup_hwnd, prepare_modal_exit_hwnds, prepare_tab_modal_exit_hwnds,
    present_dimming_scrim_hwnd, present_dimming_scrim_hwnd_with_factor, query_modal_scrim_geometry,
    set_dimming_scrim_blocking, set_dimming_scrim_opacity_factor, sync_modal_overlay_hwnds,
};
#[cfg(test)]
pub(crate) use scrim::{
    compute_modal_scrim_geometry, fill_rounded_scrim_premultiplied_bgra,
    set_dimming_scrim_passthrough,
};
pub(crate) use window::{
    HighResTimerGuard, SavedWin32Placement, activate_browser_window,
    apply_anonymous_window_privacy, apply_background_test_window_fullscreen,
    apply_hidden_test_window_bounds, apply_window_z_order, bring_restarted_window_to_front,
    ensure_initial_window_maximized, ensure_initial_window_minimized,
    finalize_win32_fullscreen_transition, find_visible_dock_target_hwnd, flush_window_paint_now,
    get_window_client_origin_offset_px, get_window_outer_rect_px, hide_window_immediately_for_exit,
    is_hwnd_minimized, move_window_pos_no_resize, query_hwnd_minimized_state, raise_window_below,
    raw_window_hwnd_usize, request_system_window_move, restore_maximized_window_for_drag,
    set_window_cloaked, set_window_enabled, show_initial_window_at_z_order,
    show_window_in_background_test_mode, sort_hwnds_by_z_order, spawn_detached_restart,
    update_non_minimized_windows, window_controls_rect_contains_point,
};
#[cfg(target_os = "windows")]
pub(crate) use window::{
    ensure_window_controls_diag_hook, notify_windows_taskbar_fullscreen,
    update_window_controls_hit_rect,
};

pub(crate) fn is_background_test_mode() -> bool {
    matches!(
        std::env::var("VETRA_TEST_BACKGROUND").as_deref(),
        Ok("1" | "true" | "TRUE" | "yes")
    )
}

pub(crate) fn is_persist_window_test_mode() -> bool {
    matches!(
        std::env::var("VETRA_TEST_PERSIST_WINDOW").as_deref(),
        Ok("1" | "true" | "TRUE" | "yes")
    )
}

pub(crate) fn should_persist_window_bounds() -> bool {
    !is_background_test_mode() || is_persist_window_test_mode()
}
