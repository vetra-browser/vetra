use gpui::{
    AnyElement, App, ClickEvent, ElementId, Hsla, IntoElement, RenderOnce, SharedString, Window,
    div, prelude::*, px,
};
use std::rc::Rc;

use crate::motion::{InteractiveMotion, MotionFrame, lerp_hsla, lerp_optional_hsla};
use crate::widgets::{
    ClickHandler, IconGlyph, LinkClickDisposition, MENU_DIVIDER_HEIGHT_PX,
    MENU_DIVIDER_MARGIN_Y_PX, SharedLinkClickHandler, UiLabel, UiPalette, VectorIcon,
};

#[derive(IntoElement)]
#[must_use]
pub struct SettingRow {
    id: ElementId,
    title: SharedString,
    description: Option<SettingRowDescription>,
    control: AnyElement,
    palette: UiPalette,
}

enum SettingRowDescription {
    Text(SharedString),
    Element(AnyElement),
}

impl SettingRow {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            control: control.into_any_element(),
            palette: UiPalette::default(),
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(SettingRowDescription::Text(description.into()));
        self
    }

    pub fn description_element(mut self, element: impl IntoElement) -> Self {
        self.description = Some(SettingRowDescription::Element(element.into_any_element()));
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;

        let mut text_col = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .line_height(px(22.0))
                    .text_color(p.text_strong)
                    .child(self.title),
            );

        match self.description {
            Some(SettingRowDescription::Text(desc)) => {
                text_col = text_col.child(
                    div()
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(p.text_secondary)
                        .child(desc),
                );
            }
            Some(SettingRowDescription::Element(el)) => {
                text_col = text_col.child(el);
            }
            None => {}
        }

        div()
            .id(self.id)
            .w_full()
            .px(px(16.0))
            .py(px(14.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(14.0))
            .rounded(px(10.0))
            .bg(p.card_bg)
            .border_1()
            .border_color(p.card_border)
            .child(text_col)
            .child(div().flex_shrink_0().child(self.control))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerScope {
    Dialog,
    Menu,
}

#[derive(IntoElement)]
pub struct Divider {
    scope: DividerScope,
    palette: UiPalette,
}

impl Divider {
    #[must_use]
    pub fn dialog() -> Self {
        Self {
            scope: DividerScope::Dialog,
            palette: UiPalette::default(),
        }
    }

    #[must_use]
    pub fn menu() -> Self {
        Self {
            scope: DividerScope::Menu,
            palette: UiPalette::default(),
        }
    }

    #[must_use]
    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for Divider {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        match self.scope {
            DividerScope::Dialog => div()
                .w_full()
                .h(px(1.0))
                .flex_shrink_0()
                .bg(self.palette.divider),
            DividerScope::Menu => div()
                .mx(px(6.0))
                .my(px(MENU_DIVIDER_MARGIN_Y_PX))
                .h(px(MENU_DIVIDER_HEIGHT_PX))
                .flex_shrink_0()
                .bg(self.palette.divider),
        }
    }
}

#[derive(IntoElement)]
pub struct SectionHeader {
    title: SharedString,
    palette: UiPalette,
}

impl SectionHeader {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            palette: UiPalette::default(),
        }
    }

    #[must_use]
    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for SectionHeader {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .text_size(px(15.0))
            .line_height(px(22.0))
            .text_color(self.palette.text_secondary)
            .child(self.title)
    }
}

#[derive(IntoElement)]
pub struct CaptionText {
    text: SharedString,
    palette: UiPalette,
}

impl CaptionText {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            palette: UiPalette::default(),
        }
    }

    #[must_use]
    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for CaptionText {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(self.palette.text_muted)
            .child(self.text)
    }
}

#[derive(IntoElement)]
pub struct LicenseNoticeBox {
    text: SharedString,
    palette: UiPalette,
}

impl LicenseNoticeBox {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            palette: UiPalette::default(),
        }
    }

    #[must_use]
    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }
}

impl RenderOnce for LicenseNoticeBox {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let paragraphs: Vec<AnyElement> = self
            .text
            .split("\n\n")
            .map(str::trim_end)
            .filter(|para| !para.is_empty())
            .map(|para| {
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .child(SharedString::from(para.to_string()))
                    .into_any_element()
            })
            .collect();

        div()
            .w_full()
            .px(px(14.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .rounded(px(8.0))
            .bg(p.window_bg)
            .border_1()
            .border_color(p.divider)
            .text_size(px(14.0))
            .line_height(px(20.0))
            .text_color(p.text_secondary)
            .children(paragraphs)
    }
}

enum SidebarNavActivation {
    PrimaryOnly(ClickHandler),
    Navigation(SharedLinkClickHandler),
}

#[derive(IntoElement)]
#[must_use]
pub struct SidebarNavItem {
    id: ElementId,
    label: SharedString,
    icon: Option<IconGlyph>,
    selected: bool,
    palette: UiPalette,
    activation: Option<SidebarNavActivation>,
}

impl SidebarNavItem {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            selected,
            palette: UiPalette::default(),
            activation: None,
        }
    }

    pub fn icon(mut self, icon: IconGlyph) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn palette(mut self, palette: UiPalette) -> Self {
        self.palette = palette;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.activation = Some(SidebarNavActivation::PrimaryOnly(Box::new(handler)));
        self
    }

    pub fn on_link_click(
        mut self,
        handler: impl Fn(&LinkClickDisposition, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.activation = Some(SidebarNavActivation::Navigation(Rc::new(handler)));
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::widgets) struct SidebarNavItemVisuals {
    pub bg: Option<Hsla>,
    pub border: Option<Hsla>,
    pub text_color: Hsla,
    pub icon_color: Hsla,
    pub indicator_height_px: f32,
    pub indicator_alpha: f32,
}

pub(in crate::widgets) fn resolve_sidebar_nav_item_visuals(
    p: &UiPalette,
    frame: MotionFrame,
) -> SidebarNavItemVisuals {
    let active_t = frame.active.clamp(0.0, 1.0);
    let hover_t = frame.hover.clamp(0.0, 1.0);
    let active_rest_bg = lerp_hsla(p.card_hover_bg, p.accent_bg, 0.22);
    let active_border = lerp_hsla(p.card_hover_border, p.accent_border, 0.38);

    let idle_bg = lerp_optional_hsla(None, Some(p.card_hover_bg), hover_t);
    let bg = lerp_optional_hsla(idle_bg, Some(active_rest_bg), active_t);
    let border = lerp_optional_hsla(None, Some(active_border), active_t);
    let idle_text = lerp_hsla(p.text_secondary, p.text_strong, hover_t);
    let text_color = lerp_hsla(idle_text, p.text_strong, active_t);
    let icon_active_fg = lerp_hsla(p.link, p.text_strong, 0.45);
    let icon_color = lerp_hsla(idle_text, icon_active_fg, active_t);

    SidebarNavItemVisuals {
        bg,
        border,
        text_color,
        icon_color,
        indicator_height_px: 16.0 * active_t,
        indicator_alpha: active_t,
    }
}

pub(in crate::widgets) fn configure_sidebar_nav_motion(
    motion: InteractiveMotion,
    selected: bool,
) -> InteractiveMotion {
    motion.active(selected).pressable(false)
}

impl RenderOnce for SidebarNavItem {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let id = self.id;
        let label = self.label;
        let icon = self.icon;
        let selected = self.selected;
        let activation = self.activation;

        configure_sidebar_nav_motion(
            InteractiveMotion::new(id.clone(), move |frame| {
                let vis = resolve_sidebar_nav_item_visuals(&p, frame);

                let mut row = div()
                    .id(id)
                    .w_full()
                    .h(px(38.0))
                    .pl(px(8.0))
                    .pr(px(12.0))
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(9.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(vis.border.unwrap_or(Hsla::transparent_black()))
                    .text_size(px(15.0))
                    .line_height(px(20.0))
                    .text_color(vis.text_color);

                if let Some(bg_c) = vis.bg {
                    row = row.bg(bg_c);
                }

                row = row.child(
                    div()
                        .w(px(3.0))
                        .h(px(vis.indicator_height_px))
                        .flex_shrink_0()
                        .rounded(px(99.0))
                        .bg(p.accent_border.opacity(vis.indicator_alpha)),
                );

                if let Some(glyph) = icon {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(VectorIcon::new(glyph).size(16.0).color(vis.icon_color)),
                    );
                }

                row = row.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .child(UiLabel::new(label)),
                );

                match activation {
                    Some(SidebarNavActivation::PrimaryOnly(handler)) => row.on_click(handler),
                    Some(SidebarNavActivation::Navigation(shared_cb)) => {
                        let primary_cb = shared_cb.clone();
                        let aux_cb = shared_cb;
                        row.on_click(move |event, window, cx| {
                            let disp = LinkClickDisposition::from_primary_click(event);
                            primary_cb(&disp, window, cx);
                        })
                        .on_aux_click(move |event, window, cx| {
                            if let Some(disp) = LinkClickDisposition::from_aux_click(event) {
                                aux_cb(&disp, window, cx);
                            }
                        })
                    }
                    None => row,
                }
            }),
            selected,
        )
    }
}
