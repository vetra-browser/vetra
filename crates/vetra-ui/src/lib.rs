mod credits_data;
mod dialogs;
mod fullscreen_anim;
pub mod motion;
mod pages;
mod platform;
pub mod style_bridge;
mod tab_layout;
#[cfg(test)]
pub(crate) mod test_support;
mod text_input;
mod toolbar_drag;
pub mod widgets;
mod window;
mod window_placement;

pub(crate) use platform::{
    raw_window_hwnd_usize, sync_fullscreen_toast_hwnd, sync_modal_overlay_hwnds,
};
#[cfg(test)]
pub(crate) use window::WINDOW_CONTROLS_TOTAL_WIDTH_PX;
pub use window::{AppConfig, run_app};
pub(crate) use window::{
    NAV_CONTROL_INNER_HEIGHT_PX, NAV_HISTORY_TOGGLE_DEBOUNCE, TAB_CONTROL_INNER_HEIGHT_PX,
    TAB_FAVICON_SIZE_PX, TAB_SPINNER_PERIOD_MS, TabLeadingVisual, address_bar_text_for_tab,
};
