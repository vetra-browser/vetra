//! Reusable native GPUI widget kit for Vetra dialogs, menus, and panels.
//!
//! Design invariants baked into every interactive primitive:
//! - Standard OS arrow cursor on desktop controls (buttons, toggles, menu items),
//!   with pointing-hand cursor reserved for explicit hyperlinks (`TextLink`).
//! - Stable `ElementId` (`Stateful<Div>`) on every interactive control so GPUI tracks
//!   `hover_state` (instant hover repaint on enter/leave) and enforces press+release
//!   `on_click` semantics (dragging from one control to another never misfires).
//! - Explicit Flexbox sizing guards (`flex_shrink_0` on fixed controls/icons,
//!   `flex_1` + `min_w(px(0.0))` on text columns) so long localized strings wrap
//!   or truncate cleanly without crushing adjacent indicators.
//! - Crisp DPI-independent vector icons via GPUI `Window::paint_svg` (zero icon-font dependencies).

mod collapse;
mod controls;
mod icons;
mod links;
mod menus;
mod palette;
mod scrollbar;
mod search_engine_list;
mod selectable_text;
mod shortcut_editor;
mod slider;

#[cfg(test)]
mod tests;

use gpui::{
    App, ClickEvent, KeyDownEvent, Modifiers, MouseDownEvent, MouseMoveEvent, PlatformInput,
    Window, point, px,
};
use std::rc::Rc;

pub use collapse::*;
pub use controls::*;
pub use icons::*;
pub use links::*;
pub use menus::*;
pub use palette::*;
pub use scrollbar::*;
pub use search_engine_list::*;
pub use selectable_text::*;
pub use shortcut_editor::*;
pub use slider::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SliderChangeEvent {
    pub value: u16,
    pub is_dragging: bool,
}

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type DismissHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type KeyDownHandler = Box<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;
pub type SliderChangeHandler = Rc<dyn Fn(&SliderChangeEvent, &mut Window, &mut App)>;

/// Off-window cursor coordinate used to clear GPUI's cached `mouse_position` and
/// every stateful element's `hover_state` when the pointer leaves a window (`WM_MOUSELEAVE`).
pub const OFF_WINDOW_CURSOR_COORD: f32 = -10_000.0;

/// Clears stale GPUI hover highlights whenever the pointer is no longer over `window`.
///
/// On Windows, `gpui_platform_windows` handles `WM_MOUSELEAVE` by setting
/// `window.is_window_hovered() == false` and calling `window.refresh()`, without ever
/// dispatching `MouseExited` or resetting `Window::mouse_position`. Calling this from a
/// window's root `render()` detects that state and defers a single off-window `MouseMove`
/// to reset `mouse_hit_test` and every stateful element's `hover_state`.
///
/// While an OS or GPUI drag is active (`cx.has_active_drag()`), Windows OLE `IDropTarget`
/// delivers `DragOver` without `WM_MOUSEMOVE`, so `is_window_hovered()` stays `false`
/// even while the dragged cursor moves inside the window. Skipping the reset during an
/// active drag prevents the cursor position (and `.drag_over` highlights) from strobing.
pub fn sync_window_hover_state(window: &mut Window, cx: &mut App) {
    if !window.is_window_hovered() && !cx.has_active_drag() {
        let off = point(px(OFF_WINDOW_CURSOR_COORD), px(OFF_WINDOW_CURSOR_COORD));
        if window.mouse_position() != off {
            window.defer(cx, move |window, cx| {
                if !window.is_window_hovered()
                    && !cx.has_active_drag()
                    && window.mouse_position() != off
                {
                    window.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: off,
                            pressed_button: None,
                            modifiers: Modifiers::default(),
                        }),
                        cx,
                    );
                }
            });
        }
    }
}

pub const MENU_POPUP_DEFAULT_WIDTH: f32 = 176.0;
pub const MENU_POPUP_DEFAULT_MAX_WIDTH: f32 = 420.0;
pub const MENU_POPUP_BORDER_PX: f32 = 1.0;
pub const MENU_POPUP_PADDING_PX: f32 = 4.0;
pub const MENU_ITEM_HEIGHT_PX: f32 = 32.0;
pub const MENU_TWO_LINE_ITEM_HEIGHT_PX: f32 = 48.0;
pub const MENU_DIVIDER_MARGIN_Y_PX: f32 = 3.0;
pub const MENU_DIVIDER_HEIGHT_PX: f32 = 1.0;

pub const SELECT_DEFAULT_WIDTH_PX: f32 = 180.0;
pub const SELECT_TRIGGER_HEIGHT_PX: f32 = 34.0;
pub const SELECT_MAX_VISIBLE_ITEMS: usize = 8;

/// Exact outer pixel height for a `PopupShell` containing `items` menu rows and `dividers`.
#[must_use]
pub const fn menu_popup_height(items: usize, dividers: usize) -> f32 {
    2.0 * MENU_POPUP_BORDER_PX
        + 2.0 * MENU_POPUP_PADDING_PX
        + vetra_core::num::usize_to_f32(items) * MENU_ITEM_HEIGHT_PX
        + vetra_core::num::usize_to_f32(dividers)
            * (2.0 * MENU_DIVIDER_MARGIN_Y_PX + MENU_DIVIDER_HEIGHT_PX)
}

/// Exact outer pixel height for a `PopupShell` mixing 1-line and 2-line `MenuItem` rows.
#[must_use]
pub const fn menu_popup_height_with_two_line(
    one_line_items: usize,
    two_line_items: usize,
    dividers: usize,
) -> f32 {
    menu_popup_height(one_line_items, dividers)
        + vetra_core::num::usize_to_f32(two_line_items) * MENU_TWO_LINE_ITEM_HEIGHT_PX
}

/// Exact outer pixel height for a `Select` dropdown menu capped at `SELECT_MAX_VISIBLE_ITEMS`.
#[must_use]
pub const fn select_popup_height(items: usize) -> f32 {
    let visible = if items > SELECT_MAX_VISIBLE_ITEMS {
        SELECT_MAX_VISIBLE_ITEMS
    } else {
        items
    };
    menu_popup_height(visible, 0)
}
