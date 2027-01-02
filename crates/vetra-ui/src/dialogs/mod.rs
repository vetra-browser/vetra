mod address_suggestions;
mod blocked_popups;
mod bookmark_popup;
mod bookmarks_bar_menu;
mod certificate_modal;
mod customize;
mod downloads_popup;
mod edge_hints;
mod extension_action_popup;
mod extensions_popup;
mod find_bar;
mod js_dialog;
mod menus;
mod modal;
mod page_menu;
mod page_zoom;
mod permission_prompt;
mod popup_motion;
mod site_info;
mod toast;
mod tooltip;
mod widget_popover;

#[cfg(test)]
mod headless_tests;

pub use address_suggestions::{
    ADDRESS_SUGGESTIONS_GAP_BELOW_BAR_PX, ADDRESS_SUGGESTIONS_MIN_WIDTH_PX,
    ADDRESS_SUGGESTIONS_SLIDE_OFFSET_PX, AddressSuggestionKind, AddressSuggestionRow,
    AddressSuggestionsPopupView, address_suggestions_popup_height,
};
pub use blocked_popups::{
    BLOCKED_POPUPS_GAP_BELOW_BAR_PX, BLOCKED_POPUPS_SLIDE_OFFSET_PX, BLOCKED_POPUPS_WIDTH_PX,
    BlockedPopupsPopupView, blocked_popups_popup_height,
};
#[cfg(test)]
pub use bookmark_popup::bookmark_popup_base_height;
pub use bookmark_popup::{
    BOOKMARK_POPUP_GAP_BELOW_BAR_PX, BOOKMARK_POPUP_SLIDE_OFFSET_PX, BOOKMARK_POPUP_WIDTH_PX,
    BookmarkPopupCallbacks, BookmarkPopupCreateFolderHandler, BookmarkPopupOpenProps,
    BookmarkPopupSavePayload, BookmarkPopupView, bookmark_popup_base_height_for,
};
pub use bookmarks_bar_menu::{
    BOOKMARKS_BAR_MENU_GAP_PX, BOOKMARKS_BAR_MENU_LEADING_ICON_OFFSET_X_PX,
    BOOKMARKS_BAR_MENU_MAX_HEIGHT_PX, BookmarksBarContextAction, BookmarksBarContextActionHandler,
    BookmarksBarContextMenuProps, BookmarksBarContextMenuView, BookmarksBarContextTarget,
    BookmarksBarMenuEntry, BookmarksBarMenuEvent, BookmarksBarMenuEventHandler,
    BookmarksBarMenuProps, BookmarksBarMenuView, compute_bookmarks_bar_context_menu_height,
    compute_bookmarks_bar_menu_height, measure_bookmarks_bar_context_menu_width,
    measure_bookmarks_bar_menu_width,
};
pub use certificate_modal::{CERT_MODAL_HEIGHT_PX, CERT_MODAL_WIDTH_PX, CertificateModalView};

#[cfg(test)]
pub use customize::{CUSTOMIZE_TOOLBAR_PALETTE_WIDTH, compute_customize_palette_height};
pub use customize::{
    CustomizePaletteLayout, CustomizeToolbarBarView, MenuButtonIconConfig, ToolbarDragGhostView,
    compute_customize_palette_layout, toolbar_drag_ghost_size, toolbar_drag_ghost_size_for,
};
pub(crate) use customize::{
    render_menu_button_content, render_static_menu_button_content, toolbar_item_icon,
};
pub use downloads_popup::{
    DOWNLOADS_POPUP_GAP_BELOW_BAR_PX, DOWNLOADS_POPUP_SLIDE_OFFSET_PX, DOWNLOADS_POPUP_WIDTH_PX,
    DownloadsPopupCallbacks, DownloadsPopupView, downloads_popup_height, format_download_subtitle,
};
pub use edge_hints::{EmptyEdgeHintSnapshot, EmptyEdgeHintsOverlayView};
pub use extension_action_popup::{
    EXTENSION_ACTION_POPUP_GAP_BELOW_BAR_PX, EXTENSION_ACTION_POPUP_HEIGHT_PX,
    EXTENSION_ACTION_POPUP_SLIDE_OFFSET_PX, EXTENSION_ACTION_POPUP_WIDTH_PX,
    ExtensionActionPopupView,
};
pub use extensions_popup::{
    EXTENSIONS_POPUP_GAP_BELOW_BAR_PX, EXTENSIONS_POPUP_SLIDE_OFFSET_PX, EXTENSIONS_POPUP_WIDTH_PX,
    ExtensionsPopupCallbacks, ExtensionsPopupView, argb_to_hsla, extensions_popup_height,
};
pub use find_bar::{
    FIND_BAR_HEIGHT_PX, FIND_BAR_LEFT_MARGIN_PX, FIND_BAR_RIGHT_MARGIN_PX,
    FIND_BAR_SLIDE_OFFSET_PX, FIND_BAR_TOP_MARGIN_PX, FIND_BAR_WIDTH_PX, FindBarCallbacks,
    FindBarMatchState, FindBarOpenProps, FindBarPopupView, FindBarShortcutHints,
    FindBarTabSnapshot, FindBarTooltipHover,
};
pub use js_dialog::{
    JsDialogActivatedHandler, JsDialogDraft, JsDialogHostCallbacks, JsDialogResponseHandler,
    JsDialogShortcutHandler, JsDialogView, JsDialogWindowCloseHandler,
    resolve_js_dialog_metrics_for_window,
};
#[cfg(test)]
pub use menus::MENU_POPUP_HEIGHT;
pub use menus::{
    MENU_POPUP_SLIDE_OFFSET_PX, MenuPopupCallbacks, MenuPopupHints, MenuPopupProps, MenuPopupView,
    MenuZoomState, NavHistoryDirection, NavHistoryMenuAction, NavHistoryMenuEntry,
    NavHistoryMenuView, SubmenuEntry, SubmenuItemSpec, SubmenuPopupView, TabContextAction,
    TabContextMenuFlags, TabContextMenuView, TabMoveWindowTarget, TabSubmenuEvent,
    ToolbarContextMenuKind, ToolbarContextMenuView, ToolbarPanelMenuSpec, ToolbarReloadActionSpec,
    clamp_context_menu_origin, clamp_submenu_origin, compute_nav_history_menu_height,
    main_menu_popup_height, measure_main_menu_width, measure_nav_history_menu_width,
    measure_submenu_popup_width, measure_tab_context_menu_width,
    measure_toolbar_context_menu_width, resolve_tab_context_menu_flags,
    resolve_tab_context_menu_hints, resolve_tab_move_submenu_hints, submenu_popup_height,
    tab_context_menu_height, tab_context_menu_move_row_top_y, toolbar_context_menu_height,
};
#[cfg(test)]
pub(crate) use menus::{TAB_CONTEXT_MENU_WIDTH, collect_submenu_measurement_rows};
pub use modal::{
    CLOSE_CONFIRM_DIALOG_HEIGHT, CLOSE_CONFIRM_DIALOG_WIDTH, CloseConfirmDialogView,
    ModalConfirmActionSpec, ModalConfirmPlacement, ModalConfirmSpec, ModalOverlayDriver,
    compute_modal_confirm_layout,
};
#[cfg(test)]
pub use modal::{ModalConfirmKeyOutcome, resolve_modal_confirm_key};
pub use page_menu::{
    PageContextMenuView, PageSubmenuEvent, measure_page_context_menu_width,
    page_context_menu_submenu_row_top_y, resolve_page_context_menu_box_size,
    resolve_page_menu_shortcut_hints,
};
pub use page_zoom::{
    PAGE_ZOOM_GAP_BELOW_BAR_PX, PAGE_ZOOM_POPUP_WIDTH_PX, PAGE_ZOOM_SLIDE_OFFSET_PX,
    PageZoomPopupView, page_zoom_icon_glyph, page_zoom_popup_height,
};
pub use permission_prompt::{
    PERMISSION_PROMPT_GAP_BELOW_BAR_PX, PERMISSION_PROMPT_SLIDE_OFFSET_PX,
    PERMISSION_PROMPT_WIDTH_PX, PermissionPromptPopupView, permission_icon_glyph,
    permission_prompt_height,
};
pub use site_info::{
    SITE_INFO_GAP_BELOW_BAR_PX, SITE_INFO_POPUP_WIDTH_PX, SITE_INFO_SLIDE_OFFSET_PX,
    SiteInfoActionHandler, SiteInfoPopupCallbacks, SiteInfoPopupData, SiteInfoPopupView,
    SiteInfoResetPermHandler, SiteInfoTogglePermHandler, site_info_popup_height,
};
pub use toast::{
    FULLSCREEN_TOAST_HEIGHT, FullscreenToastView, fullscreen_toast_copy,
    measure_fullscreen_toast_width,
};
pub use tooltip::{
    CHROME_TOOLTIP_GAP_BELOW_ANCHOR_PX, CHROME_TOOLTIP_HEIGHT_PX, ChromeTooltipPopupView,
    measure_chrome_tooltip_width,
};
pub use widget_popover::{
    ToolbarWidgetPopoverCallbacks, ToolbarWidgetPopoverView, ToolbarWidgetSettingsState,
    WIDGET_POPOVER_GAP_BELOW_ITEM_PX, toolbar_widget_popover_height, toolbar_widget_popover_width,
};

#[cfg(test)]
mod tests {
    use super::customize::{MenuIconSwapState, MenuPrimaryVisual, menu_button_shows_chevron};
    use super::{MENU_POPUP_HEIGHT, ModalConfirmKeyOutcome, resolve_modal_confirm_key};
    use crate::widgets::menu_popup_height;

    #[test]
    fn main_menu_popup_height_accounts_for_fourteen_items_and_four_dividers() {
        assert_eq!(MENU_POPUP_HEIGHT, menu_popup_height(14, 4));
    }

    #[test]
    fn main_menu_assigns_distinct_leading_icons_to_every_row_and_reserves_zoom_gutter() {
        use super::menus::{
            MAIN_MENU_HAS_LEADING_ICONS, MainMenuActionRow, build_main_menu_item,
            compute_main_menu_zoom_row_width, main_menu_zoom_icon,
        };
        use crate::widgets::{
            IconGlyph, MENU_ITEM_GAP_PX, MENU_ITEM_HORIZONTAL_PADDING_PX,
            MENU_ITEM_LEADING_SLOT_PX, MENU_POPUP_BORDER_PX, MENU_POPUP_PADDING_PX, UiPalette,
            menu_should_reserve_leading_slot,
        };
        use std::collections::HashSet;

        const {
            assert!(
                MAIN_MENU_HAS_LEADING_ICONS,
                "measure_main_menu_width must reserve the leading icon gutter"
            );
        }
        assert_eq!(
            main_menu_zoom_icon(),
            IconGlyph::ZoomIn,
            "Zoom row must display a leading zoom-in icon distinct from Find in page"
        );

        let palette = UiPalette::dark();
        let default_items: Vec<_> = MainMenuActionRow::ALL
            .into_iter()
            .map(|row| build_main_menu_item(row, "id", "Label", None, false, &palette))
            .collect();
        assert!(menu_should_reserve_leading_slot(&default_items));

        let expected_default = [
            IconGlyph::AppWindow,
            IconGlyph::HatGlasses,
            IconGlyph::FolderOpen,
            IconGlyph::Search,
            IconGlyph::SlidersHorizontal,
            IconGlyph::Bookmark,
            IconGlyph::History,
            IconGlyph::Download,
            IconGlyph::Settings,
            IconGlyph::Info,
            IconGlyph::Close,
            IconGlyph::RotateCw,
            IconGlyph::LogOut,
        ];
        let actual_default: Vec<_> = default_items
            .iter()
            .map(|item| {
                item.leading_icon()
                    .expect("every main-menu action row must carry a leading icon")
            })
            .collect();
        assert_eq!(actual_default, expected_default);

        let mut all_fourteen_icons: HashSet<IconGlyph> = actual_default.into_iter().collect();
        all_fourteen_icons.insert(main_menu_zoom_icon());
        assert_eq!(
            all_fourteen_icons.len(),
            14,
            "all 14 rows of the main menu (13 items + Zoom) must have distinct leading icons"
        );

        let customizing_item = build_main_menu_item(
            MainMenuActionRow::CustomizeToolbar,
            "menu-customize-toolbar",
            "Done",
            None,
            true,
            &palette,
        );
        assert_eq!(customizing_item.leading_icon(), Some(IconGlyph::Check));

        // Zoom row width must include leading icon slot (14px) + gap (8px) = 22px.
        let zoom_label_w = 56.0_f32;
        let expected_zoom_w = MENU_ITEM_LEADING_SLOT_PX
            + MENU_ITEM_GAP_PX
            + zoom_label_w
            + 18.0
            + 102.0
            + 2.0
                * (MENU_POPUP_BORDER_PX + MENU_POPUP_PADDING_PX + MENU_ITEM_HORIZONTAL_PADDING_PX);
        assert_eq!(
            compute_main_menu_zoom_row_width(zoom_label_w),
            expected_zoom_w
        );
    }

    #[test]
    fn page_zoom_and_blocked_popups_dimensions_match_headerless_layout() {
        assert_eq!(super::PAGE_ZOOM_POPUP_WIDTH_PX, 252.0);
        // 2px border + 20px vertical padding + 32px controls = 54px
        assert_eq!(super::page_zoom_popup_height(false), 54.0);
        // + 8px gap + 16px anonymous hint = 78px
        assert_eq!(super::page_zoom_popup_height(true), 78.0);

        // 62px base (2px border + 20px padding + 12px gap + 27px footer + 1px headroom) + links_h + anon_h
        assert_eq!(super::blocked_popups_popup_height(0, false), 82.0);
        assert_eq!(super::blocked_popups_popup_height(1, false), 116.0);
        assert_eq!(super::blocked_popups_popup_height(1, true), 140.0);
    }

    #[test]
    fn address_suggestions_popup_height_scales_with_row_count() {
        assert_eq!(super::address_suggestions_popup_height(0), 0.0);
        assert_eq!(super::address_suggestions_popup_height(1), 46.0);
        assert_eq!(super::address_suggestions_popup_height(3), 118.0);
    }

    #[test]
    fn modal_confirm_keyboard_navigation_cycles_for_two_and_three_button_dialogs() {
        // 3-button dialog: 0 = Cancel, 1 = Primary/Secondary, 2 = Danger
        assert_eq!(
            resolve_modal_confirm_key(1, 3, "tab", false, false),
            Some(ModalConfirmKeyOutcome::Focus(2))
        );
        assert_eq!(
            resolve_modal_confirm_key(2, 3, "right", false, false),
            Some(ModalConfirmKeyOutcome::Focus(0))
        );
        assert_eq!(
            resolve_modal_confirm_key(0, 3, "tab", true, false),
            Some(ModalConfirmKeyOutcome::Focus(2))
        );
        assert_eq!(
            resolve_modal_confirm_key(0, 3, "left", false, false),
            Some(ModalConfirmKeyOutcome::Focus(2))
        );
        assert_eq!(
            resolve_modal_confirm_key(1, 3, "enter", false, false),
            Some(ModalConfirmKeyOutcome::Trigger(1))
        );

        // 2-button confirmation dialog (Cancel + Danger):
        assert_eq!(
            resolve_modal_confirm_key(1, 2, "tab", false, false),
            Some(ModalConfirmKeyOutcome::Focus(0))
        );
        assert_eq!(
            resolve_modal_confirm_key(0, 2, "left", false, false),
            Some(ModalConfirmKeyOutcome::Focus(1))
        );
        assert_eq!(
            resolve_modal_confirm_key(1, 2, "space", false, false),
            Some(ModalConfirmKeyOutcome::Trigger(1))
        );
        assert_eq!(
            resolve_modal_confirm_key(1, 2, "escape", false, false),
            Some(ModalConfirmKeyOutcome::Cancel)
        );
    }

    #[test]
    fn customize_palette_height_stays_stationary_across_menu_icon_choices() {
        let bars = super::MenuButtonIconConfig {
            icon: vetra_core::MenuButtonIcon::Bars,
            logo_color: false,
            logo_chevron: true,
        };
        let logo = super::MenuButtonIconConfig {
            icon: vetra_core::MenuButtonIcon::Logo,
            logo_color: true,
            logo_chevron: true,
        };
        assert_eq!(
            super::compute_customize_palette_height(2, bars),
            super::compute_customize_palette_height(2, logo),
            "switching between bars and logo must not resize/jump the customize HWND"
        );
    }

    #[test]
    fn menu_icon_swap_and_chevron_reveal_animate_smoothly_and_respect_reduce_motion() {
        use std::time::{Duration, Instant};

        let bars = super::MenuButtonIconConfig::default();
        let logo_with_chevron = super::MenuButtonIconConfig {
            icon: vetra_core::MenuButtonIcon::Logo,
            logo_color: false,
            logo_chevron: true,
        };
        let logo_color_no_chevron = super::MenuButtonIconConfig {
            icon: vetra_core::MenuButtonIcon::Logo,
            logo_color: true,
            logo_chevron: false,
        };
        assert!(!menu_button_shows_chevron(bars));
        assert!(menu_button_shows_chevron(logo_with_chevron));
        assert!(!menu_button_shows_chevron(logo_color_no_chevron));

        let t0 = Instant::now();
        let mut swap = MenuIconSwapState::new(MenuPrimaryVisual::from_config(bars));
        let rest = swap.step(MenuPrimaryVisual::from_config(bars), t0, false);
        assert!(!rest.animating);
        assert_eq!(rest.outgoing, None);
        assert_eq!(rest.incoming.1, 1.0);

        // Switching Bars -> Mono Logo begins smooth crossfade + scale transition.
        let start = swap.step(
            MenuPrimaryVisual::from_config(logo_with_chevron),
            t0 + Duration::from_millis(16),
            false,
        );
        assert!(start.animating);
        assert!(start.outgoing.is_some());

        let mid = swap.step(
            MenuPrimaryVisual::from_config(logo_with_chevron),
            t0 + Duration::from_millis(86),
            false,
        );
        assert!(mid.animating);
        let (out_vis, out_alpha, out_scale) = mid.outgoing.expect("outgoing icon mid-crossfade");
        assert_eq!(out_vis, MenuPrimaryVisual::from_config(bars));
        assert!(out_alpha > 0.05 && out_alpha < 0.95);
        assert!((0.80..1.0).contains(&out_scale));
        assert!(mid.incoming.1 > 0.05 && mid.incoming.1 < 0.95);
        assert!(mid.incoming.2 > 0.80 && mid.incoming.2 < 1.0);

        let settled = swap.step(
            MenuPrimaryVisual::from_config(logo_with_chevron),
            t0 + Duration::from_millis(220),
            false,
        );
        assert!(!settled.animating);
        assert_eq!(settled.outgoing, None);
        assert_eq!(
            settled.incoming,
            (MenuPrimaryVisual::from_config(logo_with_chevron), 1.0, 1.0)
        );

        // With `reduce_motion = true`, switching Mono Logo -> Color Logo snaps immediately.
        let reduced = swap.step(
            MenuPrimaryVisual::from_config(logo_color_no_chevron),
            t0 + Duration::from_millis(240),
            true,
        );
        assert!(!reduced.animating);
        assert_eq!(reduced.outgoing, None);
        assert_eq!(
            reduced.incoming,
            (
                MenuPrimaryVisual::from_config(logo_color_no_chevron),
                1.0,
                1.0
            )
        );
    }

    #[test]
    fn tab_context_and_move_submenu_hints_reflect_default_and_custom_shortcuts() {
        use vetra_core::{ShortcutAction, ShortcutBindings};

        let mut bindings = ShortcutBindings::default();
        let ctx_defaults = super::resolve_tab_context_menu_hints(&bindings);
        assert_eq!(ctx_defaults.copy_address.as_deref(), Some("Ctrl+Shift+C"));
        assert_eq!(ctx_defaults.new_tab_left, None);
        assert_eq!(ctx_defaults.new_tab_right, None);

        let move_defaults = super::resolve_tab_move_submenu_hints(&bindings);
        assert_eq!(move_defaults.left.as_deref(), Some("Ctrl+Shift+PageUp"));
        assert_eq!(move_defaults.right.as_deref(), Some("Ctrl+Shift+PageDown"));
        assert_eq!(move_defaults.to_beginning, None);
        assert_eq!(move_defaults.to_end, None);
        assert_eq!(move_defaults.to_new_window, None);

        bindings
            .assign_shortcut(ShortcutAction::MoveTabToBeginning, None, "Alt+Home", true)
            .expect("assign MoveTabToBeginning");
        bindings
            .assign_shortcut(ShortcutAction::MoveTabToEnd, None, "Alt+End", true)
            .expect("assign MoveTabToEnd");
        bindings
            .assign_shortcut(
                ShortcutAction::MoveTabToNewWindow,
                None,
                "Ctrl+Shift+M",
                true,
            )
            .expect("assign MoveTabToNewWindow");
        bindings
            .assign_shortcut(ShortcutAction::NewTabLeft, None, "Alt+[", true)
            .expect("assign NewTabLeft");
        bindings
            .assign_shortcut(ShortcutAction::NewTabRight, None, "Alt+]", true)
            .expect("assign NewTabRight");

        let ctx_custom = super::resolve_tab_context_menu_hints(&bindings);
        assert_eq!(ctx_custom.new_tab_left.as_deref(), Some("Alt+["));
        assert_eq!(ctx_custom.new_tab_right.as_deref(), Some("Alt+]"));

        let move_custom = super::resolve_tab_move_submenu_hints(&bindings);
        assert_eq!(move_custom.to_beginning.as_deref(), Some("Alt+Home"));
        assert_eq!(move_custom.to_end.as_deref(), Some("Alt+End"));
        assert_eq!(move_custom.to_new_window.as_deref(), Some("Ctrl+Shift+M"));
    }
}
