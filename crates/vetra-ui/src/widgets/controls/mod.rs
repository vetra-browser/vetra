mod button;
mod layout;
mod select;
mod text_field;
mod toggle;

pub use button::{
    Button, ButtonSize, ButtonSizeMetrics, ButtonVariant, IconButton, button_size_metrics,
};
pub(crate) use button::{make_icon_tooltip, make_icon_tooltip_with_shortcut};
pub use layout::{
    CaptionText, Divider, DividerScope, LicenseNoticeBox, SectionHeader, SettingRow, SidebarNavItem,
};
#[cfg(test)]
pub(super) use layout::{configure_sidebar_nav_motion, resolve_sidebar_nav_item_visuals};
pub(crate) use select::build_anchored_select_menu;
pub use select::{Select, SelectOption, SelectState};
pub use text_field::{SearchInput, TextField, TextInputMouseDownHandler};
pub use toggle::{Checkbox, SettingToggleRow, Switch, ToggleKind};

#[cfg(test)]
pub(crate) fn element_id_debug_selector(id: &gpui::ElementId) -> String {
    match id {
        gpui::ElementId::Name(name) => name.to_string(),
        gpui::ElementId::NamedInteger(name, n) => format!("{name}:{n}"),
        other => format!("{other:?}"),
    }
}
