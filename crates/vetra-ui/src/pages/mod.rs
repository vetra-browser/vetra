mod about;
mod bookmarks;
mod credits;
mod downloads;
mod extensions;
mod history;
mod settings;
mod settings_search;
mod settings_sites;
mod tab_pages;

#[cfg(test)]
mod tests;

use gpui::{
    Animation, AnimationExt, App, IntoElement, MouseDownEvent, ScrollHandle, Window, div,
    prelude::*, px,
};
use std::rc::Rc;

use crate::motion::{PAGE_ENTER_DURATION, m3_emphasized_decelerate};
use crate::widgets::{
    ABOUT_APP_ICON_SIZE_PX, AppIcon, FLUENT_SCROLLBAR_THICKNESS_PX, LinkClickDisposition,
    SmoothScrollHandle, UiPalette, VerticalScrollbar,
};

pub use about::*;
pub use bookmarks::*;
pub use credits::*;
pub use downloads::*;
pub use extensions::*;
pub use history::*;
pub use settings::*;
pub use settings_search::*;
pub use settings_sites::*;
pub use tab_pages::*;

pub type SelectDismissHandler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type OpenUrlHandler = Rc<dyn Fn(&(String, LinkClickDisposition), &mut Window, &mut App)>;
pub type ToggleSectionHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub(super) struct PageShellConfig {
    pub scroll_id: &'static str,
    pub scrollbar_id: &'static str,
    pub scroll_handle: ScrollHandle,
    pub smooth_scroll: SmoothScrollHandle,
    pub overlay_scrollbars: bool,
    pub anim_id: &'static str,
    pub palette: UiPalette,
}

pub(super) fn page_shell(cfg: PageShellConfig, content: impl IntoElement) -> impl IntoElement {
    let mut scroll_col = div()
        .id(cfg.scroll_id)
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .overflow_y_scroll()
        .track_scroll(&cfg.scroll_handle)
        .on_scroll(|_, window, _| window.refresh());
    if !cfg.overlay_scrollbars {
        scroll_col = scroll_col.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX));
    }

    div()
        .relative()
        .size_full()
        .bg(cfg.palette.window_bg)
        .text_color(cfg.palette.text_primary)
        .child(
            scroll_col.child(
                div()
                    .w_full()
                    .max_w(px(760.0))
                    .flex_shrink_0()
                    .px(px(36.0))
                    .py(px(32.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(content)
                    .with_animation(
                        cfg.anim_id,
                        Animation::new(PAGE_ENTER_DURATION).with_easing(m3_emphasized_decelerate),
                        |el, t| el.opacity(t).mt(px(8.0 * (1.0 - t))),
                    ),
            ),
        )
        .child(
            VerticalScrollbar::new(cfg.scrollbar_id, cfg.scroll_handle)
                .smooth_scroll(cfg.smooth_scroll)
                .overlay(cfg.overlay_scrollbars)
                .palette(cfg.palette),
        )
}

pub(super) fn about_header_app_icon() -> AppIcon {
    AppIcon::new(ABOUT_APP_ICON_SIZE_PX)
}
