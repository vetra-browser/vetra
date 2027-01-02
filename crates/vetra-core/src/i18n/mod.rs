mod en;
mod ru;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[default]
    English,
    Russian,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiStrings {
    pub new_tab: &'static str,
    pub address_placeholder: &'static str,
    pub menu_new_window: &'static str,
    pub menu_new_anonymous_window: &'static str,
    pub menu_open_file: &'static str,
    pub anonymous_window_title: &'static str,
    pub anonymous_new_tab_subtitle: &'static str,
    pub menu_history: &'static str,
    pub menu_settings: &'static str,
    pub menu_about: &'static str,
    pub menu_close_window: &'static str,
    pub menu_restart: &'static str,
    pub menu_exit: &'static str,
    pub settings_title: &'static str,
    pub settings_search_placeholder: &'static str,
    pub settings_search_empty: &'static str,
    pub settings_section_general: &'static str,
    pub settings_language_title: &'static str,
    pub settings_language_description: &'static str,
    pub settings_animations_title: &'static str,
    pub settings_animations_description: &'static str,
    pub settings_system_window_frame_title: &'static str,
    pub settings_system_window_frame_description: &'static str,
    pub settings_restart_required_message: &'static str,
    pub settings_restart_button: &'static str,
    pub settings_restore_tabs_title: &'static str,
    pub settings_restore_tabs_description: &'static str,
    pub settings_unload_bg_tabs_on_startup_title: &'static str,
    pub settings_unload_bg_tabs_on_startup_description: &'static str,
    pub settings_defer_bg_tab_media_title: &'static str,
    pub settings_defer_bg_tab_media_description: &'static str,
    pub settings_history_retention_title: &'static str,
    pub settings_history_retention_description: &'static str,
    pub settings_section_search: &'static str,
    pub settings_section_address_bar: &'static str,
    pub settings_address_bar_history_suggestions_title: &'static str,
    pub settings_address_bar_history_suggestions_description: &'static str,
    pub settings_address_bar_bookmark_suggestions_title: &'static str,
    pub settings_address_bar_bookmark_suggestions_description: &'static str,
    pub settings_address_bar_inline_autocomplete_title: &'static str,
    pub settings_address_bar_inline_autocomplete_description: &'static str,
    pub settings_address_bar_search_suggestions_title: &'static str,
    pub settings_address_bar_search_suggestions_description: &'static str,
    pub settings_address_bar_search_suggestions_anonymous_title: &'static str,
    pub settings_address_bar_search_suggestions_anonymous_description: &'static str,
    pub settings_address_bar_url_parts_group: &'static str,
    pub settings_url_part_mode_show: &'static str,
    pub settings_url_part_mode_dim: &'static str,
    pub settings_url_part_mode_hide: &'static str,
    pub settings_url_part_scheme_mode_hide: &'static str,
    pub settings_url_part_scheme_title: &'static str,
    pub settings_url_part_www_title: &'static str,
    pub settings_url_part_port_title: &'static str,
    pub settings_url_part_path_title: &'static str,
    pub settings_url_part_query_title: &'static str,
    pub settings_url_part_fragment_title: &'static str,
    pub settings_search_engine_title: &'static str,
    pub settings_search_engine_description: &'static str,
    pub settings_search_engine_default_badge: &'static str,
    pub settings_search_engine_set_default: &'static str,
    pub settings_search_engine_add: &'static str,
    pub settings_search_engine_new_title: &'static str,
    pub settings_search_engine_restore_defaults: &'static str,
    pub settings_search_engine_name_label: &'static str,
    pub settings_search_engine_name_placeholder: &'static str,
    pub settings_search_engine_keyword_label: &'static str,
    pub settings_search_engine_keyword_placeholder: &'static str,
    pub settings_search_engine_url_label: &'static str,
    pub settings_search_engine_url_placeholder: &'static str,
    pub settings_search_engine_url_hint: &'static str,
    pub settings_search_engine_save: &'static str,
    pub settings_search_engine_cancel: &'static str,
    pub settings_search_engine_delete: &'static str,
    pub settings_search_engine_delete_confirm_title: &'static str,
    pub settings_search_engine_err_empty_name: &'static str,
    pub settings_search_engine_err_empty_url: &'static str,
    pub settings_search_engine_err_invalid_url: &'static str,
    pub settings_search_engine_err_missing_placeholder: &'static str,
    pub settings_search_engine_err_keyword_spaces: &'static str,
    pub settings_find_in_page_group: &'static str,
    pub settings_find_bar_position_title: &'static str,
    pub settings_find_bar_position_description: &'static str,
    pub find_bar_position_top_left: &'static str,
    pub find_bar_position_top_center: &'static str,
    pub find_bar_position_top_right: &'static str,
    pub settings_find_toggle_on_shortcut_title: &'static str,
    pub settings_find_toggle_on_shortcut_description: &'static str,
    pub history_retention_never: &'static str,
    pub history_retention_1d: &'static str,
    pub history_retention_3d: &'static str,
    pub history_retention_1w: &'static str,
    pub history_retention_2w: &'static str,
    pub history_retention_1m: &'static str,
    pub history_retention_3m: &'static str,
    pub history_retention_6m: &'static str,
    pub history_retention_1y: &'static str,
    pub history_retention_forever: &'static str,
    pub history_retention_confirm_title: &'static str,
    pub history_retention_never_confirm_title: &'static str,
    pub history_retention_confirm_action: &'static str,
    pub settings_section_tabs: &'static str,
    pub settings_tabs_group_startup: &'static str,
    pub settings_tabs_group_background: &'static str,
    pub settings_tabs_group_closing: &'static str,
    pub settings_auto_load_unloaded_tabs_title: &'static str,
    pub settings_auto_load_unloaded_tabs_description: &'static str,
    pub settings_prefer_related_tab_on_close_title: &'static str,
    pub settings_prefer_related_tab_on_close_description: &'static str,
    pub settings_close_tab_activation_title: &'static str,
    pub settings_close_tab_activation_description: &'static str,
    pub close_tab_activation_right: &'static str,
    pub close_tab_activation_left: &'static str,
    pub close_tab_activation_recently_used: &'static str,
    pub settings_idle_unload_title: &'static str,
    pub settings_idle_unload_description: &'static str,
    pub idle_unload_never: &'static str,
    pub idle_unload_10m: &'static str,
    pub idle_unload_30m: &'static str,
    pub idle_unload_1h: &'static str,
    pub idle_unload_3h: &'static str,
    pub idle_unload_6h: &'static str,
    pub idle_unload_12h: &'static str,
    pub settings_tab_min_width_title: &'static str,
    pub settings_tab_min_width_auto: &'static str,
    pub settings_tab_min_width_fixed: &'static str,
    pub settings_tab_max_width_title: &'static str,
    pub settings_tab_audio_icon_position_title: &'static str,
    pub tab_audio_icon_left_of_close: &'static str,
    pub tab_audio_icon_right_of_site_icon: &'static str,
    pub settings_px_unit: &'static str,
    pub settings_section_shortcuts: &'static str,
    pub settings_shortcuts_description: &'static str,
    pub settings_shortcuts_reset_all: &'static str,
    pub settings_shortcuts_reset_action: &'static str,
    pub settings_shortcuts_group_tabs: &'static str,
    pub settings_shortcuts_group_pages: &'static str,
    pub settings_shortcuts_group_navigation: &'static str,
    pub settings_shortcuts_group_window: &'static str,
    pub settings_shortcuts_group_numbered_tabs: &'static str,
    pub settings_shortcuts_group_mouse: &'static str,
    pub gesture_link_middle_click_title: &'static str,
    pub gesture_link_shift_middle_click_title: &'static str,
    pub gesture_link_ctrl_click_title: &'static str,
    pub gesture_link_shift_click_title: &'static str,
    pub gesture_link_ctrl_shift_click_title: &'static str,
    pub link_open_background_tab: &'static str,
    pub link_open_foreground_tab: &'static str,
    pub link_open_new_window: &'static str,
    pub settings_alt_click_toggle_tab_load_title: &'static str,
    pub settings_alt_click_toggle_tab_load_description: &'static str,
    pub gesture_close_tab_title: &'static str,
    pub gesture_close_tab_badge: &'static str,
    pub gesture_tab_menu_title: &'static str,
    pub gesture_tab_menu_badge: &'static str,
    pub gesture_tab_drag_title: &'static str,
    pub gesture_tab_drag_badge: &'static str,
    pub gesture_nav_history_title: &'static str,
    pub gesture_nav_history_badge: &'static str,
    pub gesture_bar_double_click_title: &'static str,
    pub gesture_bar_double_click_badge: &'static str,
    pub gesture_bar_drag_move_title: &'static str,
    pub gesture_bar_drag_move_badge: &'static str,
    pub gesture_page_zoom_wheel_title: &'static str,
    pub gesture_page_zoom_wheel_badge: &'static str,
    pub gesture_tab_bar_wheel_title: &'static str,
    pub gesture_tab_bar_wheel_badge: &'static str,
    pub settings_shortcuts_group_builtin_keys: &'static str,
    pub builtin_key_escape_title: &'static str,
    pub builtin_key_escape_badge: &'static str,
    pub builtin_key_scroll_title: &'static str,
    pub builtin_key_scroll_badge: &'static str,
    pub settings_shortcut_not_set: &'static str,
    pub settings_shortcut_recording: &'static str,
    pub settings_shortcut_replace: &'static str,
    pub settings_shortcut_cancel: &'static str,
    pub shortcut_new_tab: &'static str,
    pub shortcut_new_tab_left: &'static str,
    pub shortcut_new_tab_right: &'static str,
    pub shortcut_close_tab: &'static str,
    pub shortcut_reopen_closed_tab: &'static str,
    pub shortcut_next_tab: &'static str,
    pub shortcut_previous_tab: &'static str,
    pub shortcut_move_tab_left: &'static str,
    pub shortcut_move_tab_right: &'static str,
    pub shortcut_move_tab_to_beginning: &'static str,
    pub shortcut_move_tab_to_end: &'static str,
    pub shortcut_move_tab_to_new_window: &'static str,
    pub shortcut_reload_tab: &'static str,
    pub shortcut_reload_tab_ignore_cache: &'static str,
    pub shortcut_go_back: &'static str,
    pub shortcut_go_forward: &'static str,
    pub shortcut_focus_address_bar: &'static str,
    pub shortcut_delete_address_suggestion: &'static str,
    pub shortcut_find_in_page: &'static str,
    pub shortcut_find_next: &'static str,
    pub shortcut_find_previous: &'static str,
    pub shortcut_zoom_in: &'static str,
    pub shortcut_zoom_out: &'static str,
    pub shortcut_reset_zoom: &'static str,
    pub shortcut_toggle_fullscreen: &'static str,
    pub shortcut_toggle_side_panels: &'static str,
    pub shortcut_toggle_left_side_panel: &'static str,
    pub shortcut_toggle_right_side_panel: &'static str,
    pub shortcut_open_history: &'static str,
    pub shortcut_open_settings: &'static str,
    pub shortcut_new_window: &'static str,
    pub shortcut_new_anonymous_window: &'static str,
    pub shortcut_close_window: &'static str,
    pub shortcut_restart_app: &'static str,
    pub shortcut_exit_app: &'static str,
    pub shortcut_mute_tab: &'static str,
    pub shortcut_pin_tab: &'static str,
    pub shortcut_duplicate_tab: &'static str,
    pub shortcut_copy_tab_address: &'static str,
    pub shortcut_unload_tab: &'static str,
    pub shortcut_unload_other_tabs: &'static str,
    pub shortcut_close_other_tabs: &'static str,
    pub shortcut_close_tabs_to_right: &'static str,
    pub shortcut_select_tab_1: &'static str,
    pub shortcut_select_tab_2: &'static str,
    pub shortcut_select_tab_3: &'static str,
    pub shortcut_select_tab_4: &'static str,
    pub shortcut_select_tab_5: &'static str,
    pub shortcut_select_tab_6: &'static str,
    pub shortcut_select_tab_7: &'static str,
    pub shortcut_select_tab_8: &'static str,
    pub shortcut_select_last_tab: &'static str,
    pub settings_file_label: &'static str,
    pub about_subtitle: &'static str,
    pub about_version_label: &'static str,
    pub about_author_label: &'static str,
    pub about_engine_label: &'static str,
    pub about_license_label: &'static str,
    pub about_profile_label: &'static str,
    pub about_credits_link: &'static str,
    pub credits_tab_title: &'static str,
    pub credits_title: &'static str,
    pub credits_subtitle: &'static str,
    pub credits_section_core: &'static str,
    pub credits_section_all_libraries: &'static str,
    pub credits_show_license: &'static str,
    pub credits_cef_source_prefix: &'static str,
    pub credits_cef_upstream_prefix: &'static str,
    pub credits_cef_license_link: &'static str,
    pub credits_chromium_credits_link: &'static str,
    pub credits_chromium_note: &'static str,
    pub credits_all_rust_crates_prefix: &'static str,
    pub credits_standard_licenses_title: &'static str,
    pub stub_viewport_hint: &'static str,
    pub fullscreen_exit_f11_prefix: &'static str,
    pub fullscreen_exit_esc_prefix: &'static str,
    pub fullscreen_exit_click_prefix: &'static str,
    pub fullscreen_exit_action: &'static str,
    pub fullscreen_exit_suffix: &'static str,
    pub tab_menu_mute: &'static str,
    pub tab_menu_pin: &'static str,
    pub tab_menu_unpin: &'static str,
    pub tab_menu_show_title: &'static str,
    pub tab_menu_hide_title: &'static str,
    pub tab_menu_new_tab_left: &'static str,
    pub tab_menu_new_tab_right: &'static str,
    pub tab_menu_new_tab_above: &'static str,
    pub tab_menu_new_tab_below: &'static str,
    pub tab_menu_reload: &'static str,
    pub toolbar_menu_reload_ignore_cache: &'static str,
    pub tab_menu_duplicate: &'static str,
    pub tab_menu_copy_url: &'static str,
    pub tab_menu_move: &'static str,
    pub tab_menu_move_left: &'static str,
    pub tab_menu_move_right: &'static str,
    pub tab_menu_move_up: &'static str,
    pub tab_menu_move_down: &'static str,
    pub tab_menu_move_to_beginning: &'static str,
    pub tab_menu_move_to_end: &'static str,
    pub tab_menu_move_to_new_window: &'static str,
    pub tab_menu_unload: &'static str,
    pub tab_menu_unload_others: &'static str,
    pub tab_menu_close: &'static str,
    pub tab_menu_close_others: &'static str,
    pub tab_menu_close_right: &'static str,
    pub tab_menu_close_below: &'static str,
    pub tab_menu_reopen_closed: &'static str,
    pub unloaded_tab_description: &'static str,
    pub unloaded_tab_load_button: &'static str,
    pub nav_menu_empty: &'static str,
    pub nav_menu_hide_when_empty: &'static str,
    pub menu_customize_toolbar: &'static str,
    pub menu_done_customizing: &'static str,
    pub menu_zoom: &'static str,
    pub menu_find_in_page: &'static str,
    pub find_bar_placeholder: &'static str,
    pub find_bar_prev_tooltip: &'static str,
    pub find_bar_next_tooltip: &'static str,
    pub find_bar_close_tooltip: &'static str,
    pub menu_remove_toolbar_item: &'static str,
    pub toolbar_customize_title: &'static str,
    pub toolbar_customize_hint: &'static str,
    pub toolbar_customize_drop_hint: &'static str,
    pub toolbar_customize_reset: &'static str,
    pub toolbar_customize_reset_confirm_title: &'static str,
    pub toolbar_customize_reset_confirm_message: &'static str,
    pub toolbar_customize_reset_confirm_action: &'static str,
    pub toolbar_customize_cancel: &'static str,
    pub toolbar_customize_done: &'static str,
    pub toolbar_customize_menu_icon_label: &'static str,
    pub toolbar_customize_menu_logo_color: &'static str,
    pub toolbar_customize_menu_logo_chevron: &'static str,
    pub toolbar_item_tab_strip: &'static str,
    pub toolbar_item_back: &'static str,
    pub toolbar_item_forward: &'static str,
    pub toolbar_item_reload: &'static str,
    pub toolbar_item_address_bar: &'static str,
    pub toolbar_item_history: &'static str,
    pub toolbar_item_menu: &'static str,
    pub toolbar_item_window_controls: &'static str,
    pub toolbar_item_separator: &'static str,
    pub toolbar_item_spacer: &'static str,
    pub toolbar_item_flexible_spacer: &'static str,
    pub toolbar_item_repeatable_badge: &'static str,
    pub toolbar_new_panel: &'static str,
    pub toolbar_panel_auto_hide: &'static str,
    pub toolbar_panel_full_height: &'static str,
    pub toolbar_panel_move_up: &'static str,
    pub toolbar_panel_move_down: &'static str,
    pub toolbar_panel_move_left: &'static str,
    pub toolbar_panel_move_right: &'static str,
    pub toolbar_panel_move_to_bottom: &'static str,
    pub toolbar_panel_move_to_top: &'static str,
    pub toolbar_panel_move_to_left: &'static str,
    pub toolbar_panel_move_to_right: &'static str,
    pub toolbar_customize_undo: &'static str,
    pub toolbar_customize_redo: &'static str,
    pub history_title: &'static str,
    pub history_today: &'static str,
    pub history_yesterday: &'static str,
    pub history_months: [&'static str; 12],
    pub history_search_placeholder: &'static str,
    pub history_empty: &'static str,
    pub history_search_empty: &'static str,
    pub history_disabled_notice: &'static str,
    pub history_open_settings_link: &'static str,
    pub history_clear_button: &'static str,
    pub history_clear_range_hour: &'static str,
    pub history_clear_range_today: &'static str,
    pub history_clear_range_7d: &'static str,
    pub history_clear_range_all: &'static str,
    pub history_clear_confirm_title: &'static str,
    pub history_clear_confirm_action: &'static str,
    pub history_delete_selected: &'static str,
    pub history_delete_confirm_title: &'static str,
    pub history_clear_selection: &'static str,
    pub history_show_more: &'static str,
    pub close_confirm_title: &'static str,
    pub close_confirm_message: &'static str,
    pub close_confirm_close_window: &'static str,
    pub close_confirm_exit_browser: &'static str,
    pub close_confirm_cancel: &'static str,
    pub before_unload_leave_title: &'static str,
    pub before_unload_reload_title: &'static str,
    pub before_unload_message: &'static str,
    pub before_unload_leave: &'static str,
    pub before_unload_reload: &'static str,
    pub page_menu_back: &'static str,
    pub page_menu_forward: &'static str,
    pub page_menu_reload: &'static str,
    pub page_menu_stop: &'static str,
    pub page_menu_save_as: &'static str,
    pub page_menu_print: &'static str,
    pub page_menu_copy_page_url: &'static str,
    pub page_menu_view_source: &'static str,
    pub page_menu_inspect: &'static str,
    pub save_page_dialog_title: &'static str,
    pub save_page_filter_mhtml: &'static str,
    pub save_page_filter_html: &'static str,
    pub save_page_filter_pdf: &'static str,
    pub open_file_dialog_title: &'static str,
    pub open_file_filter_all: &'static str,
    pub page_menu_open_link: &'static str,
    pub page_menu_open_link_new_tab: &'static str,
    pub page_menu_open_link_bg_tab: &'static str,
    pub page_menu_open_link_new_window: &'static str,
    pub page_menu_open_link_anon_window: &'static str,
    pub page_menu_copy_link_url: &'static str,
    pub page_menu_copy_link_text: &'static str,
    pub page_menu_save_link_as: &'static str,
    pub page_menu_undo: &'static str,
    pub page_menu_redo: &'static str,
    pub page_menu_cut: &'static str,
    pub page_menu_copy: &'static str,
    pub page_menu_paste: &'static str,
    pub page_menu_paste_plain: &'static str,
    pub page_menu_delete: &'static str,
    pub page_menu_select_all: &'static str,
    pub page_menu_copy_link_to_text: &'static str,
    pub page_menu_no_spelling_suggestions: &'static str,
    pub page_menu_add_to_dictionary: &'static str,
    pub page_menu_open_image_new_tab: &'static str,
    pub page_menu_save_image_as: &'static str,
    pub page_menu_copy_image: &'static str,
    pub page_menu_copy_image_url: &'static str,
    pub page_menu_media_play: &'static str,
    pub page_menu_media_pause: &'static str,
    pub page_menu_media_mute: &'static str,
    pub page_menu_media_unmute: &'static str,
    pub page_menu_media_loop: &'static str,
    pub page_menu_media_controls: &'static str,
    pub page_menu_media_pip: &'static str,
    pub page_menu_copy_video_frame: &'static str,
    pub page_menu_save_video_frame_as: &'static str,
    pub page_menu_open_video_new_tab: &'static str,
    pub page_menu_save_video_as: &'static str,
    pub page_menu_copy_video_url: &'static str,
    pub page_menu_open_audio_new_tab: &'static str,
    pub page_menu_save_audio_as: &'static str,
    pub page_menu_copy_audio_url: &'static str,
    pub page_menu_this_frame: &'static str,
    pub page_menu_reload_frame: &'static str,
    pub page_menu_open_frame_new_tab: &'static str,
    pub page_menu_copy_frame_url: &'static str,
    pub page_menu_view_frame_source: &'static str,
    pub settings_section_sites: &'static str,
    pub sites_permissions_heading: &'static str,
    pub sites_permissions_empty: &'static str,
    pub sites_permissions_clear_all: &'static str,
    pub sites_permissions_clear_confirm_title: &'static str,
    pub sites_permissions_clear_confirm_message: &'static str,
    pub sites_permissions_remove_site: &'static str,
    pub sites_permissions_anonymous_notice: &'static str,
    pub sites_default_permissions_heading: &'static str,
    pub sites_default_permissions_hint: &'static str,
    pub sites_default_zoom_title: &'static str,
    pub sites_default_zoom_description: &'static str,
    pub sites_page_zoom_label: &'static str,
    pub permission_decision_ask: &'static str,
    pub sites_permissions_add_site: &'static str,
    pub sites_permissions_add_placeholder: &'static str,
    pub sites_permissions_add_confirm: &'static str,
    pub sites_permissions_add_invalid: &'static str,
    pub sites_permissions_reset_defaults: &'static str,
    pub sites_permissions_all_for_site: &'static str,
    pub sites_permissions_default_prefix: &'static str,
    pub sites_group_devices: &'static str,
    pub sites_group_media: &'static str,
    pub sites_group_network: &'static str,
    pub sites_group_content: &'static str,
    pub permission_decision_ask_reset: &'static str,
    pub permission_decision_allow: &'static str,
    pub permission_decision_block: &'static str,
    pub permission_prompt_wants_access: &'static str,
    pub permission_prompt_anonymous_hint: &'static str,
    pub permission_prompt_allow: &'static str,
    pub permission_prompt_block: &'static str,
    pub permission_geolocation: &'static str,
    pub permission_camera: &'static str,
    pub permission_microphone: &'static str,
    pub permission_notifications: &'static str,
    pub permission_clipboard: &'static str,
    pub permission_screen_capture: &'static str,
    pub permission_bluetooth: &'static str,
    pub permission_usb: &'static str,
    pub permission_serial: &'static str,
    pub permission_hid: &'static str,
    pub permission_midi: &'static str,
    pub permission_file_system_access: &'static str,
    pub permission_sound: &'static str,
    pub permission_autoplay: &'static str,
    pub permission_popups: &'static str,
    pub permission_automatic_downloads: &'static str,
    pub permission_auto_picture_in_picture: &'static str,
    pub permission_automatic_fullscreen: &'static str,
    pub permission_window_management: &'static str,
    pub permission_protected_media: &'static str,
    pub permission_cookies: &'static str,
    pub permission_storage_access: &'static str,
    pub permission_insecure_content: &'static str,
    pub permission_local_network: &'static str,
    pub permission_loopback_network: &'static str,
    pub permission_background_sync: &'static str,
    pub permission_payment_handler: &'static str,
    pub permission_third_party_sign_in: &'static str,
    pub permission_auto_verify: &'static str,
    pub permission_images: &'static str,
    pub permission_javascript: &'static str,
    pub permission_javascript_optimizer: &'static str,
    pub permission_local_fonts: &'static str,
    pub permission_sensors: &'static str,
    pub permission_idle_detection: &'static str,
    pub permission_pointer_lock: &'static str,
    pub permission_keyboard_lock: &'static str,
    pub permission_captured_surface_control: &'static str,
    pub permission_vr_session: &'static str,
    pub permission_ar_session: &'static str,
    pub popup_blocked_badge: &'static str,
    pub popup_blocked_open_hint: &'static str,
    pub popup_blocked_blank_hint: &'static str,
    pub popup_blocked_always_allow: &'static str,
    pub popup_blocked_continue_blocking: &'static str,
    pub popup_blocked_manage: &'static str,
    pub js_dialog_page_says: &'static str,
    pub js_dialog_ok: &'static str,
    pub js_dialog_suppress_additional: &'static str,
    pub menu_downloads: &'static str,
    pub toolbar_item_downloads: &'static str,
    pub shortcut_open_file: &'static str,
    pub shortcut_open_downloads: &'static str,
    pub widget_popover_hide_downloads_when_empty: &'static str,
    pub widget_popover_new_tab_show_label: &'static str,
    pub downloads_title: &'static str,
    pub downloads_popup_all: &'static str,
    pub downloads_popup_empty: &'static str,
    pub downloads_clear_finished: &'static str,
    pub downloads_open_folder: &'static str,
    pub downloads_search_placeholder: &'static str,
    pub downloads_filter_all: &'static str,
    pub downloads_filter_active: &'static str,
    pub downloads_filter_completed: &'static str,
    pub downloads_empty_title: &'static str,
    pub downloads_empty_filtered: &'static str,
    pub downloads_anonymous_banner: &'static str,
    pub downloads_action_open: &'static str,
    pub downloads_action_show_in_folder: &'static str,
    pub downloads_action_pause: &'static str,
    pub downloads_action_resume: &'static str,
    pub downloads_action_cancel: &'static str,
    pub downloads_action_retry: &'static str,
    pub downloads_action_copy_link: &'static str,
    pub downloads_action_remove: &'static str,
    pub downloads_status_in_progress: &'static str,
    pub downloads_status_paused: &'static str,
    pub downloads_status_completed: &'static str,
    pub downloads_status_canceled: &'static str,
    pub downloads_status_interrupted: &'static str,
    pub downloads_status_missing_file: &'static str,
    pub settings_downloads_header: &'static str,
    pub settings_downloads_folder: &'static str,
    pub settings_downloads_folder_desc: &'static str,
    pub settings_downloads_folder_choose: &'static str,
    pub settings_downloads_folder_reset: &'static str,
    pub settings_downloads_ask_where_to_save: &'static str,
    pub settings_downloads_ask_where_to_save_desc: &'static str,
    pub unit_b: &'static str,
    pub unit_kb: &'static str,
    pub unit_mb: &'static str,
    pub unit_gb: &'static str,
    pub unit_per_sec_suffix: &'static str,
    pub unit_sec_short: &'static str,
    pub unit_min_short: &'static str,
    pub unit_hour_short: &'static str,
    pub tooltip_add_shortcut: &'static str,
    pub tooltip_add_gesture: &'static str,
    pub tooltip_remove: &'static str,
    pub tooltip_close: &'static str,
    pub tooltip_clear: &'static str,
    pub tooltip_stop_loading: &'static str,
    pub tooltip_window_minimize: &'static str,
    pub tooltip_window_maximize: &'static str,
    pub tooltip_window_restore: &'static str,
    pub tooltip_scroll_tabs_left: &'static str,
    pub tooltip_scroll_tabs_right: &'static str,
    pub site_info_tooltip: &'static str,
    pub site_info_not_secure_badge: &'static str,
    pub site_info_conn_secure_title: &'static str,
    pub site_info_conn_secure_desc: &'static str,
    pub site_info_conn_insecure_title: &'static str,
    pub site_info_conn_insecure_desc: &'static str,
    pub site_info_conn_mixed_title: &'static str,
    pub site_info_conn_mixed_desc: &'static str,
    pub site_info_conn_cert_error_title: &'static str,
    pub site_info_conn_cert_error_desc: &'static str,
    pub site_info_internal_title: &'static str,
    pub site_info_internal_desc: &'static str,
    pub site_info_local_file_title: &'static str,
    pub site_info_local_file_desc: &'static str,
    pub site_info_cert_row_valid: &'static str,
    pub site_info_cert_row_invalid: &'static str,
    pub site_info_cert_valid: &'static str,
    pub site_info_cert_err_common_name: &'static str,
    pub site_info_cert_err_date: &'static str,
    pub site_info_cert_err_authority: &'static str,
    pub site_info_cert_err_revoked: &'static str,
    pub site_info_cert_err_weak: &'static str,
    pub site_info_cert_err_invalid: &'static str,
    pub site_info_permissions_heading: &'static str,
    pub site_info_permissions_empty: &'static str,
    pub site_info_site_settings_btn: &'static str,
    pub site_info_cookies_title: &'static str,
    pub site_info_cookies_loading: &'static str,
    pub site_info_cookies_clear: &'static str,
    pub site_info_cookies_cleared: &'static str,
    pub site_info_reload_hint: &'static str,
    pub site_info_reload_btn: &'static str,
    pub site_info_reset_permission_tooltip: &'static str,
    pub cert_modal_title: &'static str,
    pub cert_modal_subject_section: &'static str,
    pub cert_modal_issuer_section: &'static str,
    pub cert_modal_validity_section: &'static str,
    pub cert_modal_details_section: &'static str,
    pub cert_modal_common_name: &'static str,
    pub cert_modal_organization: &'static str,
    pub cert_modal_valid_from: &'static str,
    pub cert_modal_valid_to: &'static str,
    pub cert_modal_protocol: &'static str,
    pub cert_modal_serial: &'static str,
    pub cert_modal_sha256: &'static str,
    pub cert_modal_copy: &'static str,
    pub cert_modal_copied: &'static str,
    pub cert_modal_close: &'static str,
    pub cert_modal_not_specified: &'static str,
    pub menu_bookmarks: &'static str,
    pub shortcut_open_bookmarks: &'static str,
    pub shortcut_bookmark_page: &'static str,
    pub bookmarks_title: &'static str,
    pub bookmarks_root_folder: &'static str,
    pub bookmarks_search_placeholder: &'static str,
    pub bookmarks_search_results: &'static str,
    pub bookmarks_add_bookmark: &'static str,
    pub bookmarks_new_folder: &'static str,
    pub bookmarks_edit_bookmark: &'static str,
    pub bookmarks_edit_folder: &'static str,
    pub bookmarks_field_name: &'static str,
    pub bookmarks_field_url: &'static str,
    pub bookmarks_field_folder: &'static str,
    pub bookmarks_field_name_placeholder: &'static str,
    pub bookmarks_field_url_placeholder: &'static str,
    pub bookmarks_field_folder_name_placeholder: &'static str,
    pub bookmarks_add_button: &'static str,
    pub bookmarks_save_button: &'static str,
    pub bookmarks_create_button: &'static str,
    pub bookmarks_cancel_button: &'static str,
    pub bookmarks_delete_button: &'static str,
    pub bookmarks_error_empty_url: &'static str,
    pub bookmarks_error_empty_folder_name: &'static str,
    pub bookmarks_tooltip_add: &'static str,
    pub bookmarks_tooltip_edit: &'static str,
    pub bookmarks_tooltip_edit_item: &'static str,
    pub bookmarks_tooltip_copy_url: &'static str,
    pub bookmarks_tooltip_copied: &'static str,
    pub bookmarks_tooltip_delete_item: &'static str,
    pub bookmarks_tooltip_new_subfolder: &'static str,
    pub bookmarks_empty_folder: &'static str,
    pub bookmarks_empty_folder_hint: &'static str,
    pub bookmarks_empty_search: &'static str,
    pub bookmarks_delete_folder_confirm_title: &'static str,
    pub bookmarks_delete_folder_confirm_button: &'static str,
    pub toolbar_item_bookmarks_bar: &'static str,
    pub menu_bookmarks_bar: &'static str,
    pub shortcut_toggle_bookmarks_bar: &'static str,
    pub bookmarks_bar_empty_hint: &'static str,
    pub bookmarks_bar_empty_folder: &'static str,
    pub bookmarks_bar_overflow_tooltip: &'static str,
    pub bookmarks_bar_widget_folder: &'static str,
    pub bookmarks_bar_widget_display: &'static str,
    pub bookmarks_bar_display_icon_and_title: &'static str,
    pub bookmarks_bar_display_icon_only: &'static str,
    pub bookmarks_bar_hide_when_empty: &'static str,
    pub bookmarks_bar_menu_open_new_tab: &'static str,
    pub bookmarks_bar_menu_open_bg_tab: &'static str,
    pub bookmarks_bar_menu_open_new_window: &'static str,
    pub bookmarks_bar_menu_open_anonymous: &'static str,
    pub bookmarks_bar_menu_open_all: &'static str,
    pub bookmarks_bar_menu_edit: &'static str,
    pub bookmarks_bar_menu_rename: &'static str,
    pub bookmarks_bar_menu_copy_url: &'static str,
    pub bookmarks_bar_menu_delete: &'static str,
    pub bookmarks_bar_menu_delete_folder: &'static str,
    pub bookmarks_bar_menu_add_page: &'static str,
    pub bookmarks_bar_menu_add_folder: &'static str,
    pub bookmarks_bar_menu_open_manager: &'static str,
    pub bookmarks_bar_menu_hide_bar: &'static str,
    pub menu_extensions: &'static str,
    pub toolbar_item_extensions: &'static str,
    pub extensions_title: &'static str,
    pub extensions_subtitle: &'static str,
    pub extensions_search_placeholder: &'static str,
    pub extensions_load_unpacked: &'static str,
    pub extensions_install_crx: &'static str,
    pub extensions_open_web_store: &'static str,
    pub extensions_empty_title: &'static str,
    pub extensions_empty_hint: &'static str,
    pub extensions_empty_search: &'static str,
    pub extensions_bridge_unavailable_title: &'static str,
    pub extensions_bridge_unavailable_hint: &'static str,
    pub extensions_badge_unpacked: &'static str,
    pub extensions_badge_terminated: &'static str,
    pub extensions_action_reload: &'static str,
    pub extensions_action_options: &'static str,
    pub extensions_action_remove: &'static str,
    pub extensions_incognito_label: &'static str,
    pub extensions_remove_confirm_title: &'static str,
    pub extensions_remove_confirm_button: &'static str,
    pub extensions_popup_heading: &'static str,
    pub extensions_popup_empty: &'static str,
    pub extensions_popup_manage: &'static str,
    pub extensions_popup_pin: &'static str,
    pub extensions_popup_unpin: &'static str,
    pub extensions_tooltip: &'static str,
}

fn truncate_confirm_label(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = trimmed.chars().take(keep).collect();
    out.push('…');
    out
}

impl Language {
    pub const ALL: &'static [Self] = &[Self::English, Self::Russian];

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Russian => "ru",
        }
    }

    #[must_use]
    pub const fn autonym(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Russian => "Русский",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'').trim();
        if trimmed.is_empty() {
            return None;
        }
        match trimmed.to_lowercase().as_str() {
            "en" | "en-us" | "en_us" | "en-gb" | "en_gb" | "english" => Some(Self::English),
            "ru" | "ru-ru" | "ru_ru" | "russian" | "русский" => Some(Self::Russian),
            _ => None,
        }
    }

    #[must_use]
    pub const fn strings(self) -> &'static UiStrings {
        match self {
            Self::English => &en::EN_STRINGS,
            Self::Russian => &ru::RU_STRINGS,
        }
    }

    #[must_use]
    pub fn format_history_date(self, day: u8, month: u8, year: i32, same_year: bool) -> String {
        let m_idx = usize::from(month.clamp(1, 12) - 1);
        let month_name = self.strings().history_months[m_idx];
        match self {
            Self::English => {
                if same_year {
                    format!("{month_name} {day}")
                } else {
                    format!("{month_name} {day}, {year}")
                }
            }
            Self::Russian => {
                if same_year {
                    format!("{day} {month_name}")
                } else {
                    format!("{day} {month_name} {year}")
                }
            }
        }
    }

    #[must_use]
    pub fn format_shortcut_conflict(self, shortcut_display: &str, action_title: &str) -> String {
        match self {
            Self::English => {
                format!("\"{shortcut_display}\" is already assigned to \"{action_title}\"")
            }
            Self::Russian => {
                format!("«{shortcut_display}» уже назначено на «{action_title}»")
            }
        }
    }

    #[must_use]
    pub fn format_fullscreen_key_prefix(self, key_display: Option<&str>) -> String {
        let s = self.strings();
        match key_display {
            Some(key) => match self {
                Self::English => format!("Press {key} or "),
                Self::Russian => format!("Нажмите {key} или "),
            },
            None => s.fullscreen_exit_click_prefix.to_string(),
        }
    }

    #[must_use]
    pub fn format_history_selected_count(self, count: usize) -> String {
        match self {
            Self::English => format!("Selected: {count}"),
            Self::Russian => format!("Выбрано: {count}"),
        }
    }

    #[must_use]
    pub fn format_window_with_tabs(self, count: usize) -> String {
        match self {
            Self::English => {
                if count == 1 {
                    "Window with 1 tab".to_string()
                } else {
                    format!("Window with {count} tabs")
                }
            }
            Self::Russian => {
                let prep = if (100..200).contains(&count) {
                    "со"
                } else {
                    "с"
                };
                let noun = if count % 10 == 1 && count % 100 != 11 {
                    "вкладкой"
                } else {
                    "вкладками"
                };
                format!("Окно {prep} {count} {noun}")
            }
        }
    }

    #[must_use]
    pub fn format_history_entries_count(self, count: usize) -> String {
        match self {
            Self::English => {
                if count == 1 {
                    "1 item".to_string()
                } else {
                    format!("{count} items")
                }
            }
            Self::Russian => {
                let noun = russian_entry_noun(count);
                format!("{count} {noun}")
            }
        }
    }

    #[must_use]
    pub fn format_history_show_more(self, remaining: usize) -> String {
        match self {
            Self::English => format!("Show more ({remaining} left)"),
            Self::Russian => format!("Показать ещё (осталось {remaining})"),
        }
    }

    #[must_use]
    pub fn format_js_dialog_host_title(self, host: &str) -> String {
        match self {
            Self::English => format!("{host} says"),
            Self::Russian => format!("{host} сообщает"),
        }
    }

    #[must_use]
    pub fn format_page_menu_search_web(self, engine: crate::SearchEngine, snippet: &str) -> String {
        match self {
            Self::English => {
                format!(
                    "Search {} for \"{snippet}\"",
                    engine.display_name(Self::English)
                )
            }
            Self::Russian => format!("Найти «{snippet}» в {}", engine.locative_name_ru()),
        }
    }

    #[must_use]
    pub fn format_page_menu_search_web_entry(
        self,
        entry: &crate::SearchEngineEntry,
        snippet: &str,
    ) -> String {
        match self {
            Self::English => format!("Search {} for \"{snippet}\"", entry.display_name(self)),
            Self::Russian => {
                let display = entry.display_name(self);
                let locative = if display == "Яндекс" {
                    "Яндексе"
                } else {
                    display
                };
                format!("Найти «{snippet}» в {locative}")
            }
        }
    }

    #[must_use]
    pub fn format_search_engine_duplicate_keyword(
        self,
        keyword: &str,
        conflicting_name: &str,
    ) -> String {
        match self {
            Self::English => {
                format!("Keyword \"{keyword}\" is already used by {conflicting_name}")
            }
            Self::Russian => {
                format!("Короткое слово «{keyword}» уже занято ({conflicting_name})")
            }
        }
    }

    #[must_use]
    pub fn format_search_engine_delete_confirm_message(
        self,
        engine_name: &str,
        fallback_default_name: Option<&str>,
    ) -> String {
        const MAX_NAME_CHARS: usize = 36;
        let name = truncate_confirm_label(engine_name, MAX_NAME_CHARS);
        match (self, fallback_default_name) {
            (Self::English, None) => {
                format!("\"{name}\" will be removed from your search engines.")
            }
            (Self::English, Some(next_default)) => {
                let next = truncate_confirm_label(next_default, MAX_NAME_CHARS);
                format!(
                    "\"{name}\" will be removed, and \"{next}\" will become your default search engine."
                )
            }
            (Self::Russian, None) => {
                format!("Поисковик «{name}» будет удалён из списка.")
            }
            (Self::Russian, Some(next_default)) => {
                let next = truncate_confirm_label(next_default, MAX_NAME_CHARS);
                format!("Поисковик «{name}» будет удалён, а по умолчанию станет «{next}».")
            }
        }
    }

    #[must_use]
    pub fn format_page_menu_go_to_url(self, snippet: &str) -> String {
        match self {
            Self::English => format!("Go to {snippet}"),
            Self::Russian => format!("Перейти по адресу {snippet}"),
        }
    }

    #[must_use]
    pub fn format_history_clear_confirm_message(self, range_label: &str, count: usize) -> String {
        match self {
            Self::English => {
                let noun = if count == 1 { "entry" } else { "entries" };
                format!("{count} {noun} from \"{range_label}\" will be permanently removed.")
            }
            Self::Russian => {
                let phrase = russian_will_be_deleted_phrase(count);
                format!("За период «{range_label}» {phrase}.")
            }
        }
    }

    #[must_use]
    pub fn format_history_delete_selected_confirm_message(self, count: usize) -> String {
        match self {
            Self::English => {
                let noun = if count == 1 { "entry" } else { "entries" };
                format!("{count} selected {noun} will be permanently removed.")
            }
            Self::Russian => {
                let phrase = russian_will_be_deleted_phrase(count);
                format!("Из истории посещений {phrase}.")
            }
        }
    }

    #[must_use]
    pub fn format_bookmark_folder_summary(
        self,
        bookmarks_count: usize,
        folders_count: usize,
    ) -> String {
        match self {
            Self::English => match (bookmarks_count, folders_count) {
                (0, 0) => "Empty".to_string(),
                (b, 0) => format!("{b} {}", if b == 1 { "bookmark" } else { "bookmarks" }),
                (0, f) => format!("{f} {}", if f == 1 { "folder" } else { "folders" }),
                (b, f) => format!(
                    "{f} {}, {b} {}",
                    if f == 1 { "folder" } else { "folders" },
                    if b == 1 { "bookmark" } else { "bookmarks" }
                ),
            },
            Self::Russian => {
                let folder_noun = |n: usize| match (n % 10, n % 100) {
                    (1, p) if p != 11 => "папка",
                    (2..=4, p) if !(12..=14).contains(&p) => "папки",
                    _ => "папок",
                };
                let bm_noun = |n: usize| match (n % 10, n % 100) {
                    (1, p) if p != 11 => "закладка",
                    (2..=4, p) if !(12..=14).contains(&p) => "закладки",
                    _ => "закладок",
                };
                match (bookmarks_count, folders_count) {
                    (0, 0) => "Пусто".to_string(),
                    (b, 0) => format!("{b} {}", bm_noun(b)),
                    (0, f) => format!("{f} {}", folder_noun(f)),
                    (b, f) => format!("{f} {}, {b} {}", folder_noun(f), bm_noun(b)),
                }
            }
        }
    }

    #[must_use]
    pub fn format_bookmark_folder_delete_confirm_message(
        self,
        folder_name: &str,
        bookmarks_count: usize,
        folders_count: usize,
    ) -> String {
        const MAX_NAME_CHARS: usize = 36;
        let name = truncate_confirm_label(folder_name, MAX_NAME_CHARS);
        let summary = self.format_bookmark_folder_summary(bookmarks_count, folders_count);
        match self {
            Self::English => {
                format!(
                    "Folder \"{name}\" and everything inside ({summary}) will be permanently removed."
                )
            }
            Self::Russian => {
                format!(
                    "Папка «{name}» и всё её содержимое ({summary}) будут удалены безвозвратно."
                )
            }
        }
    }

    #[must_use]
    pub fn format_history_retention_confirm_message(self, is_never: bool, count: usize) -> String {
        match self {
            Self::English => {
                let noun = if count == 1 { "entry" } else { "entries" };
                if is_never {
                    format!(
                        "New visits won't be recorded, and {count} existing {noun} will be deleted."
                    )
                } else {
                    format!("{count} older {noun} outside the new limit will be deleted.")
                }
            }
            Self::Russian => {
                let phrase = russian_will_be_deleted_phrase(count);
                if is_never {
                    format!("Новые посещения перестанут записываться, а из журнала {phrase}.")
                } else {
                    format!("Старше выбранного срока {phrase}.")
                }
            }
        }
    }
}

fn russian_entry_noun(count: usize) -> &'static str {
    let rem100 = count % 100;
    let rem10 = count % 10;
    if (11..=14).contains(&rem100) {
        "записей"
    } else if rem10 == 1 {
        "запись"
    } else if (2..=4).contains(&rem10) {
        "записи"
    } else {
        "записей"
    }
}

fn russian_will_be_deleted_phrase(count: usize) -> String {
    let rem100 = count % 100;
    let rem10 = count % 10;
    let verb = if rem10 == 1 && rem100 != 11 {
        "будет удалена"
    } else {
        "будет удалено"
    };
    let noun = russian_entry_noun(count);
    format!("{verb} {count} {noun}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn format_window_with_tabs_pluralizes_english_and_russian() {
        assert_eq!(
            Language::English.format_window_with_tabs(1),
            "Window with 1 tab"
        );
        assert_eq!(
            Language::English.format_window_with_tabs(2),
            "Window with 2 tabs"
        );
        assert_eq!(
            Language::English.format_window_with_tabs(5),
            "Window with 5 tabs"
        );
        assert_eq!(
            Language::English.format_window_with_tabs(65),
            "Window with 65 tabs"
        );

        assert_eq!(
            Language::Russian.format_window_with_tabs(1),
            "Окно с 1 вкладкой"
        );
        assert_eq!(
            Language::Russian.format_window_with_tabs(2),
            "Окно с 2 вкладками"
        );
        assert_eq!(
            Language::Russian.format_window_with_tabs(4),
            "Окно с 4 вкладками"
        );
        assert_eq!(
            Language::Russian.format_window_with_tabs(5),
            "Окно с 5 вкладками"
        );
        assert_eq!(
            Language::Russian.format_window_with_tabs(11),
            "Окно с 11 вкладками"
        );
        assert_eq!(
            Language::Russian.format_window_with_tabs(21),
            "Окно с 21 вкладкой"
        );
        assert_eq!(
            Language::Russian.format_window_with_tabs(22),
            "Окно с 22 вкладками"
        );
        assert_eq!(
            Language::Russian.format_window_with_tabs(65),
            "Окно с 65 вкладками"
        );
        assert_eq!(
            Language::Russian.format_window_with_tabs(100),
            "Окно со 100 вкладками"
        );
    }
    use super::Language;

    #[test]
    fn defaults_to_english() {
        assert_eq!(Language::default(), Language::English);
        assert_eq!(Language::English.code(), "en");
        assert_eq!(Language::Russian.code(), "ru");
        assert_eq!(Language::English.autonym(), "English");
        assert_eq!(Language::Russian.autonym(), "Русский");
    }

    #[test]
    fn parses_codes_locales_and_names_case_insensitively() {
        for raw in ["en", "EN", "en-US", "en_us", "en-GB", "english", " \"en\" "] {
            assert_eq!(
                Language::parse(raw),
                Some(Language::English),
                "failed on {raw:?}"
            );
        }
        for raw in ["ru", "RU", "ru-RU", "ru_ru", "russian", "Русский", " 'ru' "] {
            assert_eq!(
                Language::parse(raw),
                Some(Language::Russian),
                "failed on {raw:?}"
            );
        }
        for invalid in ["", "   ", "de", "fr-FR", "123"] {
            assert_eq!(
                Language::parse(invalid),
                None,
                "unexpected match for {invalid:?}"
            );
        }
    }

    fn assert_no_cyrillic(fields: &[&str]) {
        for &field in fields {
            assert_ne!(field, "");
            assert!(
                !field
                    .chars()
                    .any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)),
                "unexpected Cyrillic in English string: {field:?}"
            );
        }
    }

    #[test]
    fn english_chrome_and_settings_strings_contain_no_cyrillic() {
        let s = Language::English.strings();
        assert_no_cyrillic(&[
            s.new_tab,
            s.address_placeholder,
            s.menu_new_window,
            s.menu_new_anonymous_window,
            s.menu_open_file,
            s.open_file_dialog_title,
            s.open_file_filter_all,
            s.shortcut_open_file,
            s.anonymous_window_title,
            s.anonymous_new_tab_subtitle,
            s.menu_history,
            s.menu_settings,
            s.menu_about,
            s.menu_close_window,
            s.menu_restart,
            s.menu_exit,
            s.menu_customize_toolbar,
            s.menu_done_customizing,
            s.toolbar_customize_hint,
            s.toolbar_customize_reset,
            s.toolbar_customize_reset_confirm_title,
            s.toolbar_customize_reset_confirm_message,
            s.toolbar_customize_reset_confirm_action,
            s.toolbar_customize_cancel,
            s.toolbar_customize_done,
            s.settings_title,
            s.settings_section_general,
            s.settings_language_title,
            s.settings_language_description,
            s.settings_animations_title,
            s.settings_animations_description,
            s.settings_system_window_frame_title,
            s.settings_system_window_frame_description,
            s.settings_restart_required_message,
            s.settings_restart_button,
            s.settings_restore_tabs_title,
            s.settings_restore_tabs_description,
            s.settings_section_tabs,
            s.settings_tab_min_width_title,
            s.settings_tab_min_width_auto,
            s.settings_tab_min_width_fixed,
            s.settings_tab_max_width_title,
            s.settings_tab_audio_icon_position_title,
            s.tab_audio_icon_left_of_close,
            s.tab_audio_icon_right_of_site_icon,
            s.settings_px_unit,
            s.settings_section_shortcuts,
            s.settings_shortcuts_description,
            s.settings_shortcuts_reset_all,
            s.settings_shortcuts_reset_action,
            s.settings_shortcuts_group_tabs,
            s.settings_shortcuts_group_navigation,
            s.settings_shortcuts_group_numbered_tabs,
            s.settings_shortcut_not_set,
            s.settings_shortcut_recording,
            s.settings_shortcut_replace,
            s.settings_shortcut_cancel,
            s.fullscreen_exit_click_prefix,
            s.settings_file_label,
            s.about_subtitle,
            s.about_version_label,
            s.about_author_label,
            s.about_engine_label,
            s.about_license_label,
            s.about_profile_label,
            s.about_credits_link,
            s.credits_tab_title,
            s.credits_title,
            s.credits_subtitle,
            s.credits_section_core,
            s.credits_section_all_libraries,
            s.credits_show_license,
            s.credits_cef_source_prefix,
            s.credits_cef_upstream_prefix,
            s.credits_cef_license_link,
            s.credits_chromium_credits_link,
            s.credits_chromium_note,
            s.credits_all_rust_crates_prefix,
            s.credits_standard_licenses_title,
            s.stub_viewport_hint,
            s.fullscreen_exit_f11_prefix,
            s.fullscreen_exit_esc_prefix,
            s.fullscreen_exit_action,
            s.fullscreen_exit_suffix,
        ]);
        assert_no_cyrillic(&s.history_months);
    }

    #[test]
    fn english_shortcuts_and_tab_menu_strings_contain_no_cyrillic() {
        let s = Language::English.strings();
        assert_no_cyrillic(&[
            s.shortcut_new_tab,
            s.shortcut_new_tab_left,
            s.shortcut_new_tab_right,
            s.shortcut_close_tab,
            s.shortcut_reopen_closed_tab,
            s.shortcut_next_tab,
            s.shortcut_previous_tab,
            s.shortcut_move_tab_left,
            s.shortcut_move_tab_right,
            s.shortcut_move_tab_to_beginning,
            s.shortcut_move_tab_to_end,
            s.shortcut_move_tab_to_new_window,
            s.shortcut_reload_tab,
            s.shortcut_reload_tab_ignore_cache,
            s.shortcut_go_back,
            s.shortcut_go_forward,
            s.shortcut_focus_address_bar,
            s.shortcut_delete_address_suggestion,
            s.shortcut_toggle_fullscreen,
            s.shortcut_toggle_side_panels,
            s.shortcut_toggle_left_side_panel,
            s.shortcut_toggle_right_side_panel,
            s.shortcut_open_settings,
            s.shortcut_new_window,
            s.shortcut_new_anonymous_window,
            s.shortcut_close_window,
            s.shortcut_restart_app,
            s.shortcut_exit_app,
            s.shortcut_mute_tab,
            s.shortcut_pin_tab,
            s.shortcut_duplicate_tab,
            s.shortcut_copy_tab_address,
            s.shortcut_unload_tab,
            s.shortcut_unload_other_tabs,
            s.shortcut_close_other_tabs,
            s.shortcut_close_tabs_to_right,
            s.shortcut_select_tab_1,
            s.shortcut_select_tab_2,
            s.shortcut_select_tab_3,
            s.shortcut_select_tab_4,
            s.shortcut_select_tab_5,
            s.shortcut_select_tab_6,
            s.shortcut_select_tab_7,
            s.shortcut_select_tab_8,
            s.shortcut_select_last_tab,
            s.settings_auto_load_unloaded_tabs_title,
            s.settings_tabs_group_startup,
            s.settings_tabs_group_background,
            s.settings_tabs_group_closing,
            s.settings_auto_load_unloaded_tabs_description,
            s.settings_prefer_related_tab_on_close_title,
            s.settings_prefer_related_tab_on_close_description,
            s.settings_close_tab_activation_title,
            s.settings_close_tab_activation_description,
            s.close_tab_activation_right,
            s.close_tab_activation_left,
            s.close_tab_activation_recently_used,
            s.settings_idle_unload_title,
            s.settings_idle_unload_description,
            s.idle_unload_never,
            s.idle_unload_10m,
            s.idle_unload_30m,
            s.idle_unload_1h,
            s.idle_unload_3h,
            s.idle_unload_6h,
            s.idle_unload_12h,
            s.settings_unload_bg_tabs_on_startup_title,
            s.settings_unload_bg_tabs_on_startup_description,
            s.tab_menu_pin,
            s.tab_menu_unpin,
            s.tab_menu_show_title,
            s.tab_menu_hide_title,
        ]);
    }

    #[test]
    fn english_gesture_and_builtin_key_strings_contain_no_cyrillic() {
        let s = Language::English.strings();
        assert_no_cyrillic(&[
            s.settings_shortcuts_group_mouse,
            s.gesture_link_middle_click_title,
            s.gesture_link_shift_middle_click_title,
            s.gesture_link_ctrl_click_title,
            s.gesture_link_shift_click_title,
            s.gesture_link_ctrl_shift_click_title,
            s.link_open_background_tab,
            s.link_open_foreground_tab,
            s.link_open_new_window,
            s.settings_alt_click_toggle_tab_load_title,
            s.settings_alt_click_toggle_tab_load_description,
            s.gesture_close_tab_title,
            s.gesture_close_tab_badge,
            s.gesture_tab_menu_title,
            s.gesture_tab_menu_badge,
            s.gesture_tab_drag_title,
            s.gesture_tab_drag_badge,
            s.gesture_nav_history_title,
            s.gesture_nav_history_badge,
            s.gesture_bar_double_click_title,
            s.gesture_bar_double_click_badge,
            s.gesture_bar_drag_move_title,
            s.gesture_bar_drag_move_badge,
            s.gesture_tab_bar_wheel_title,
            s.gesture_tab_bar_wheel_badge,
            s.settings_shortcuts_group_builtin_keys,
            s.builtin_key_escape_title,
            s.builtin_key_escape_badge,
            s.builtin_key_scroll_title,
            s.builtin_key_scroll_badge,
        ]);
    }

    #[test]
    fn english_search_and_history_strings_contain_no_cyrillic() {
        let s = Language::English.strings();
        assert_no_cyrillic(&[
            s.settings_history_retention_title,
            s.settings_history_retention_description,
            s.settings_section_search,
            s.settings_section_address_bar,
            s.settings_address_bar_history_suggestions_title,
            s.settings_address_bar_history_suggestions_description,
            s.settings_address_bar_bookmark_suggestions_title,
            s.settings_address_bar_bookmark_suggestions_description,
            s.settings_address_bar_inline_autocomplete_title,
            s.settings_address_bar_inline_autocomplete_description,
            s.settings_address_bar_search_suggestions_title,
            s.settings_address_bar_search_suggestions_description,
            s.settings_address_bar_search_suggestions_anonymous_title,
            s.settings_address_bar_search_suggestions_anonymous_description,
            s.settings_address_bar_url_parts_group,
            s.settings_url_part_mode_show,
            s.settings_url_part_mode_dim,
            s.settings_url_part_mode_hide,
            s.settings_url_part_scheme_mode_hide,
            s.settings_url_part_scheme_title,
            s.settings_url_part_www_title,
            s.settings_url_part_port_title,
            s.settings_url_part_path_title,
            s.settings_url_part_query_title,
            s.settings_url_part_fragment_title,
            s.settings_search_engine_title,
            s.settings_search_engine_description,
            s.settings_search_engine_default_badge,
            s.settings_search_engine_set_default,
            s.settings_search_engine_add,
            s.settings_search_engine_new_title,
            s.settings_search_engine_restore_defaults,
            s.settings_search_engine_name_label,
            s.settings_search_engine_name_placeholder,
            s.settings_search_engine_keyword_label,
            s.settings_search_engine_keyword_placeholder,
            s.settings_search_engine_url_label,
            s.settings_search_engine_url_placeholder,
            s.settings_search_engine_url_hint,
            s.settings_search_engine_save,
            s.settings_search_engine_cancel,
            s.settings_search_engine_delete,
            s.settings_search_engine_delete_confirm_title,
            s.settings_search_engine_err_empty_name,
            s.settings_search_engine_err_empty_url,
            s.settings_search_engine_err_invalid_url,
            s.settings_search_engine_err_missing_placeholder,
            s.settings_search_engine_err_keyword_spaces,
            s.history_retention_never,
            s.history_retention_1d,
            s.history_retention_3d,
            s.history_retention_1w,
            s.history_retention_2w,
            s.history_retention_1m,
            s.history_retention_3m,
            s.history_retention_6m,
            s.history_retention_1y,
            s.history_retention_forever,
            s.history_retention_confirm_title,
            s.history_retention_never_confirm_title,
            s.history_retention_confirm_action,
            s.shortcut_open_history,
            s.toolbar_item_history,
            s.history_title,
            s.history_today,
            s.history_yesterday,
            s.history_search_placeholder,
            s.history_empty,
            s.history_search_empty,
            s.history_disabled_notice,
            s.history_open_settings_link,
            s.history_clear_button,
            s.history_clear_range_hour,
            s.history_clear_range_today,
            s.history_clear_range_7d,
            s.history_clear_range_all,
            s.history_clear_confirm_title,
            s.history_clear_confirm_action,
            s.history_delete_selected,
            s.history_delete_confirm_title,
            s.history_clear_selection,
            s.history_show_more,
        ]);
    }

    #[test]
    fn english_page_menu_and_zoom_strings_contain_no_cyrillic() {
        let s = Language::English.strings();
        assert_no_cyrillic(&[
            s.tab_menu_new_tab_right,
            s.tab_menu_new_tab_above,
            s.tab_menu_new_tab_below,
            s.tab_menu_reload,
            s.toolbar_menu_reload_ignore_cache,
            s.tab_menu_duplicate,
            s.tab_menu_copy_url,
            s.tab_menu_move,
            s.tab_menu_move_left,
            s.tab_menu_move_right,
            s.tab_menu_move_up,
            s.tab_menu_move_down,
            s.tab_menu_move_to_beginning,
            s.tab_menu_move_to_end,
            s.tab_menu_move_to_new_window,
            s.tab_menu_unload,
            s.tab_menu_unload_others,
            s.tab_menu_close,
            s.tab_menu_close_others,
            s.tab_menu_close_right,
            s.tab_menu_close_below,
            s.tab_menu_reopen_closed,
            s.unloaded_tab_description,
            s.unloaded_tab_load_button,
            s.page_menu_back,
            s.page_menu_forward,
            s.page_menu_reload,
            s.page_menu_stop,
            s.page_menu_save_as,
            s.page_menu_print,
            s.page_menu_copy_page_url,
            s.page_menu_view_source,
            s.page_menu_inspect,
            s.save_page_dialog_title,
            s.save_page_filter_mhtml,
            s.save_page_filter_html,
            s.save_page_filter_pdf,
            s.page_menu_open_link,
            s.page_menu_open_link_new_tab,
            s.page_menu_open_link_bg_tab,
            s.page_menu_open_link_new_window,
            s.page_menu_open_link_anon_window,
            s.page_menu_copy_link_url,
            s.page_menu_copy_link_text,
            s.page_menu_save_link_as,
            s.page_menu_undo,
            s.page_menu_redo,
            s.page_menu_cut,
            s.page_menu_copy,
            s.page_menu_paste,
            s.page_menu_paste_plain,
            s.page_menu_delete,
            s.page_menu_select_all,
            s.page_menu_copy_link_to_text,
            s.page_menu_no_spelling_suggestions,
            s.page_menu_add_to_dictionary,
            s.page_menu_open_image_new_tab,
            s.page_menu_save_image_as,
            s.page_menu_copy_image,
            s.page_menu_copy_image_url,
            s.page_menu_media_play,
            s.page_menu_media_pause,
            s.page_menu_media_mute,
            s.page_menu_media_unmute,
            s.page_menu_media_loop,
            s.page_menu_media_controls,
            s.page_menu_media_pip,
            s.page_menu_copy_video_frame,
            s.page_menu_save_video_frame_as,
            s.page_menu_open_video_new_tab,
            s.page_menu_save_video_as,
            s.page_menu_copy_video_url,
            s.page_menu_open_audio_new_tab,
            s.page_menu_save_audio_as,
            s.page_menu_copy_audio_url,
            s.page_menu_this_frame,
            s.page_menu_reload_frame,
            s.page_menu_open_frame_new_tab,
            s.page_menu_copy_frame_url,
            s.page_menu_view_frame_source,
            s.shortcut_find_in_page,
            s.shortcut_find_next,
            s.shortcut_find_previous,
            s.shortcut_zoom_in,
            s.shortcut_zoom_out,
            s.shortcut_reset_zoom,
            s.menu_zoom,
            s.menu_find_in_page,
            s.find_bar_placeholder,
            s.find_bar_prev_tooltip,
            s.find_bar_next_tooltip,
            s.find_bar_close_tooltip,
            s.sites_default_zoom_title,
            s.sites_default_zoom_description,
            s.sites_page_zoom_label,
        ]);
    }

    #[test]
    fn fullscreen_exit_toast_phrases_compose_cleanly_in_all_languages() {
        let en = Language::English.strings();
        assert_eq!(
            format!(
                "{}{}{}",
                en.fullscreen_exit_esc_prefix, en.fullscreen_exit_action, en.fullscreen_exit_suffix
            ),
            "Press Esc or Exit to leave full screen"
        );
        assert_eq!(
            format!(
                "{}{}{}",
                en.fullscreen_exit_f11_prefix, en.fullscreen_exit_action, en.fullscreen_exit_suffix
            ),
            "Press F11 or Exit to leave full screen"
        );

        let ru = Language::Russian.strings();
        assert_eq!(
            format!(
                "{}{}{}",
                ru.fullscreen_exit_esc_prefix, ru.fullscreen_exit_action, ru.fullscreen_exit_suffix
            ),
            "Нажмите Esc или Выйти, чтобы покинуть полноэкранный режим"
        );
        assert_eq!(
            format!(
                "{}{}{}",
                ru.fullscreen_exit_f11_prefix, ru.fullscreen_exit_action, ru.fullscreen_exit_suffix
            ),
            "Нажмите F11 или Выйти, чтобы покинуть полноэкранный режим"
        );
    }

    #[test]
    fn main_menu_exit_labels_match_languages() {
        assert_eq!(Language::English.strings().menu_new_window, "New window");
        assert_eq!(Language::Russian.strings().menu_new_window, "Новое окно");
        assert_eq!(
            Language::English.strings().menu_close_window,
            "Close window"
        );
        assert_eq!(
            Language::Russian.strings().menu_close_window,
            "Закрыть окно"
        );
        assert_eq!(Language::English.strings().menu_restart, "Restart");
        assert_eq!(Language::Russian.strings().menu_restart, "Перезапустить");
        assert_eq!(Language::English.strings().menu_exit, "Exit");
        assert_eq!(Language::Russian.strings().menu_exit, "Выйти");
    }

    #[test]
    fn history_delete_selected_confirmation_pluralizes_cleanly_in_both_languages() {
        assert_eq!(
            Language::English.strings().history_delete_confirm_title,
            "Delete from browsing history?"
        );
        assert_eq!(
            Language::Russian.strings().history_delete_confirm_title,
            "Удалить из истории посещений?"
        );
        assert_eq!(
            Language::English.format_history_delete_selected_confirm_message(1),
            "1 selected entry will be permanently removed."
        );
        assert_eq!(
            Language::English.format_history_delete_selected_confirm_message(3),
            "3 selected entries will be permanently removed."
        );
        assert_eq!(
            Language::Russian.format_history_delete_selected_confirm_message(1),
            "Из истории посещений будет удалена 1 запись."
        );
        assert_eq!(
            Language::Russian.format_history_delete_selected_confirm_message(3),
            "Из истории посещений будет удалено 3 записи."
        );
        assert_eq!(
            Language::Russian.format_history_delete_selected_confirm_message(11),
            "Из истории посещений будет удалено 11 записей."
        );
        assert_eq!(
            Language::Russian.format_history_delete_selected_confirm_message(21),
            "Из истории посещений будет удалена 21 запись."
        );
    }

    #[test]
    fn startup_background_tabs_labels_use_dont_load_phrasing() {
        let en = Language::English.strings();
        let ru = Language::Russian.strings();
        assert_eq!(
            en.settings_unload_bg_tabs_on_startup_title,
            "Don't load background tabs on startup"
        );
        assert_eq!(
            en.settings_unload_bg_tabs_on_startup_description,
            "Only active tabs load immediately, and all other tabs are restored unloaded"
        );
        assert!(
            !en.settings_unload_bg_tabs_on_startup_description
                .contains(';')
        );
        assert_eq!(
            ru.settings_unload_bg_tabs_on_startup_title,
            "Не загружать фоновые вкладки при запуске"
        );
        assert_eq!(
            ru.settings_unload_bg_tabs_on_startup_description,
            "Сразу загружаются только активные вкладки, а остальные восстанавливаются выгруженными"
        );
    }

    #[test]
    fn search_engine_delete_confirmation_formats_regular_default_and_long_names() {
        assert_eq!(
            Language::English
                .strings()
                .settings_search_engine_delete_confirm_title,
            "Delete search engine?"
        );
        assert_eq!(
            Language::Russian
                .strings()
                .settings_search_engine_delete_confirm_title,
            "Удалить поисковик?"
        );
        assert_eq!(
            Language::English.format_search_engine_delete_confirm_message("Bing", None),
            "\"Bing\" will be removed from your search engines."
        );
        assert_eq!(
            Language::Russian.format_search_engine_delete_confirm_message("Bing", None),
            "Поисковик «Bing» будет удалён из списка."
        );
        assert_eq!(
            Language::English
                .format_search_engine_delete_confirm_message("Google", Some("DuckDuckGo")),
            "\"Google\" will be removed, and \"DuckDuckGo\" will become your default search engine."
        );
        assert_eq!(
            Language::Russian.format_search_engine_delete_confirm_message("Яндекс", Some("Google")),
            "Поисковик «Яндекс» будет удалён, а по умолчанию станет «Google»."
        );

        let very_long = "А".repeat(60);
        let msg = Language::Russian.format_search_engine_delete_confirm_message(&very_long, None);
        assert!(
            msg.contains('…') && msg.chars().count() < 80,
            "overlong custom names must truncate cleanly so modal description fits DialogShell: {msg}"
        );
    }
}
