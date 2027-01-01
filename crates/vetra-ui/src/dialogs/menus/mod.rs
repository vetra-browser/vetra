mod main_menu;
mod nav_history;
mod tab_menu;
mod toolbar_menu;

pub const MENU_POPUP_SLIDE_OFFSET_PX: f32 = 8.0;

#[cfg(test)]
pub(crate) use main_menu::{
    MAIN_MENU_HAS_LEADING_ICONS, build_main_menu_item, compute_main_menu_zoom_row_width,
    main_menu_zoom_icon,
};
#[cfg(test)]
pub use main_menu::{MENU_POPUP_HEIGHT, MainMenuActionRow};
pub use main_menu::{
    MenuPopupCallbacks, MenuPopupHints, MenuPopupProps, MenuPopupView, MenuZoomState,
    main_menu_popup_height, measure_main_menu_width,
};

pub use nav_history::{
    NavHistoryDirection, NavHistoryMenuAction, NavHistoryMenuEntry, NavHistoryMenuView,
    compute_nav_history_menu_height, measure_nav_history_menu_width,
};

#[cfg(test)]
pub use tab_menu::TAB_CONTEXT_MENU_WIDTH;
#[cfg(test)]
pub(crate) use tab_menu::collect_submenu_measurement_rows;
pub use tab_menu::{
    SubmenuEntry, SubmenuItemSpec, SubmenuPopupView, TabContextAction, TabContextMenuFlags,
    TabContextMenuView, TabMoveWindowTarget, TabSubmenuEvent, clamp_context_menu_origin,
    clamp_submenu_origin, measure_submenu_popup_width, measure_tab_context_menu_width,
    resolve_tab_context_menu_flags, resolve_tab_context_menu_hints, resolve_tab_move_submenu_hints,
    submenu_popup_height, tab_context_menu_height, tab_context_menu_move_row_top_y,
};

pub use toolbar_menu::{
    ToolbarContextMenuKind, ToolbarContextMenuView, ToolbarPanelMenuSpec, ToolbarReloadActionSpec,
    measure_toolbar_context_menu_width, toolbar_context_menu_height,
};
