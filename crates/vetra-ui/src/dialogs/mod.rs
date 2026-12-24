mod customize;
mod menus;
mod modal;
mod toast;

pub(crate) use customize::toolbar_item_icon;
pub use customize::{
    CUSTOMIZE_TOOLBAR_PALETTE_WIDTH, CustomizeToolbarBarView, ToolbarDragGhostView,
    compute_customize_palette_height, toolbar_drag_ghost_size,
};
pub use menus::{
    MENU_POPUP_HEIGHT, MenuPopupView, NavHistoryDirection, NavHistoryMenuAction,
    NavHistoryMenuEntry, NavHistoryMenuView, SubmenuEntry, SubmenuItemSpec, SubmenuPopupView,
    TabContextAction, TabContextMenuFlags, TabContextMenuView, TabMoveWindowTarget,
    TabSubmenuEvent, ToolbarContextMenuView, clamp_context_menu_origin, clamp_submenu_origin,
    compute_nav_history_menu_height, measure_main_menu_width, measure_nav_history_menu_width,
    measure_submenu_popup_width, measure_tab_context_menu_width,
    measure_toolbar_context_menu_width, resolve_tab_context_menu_flags,
    resolve_tab_context_menu_hints, submenu_popup_height, tab_context_menu_height,
    tab_context_menu_move_row_top_y, toolbar_context_menu_height,
};
#[cfg(test)]
pub(crate) use menus::{TAB_CONTEXT_MENU_WIDTH, collect_submenu_measurement_rows};
pub use modal::{
    CLOSE_CONFIRM_DIALOG_HEIGHT, CLOSE_CONFIRM_DIALOG_WIDTH, CloseConfirmDialogView,
    ModalConfirmActionSpec, ModalConfirmSpec, ModalOverlayDriver,
};
#[cfg(test)]
pub use modal::{ModalConfirmKeyOutcome, resolve_modal_confirm_key};
pub use toast::{
    FULLSCREEN_TOAST_HEIGHT, FullscreenToastView, fullscreen_toast_copy,
    measure_fullscreen_toast_width,
};

#[cfg(test)]
mod tests {
    use super::{MENU_POPUP_HEIGHT, ModalConfirmKeyOutcome, resolve_modal_confirm_key};
    use crate::widgets::menu_popup_height;

    #[test]
    fn main_menu_popup_height_accounts_for_eight_items_and_three_dividers() {
        assert_eq!(MENU_POPUP_HEIGHT, menu_popup_height(8, 3));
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
}
