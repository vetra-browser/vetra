use gpui::{
    App, ClickEvent, IntoElement, MouseDownEvent, RenderImage, ShapedLine, SharedString, Window,
    div, img, prelude::*, px,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use vetra_core::{
    DefaultPermissionPolicy, Language, PAGE_ZOOM_PRESETS, PermissionDecision, SitePermission,
    SitePermissionGroup, SitePermissions, format_permission_origin_for_display,
    format_zoom_percent,
};

use crate::dialogs::permission_icon_glyph;
use crate::widgets::{
    AnimatedCollapse, AnimatedHorizontalReveal, Button, ButtonSize, ButtonVariant, CaptionText,
    ClickHandler, DisclosureCard, Divider, IconButton, IconGlyph, SectionHeader, Select,
    SelectOption, SelectState, TextField, TextInputMouseDownHandler, UiPalette, VectorIcon,
};

pub type ToggleSiteSelectHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
pub type DismissSiteSelectHandler = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub type SetSitePermissionHandler =
    Rc<dyn Fn(&(String, SitePermission, Option<PermissionDecision>), &mut Window, &mut App)>;
pub type SetSiteZoomHandler = Rc<dyn Fn(&(String, Option<u16>), &mut Window, &mut App)>;
pub type RemoveSitePermissionsHandler = Rc<dyn Fn(&String, &mut Window, &mut App)>;
pub type ClearAllSitePermissionsHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type SetDefaultPermissionHandler =
    Rc<dyn Fn(&(SitePermission, DefaultPermissionPolicy), &mut Window, &mut App)>;
pub type SetDefaultZoomHandler = Rc<dyn Fn(&u16, &mut Window, &mut App)>;
pub type ResetDefaultPermissionsHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub type ToggleSiteExpandedHandler = Rc<dyn Fn(&String, &mut Window, &mut App)>;
pub type ToggleDefaultGroupExpandedHandler =
    Rc<dyn Fn(&SitePermissionGroup, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct SiteAddInputView {
    pub open: bool,
    pub value: String,
    pub invalid: bool,
    pub focused: bool,
    pub cursor: usize,
    pub selection: Range<usize>,
    pub caret_active_at: Instant,
    pub text_line: Rc<RefCell<Option<ShapedLine>>>,
    pub text_origin_x: Rc<RefCell<f32>>,
}

impl SiteAddInputView {
    #[cfg(test)]
    pub fn empty(now: Instant) -> Self {
        Self {
            open: false,
            value: String::new(),
            invalid: false,
            focused: false,
            cursor: 0,
            selection: 0..0,
            caret_active_at: now,
            text_line: Rc::new(RefCell::new(None)),
            text_origin_x: Rc::new(RefCell::new(0.0)),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClosingSiteCardSnapshot {
    pub overrides: BTreeMap<SitePermission, PermissionDecision>,
    pub zoom_override: Option<u16>,
    pub expanded: bool,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat site-settings section state and visibility flags"
)]
pub struct SitesSettingsSectionData {
    pub palette: UiPalette,
    pub language: Language,
    pub is_anonymous: bool,
    pub is_searching: bool,
    pub site_permissions: SitePermissions,
    pub site_favicons: HashMap<String, Arc<RenderImage>>,
    pub select_state: SelectState,
    pub add_site: SiteAddInputView,
    pub added_empty_sites: Vec<String>,
    pub expanded_site_origins: HashSet<String>,
    pub expanded_default_groups: HashSet<SitePermissionGroup>,
    pub entering_site_origins: HashSet<String>,
    pub closing_sites: HashMap<String, ClosingSiteCardSnapshot>,
    pub settled_closed_sites: Rc<RefCell<Vec<String>>>,
    pub entering_site_perms: HashSet<(String, SitePermission)>,
    pub closing_site_perms: HashMap<(String, SitePermission), PermissionDecision>,
    pub settled_closed_site_perms: Rc<RefCell<Vec<(String, SitePermission)>>>,
    pub entering_site_zoom: HashSet<String>,
    pub closing_site_zoom: HashMap<String, u16>,
    pub settled_closed_site_zoom: Rc<RefCell<Vec<String>>>,
    pub visible: bool,
    pub show_sites_group: bool,
    pub show_default_zoom: bool,
    pub matched_site_origins: Vec<String>,
    pub matched_default_permissions: Vec<SitePermission>,
}

pub struct SitesSettingsSectionActions {
    pub toggle_select: ToggleSiteSelectHandler,
    pub dismiss_select: DismissSiteSelectHandler,
    pub set_site_permission: SetSitePermissionHandler,
    pub set_site_zoom: SetSiteZoomHandler,
    pub remove_site_permissions: RemoveSitePermissionsHandler,
    pub request_clear_all_site_permissions: ClearAllSitePermissionsHandler,
    pub set_default_permission: SetDefaultPermissionHandler,
    pub set_default_zoom: SetDefaultZoomHandler,
    pub reset_default_permissions: ResetDefaultPermissionsHandler,
    pub toggle_add_site_form: ClickHandler,
    pub add_site_mouse_down: TextInputMouseDownHandler,
    pub clear_add_site: ClickHandler,
    pub submit_add_site: ClickHandler,
    pub toggle_site_expanded: ToggleSiteExpandedHandler,
    pub toggle_default_group_expanded: ToggleDefaultGroupExpandedHandler,
}

struct SelectRenderCtx<'a> {
    palette: UiPalette,
    language: Language,
    select_state: &'a SelectState,
    on_toggle_select: &'a ToggleSiteSelectHandler,
    on_dismiss_select: &'a DismissSiteSelectHandler,
}

fn build_site_permission_select(
    ctx: &SelectRenderCtx<'_>,
    origin: &str,
    perm: SitePermission,
    override_decision: Option<PermissionDecision>,
    global_default: PermissionDecision,
    on_set_site_permission: &SetSitePermissionHandler,
) -> Select {
    let s = ctx.language.strings();
    let select_id =
        SharedString::from(format!("site-perm-select-{}-{}", origin, perm.config_key()));
    let is_open = ctx.select_state.is_open(select_id.clone());
    let toggle_id = select_id.clone();
    let on_toggle = ctx.on_toggle_select.clone();
    let on_dismiss = ctx.on_dismiss_select.clone();

    let mut select = Select::new(select_id.clone(), is_open)
        .palette(ctx.palette)
        .width(216.0)
        .on_toggle(move |_, win, cx| on_toggle(&toggle_id, win, cx))
        .on_dismiss(move |ev, win, cx| on_dismiss(ev, win, cx));

    let default_label = format!(
        "{} ({})",
        s.sites_permissions_default_prefix,
        global_default.label(ctx.language)
    );
    {
        let opt_id = SharedString::from(format!("{select_id}-default"));
        let cb = on_set_site_permission.clone();
        let origin_for_cb = origin.to_string();
        select = select.option(
            SelectOption::new(opt_id, default_label, override_decision.is_none()).on_click(
                move |_, win, cx| {
                    cb(&(origin_for_cb.clone(), perm, None), win, cx);
                },
            ),
        );
    }

    for &candidate in perm.site_override_choices() {
        let opt_id = SharedString::from(format!("{}-{}", select_id, candidate.config_key()));
        let cb = on_set_site_permission.clone();
        let origin_for_cb = origin.to_string();
        select = select.option(
            SelectOption::new(
                opt_id,
                candidate.label(ctx.language),
                override_decision == Some(candidate),
            )
            .on_click(move |_, win, cx| {
                cb(&(origin_for_cb.clone(), perm, Some(candidate)), win, cx);
            }),
        );
    }

    select
}

fn build_permission_row(
    perm: SitePermission,
    language: Language,
    palette: &UiPalette,
    select: Select,
    font_size: f32,
) -> impl IntoElement + use<> {
    div()
        .w_full()
        .px(px(16.0))
        .py(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .flex_1()
                .min_w(px(0.0))
                .child(
                    VectorIcon::new(permission_icon_glyph(perm))
                        .size(15.0)
                        .color(palette.text_muted),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(font_size))
                        .text_color(palette.text_primary)
                        .child(perm.label(language)),
                ),
        )
        .child(div().flex_shrink_0().child(select))
}

fn build_default_permission_select(
    ctx: &SelectRenderCtx<'_>,
    perm: SitePermission,
    current_policy: DefaultPermissionPolicy,
    on_set_default_permission: &SetDefaultPermissionHandler,
) -> Select {
    let select_id = SharedString::from(format!("default-perm-select-{}", perm.config_key()));
    let is_open = ctx.select_state.is_open(select_id.clone());
    let toggle_id = select_id.clone();
    let on_toggle = ctx.on_toggle_select.clone();
    let on_dismiss = ctx.on_dismiss_select.clone();

    let mut select = Select::new(select_id.clone(), is_open)
        .palette(ctx.palette)
        .width(188.0)
        .on_toggle(move |_, win, cx| on_toggle(&toggle_id, win, cx))
        .on_dismiss(move |ev, win, cx| on_dismiss(ev, win, cx));

    for &candidate_decision in perm.default_choices() {
        let candidate = DefaultPermissionPolicy::from_decision(candidate_decision);
        let opt_id = SharedString::from(format!("{}-{}", select_id, candidate.config_key()));
        let cb = on_set_default_permission.clone();
        select = select.option(
            SelectOption::new(
                opt_id,
                candidate_decision.label(ctx.language),
                current_policy == candidate,
            )
            .on_click(move |_, win, cx| {
                cb(&(perm, candidate), win, cx);
            }),
        );
    }

    select
}

fn build_site_zoom_select(
    ctx: &SelectRenderCtx<'_>,
    origin: &str,
    override_zoom: Option<u16>,
    global_default_zoom: u16,
    on_set_site_zoom: &SetSiteZoomHandler,
) -> Select {
    let s = ctx.language.strings();
    let select_id = SharedString::from(format!("site-zoom-select-{origin}"));
    let is_open = ctx.select_state.is_open(select_id.clone());
    let toggle_id = select_id.clone();
    let on_toggle = ctx.on_toggle_select.clone();
    let on_dismiss = ctx.on_dismiss_select.clone();

    let mut select = Select::new(select_id.clone(), is_open)
        .palette(ctx.palette)
        .width(216.0)
        .on_toggle(move |_, win, cx| on_toggle(&toggle_id, win, cx))
        .on_dismiss(move |ev, win, cx| on_dismiss(ev, win, cx));

    let default_label = format!(
        "{} ({})",
        s.sites_permissions_default_prefix,
        format_zoom_percent(global_default_zoom)
    );
    {
        let opt_id = SharedString::from(format!("{select_id}-default"));
        let cb = on_set_site_zoom.clone();
        let origin_for_cb = origin.to_string();
        select = select.option(
            SelectOption::new(opt_id, default_label, override_zoom.is_none()).on_click(
                move |_, win, cx| {
                    cb(&(origin_for_cb.clone(), None), win, cx);
                },
            ),
        );
    }

    for &preset in PAGE_ZOOM_PRESETS {
        let opt_id = SharedString::from(format!("{select_id}-{preset}"));
        let cb = on_set_site_zoom.clone();
        let origin_for_cb = origin.to_string();
        select = select.option(
            SelectOption::new(
                opt_id,
                format_zoom_percent(preset),
                override_zoom == Some(preset),
            )
            .on_click(move |_, win, cx| {
                cb(&(origin_for_cb.clone(), Some(preset)), win, cx);
            }),
        );
    }

    select
}

fn build_default_zoom_select(
    ctx: &SelectRenderCtx<'_>,
    current_zoom: u16,
    on_set_default_zoom: &SetDefaultZoomHandler,
) -> Select {
    let select_id = SharedString::from("default-page-zoom-select");
    let is_open = ctx.select_state.is_open(select_id.clone());
    let toggle_id = select_id.clone();
    let on_toggle = ctx.on_toggle_select.clone();
    let on_dismiss = ctx.on_dismiss_select.clone();

    let mut select = Select::new(select_id.clone(), is_open)
        .palette(ctx.palette)
        .width(188.0)
        .on_toggle(move |_, win, cx| on_toggle(&toggle_id, win, cx))
        .on_dismiss(move |ev, win, cx| on_dismiss(ev, win, cx));

    for &preset in PAGE_ZOOM_PRESETS {
        let opt_id = SharedString::from(format!("{select_id}-{preset}"));
        let cb = on_set_default_zoom.clone();
        select = select.option(
            SelectOption::new(opt_id, format_zoom_percent(preset), current_zoom == preset)
                .on_click(move |_, win, cx| {
                    cb(&preset, win, cx);
                }),
        );
    }

    select
}

fn build_site_zoom_row(
    language: Language,
    palette: &UiPalette,
    select: Select,
    font_size: f32,
) -> impl IntoElement {
    let s = language.strings();
    div()
        .w_full()
        .px(px(16.0))
        .py(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .flex_1()
                .min_w(px(0.0))
                .child(
                    VectorIcon::new(IconGlyph::ZoomIn)
                        .size(15.0)
                        .color(palette.text_muted),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(font_size))
                        .text_color(palette.text_primary)
                        .child(s.sites_page_zoom_label),
                ),
        )
        .child(div().flex_shrink_0().child(select))
}

fn render_anonymous_sites_banner(
    palette: &UiPalette,
    language: Language,
) -> impl IntoElement + use<> {
    let s = language.strings();
    div()
        .w_full()
        .px(px(14.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(palette.accent_border)
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            VectorIcon::new(IconGlyph::HatGlasses)
                .size(16.0)
                .color(palette.accent_border),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(14.0))
                .line_height(px(20.0))
                .text_color(palette.text_secondary)
                .child(s.sites_permissions_anonymous_notice),
        )
}

fn render_sites_overrides_header(
    palette: &UiPalette,
    language: Language,
    is_searching: bool,
    has_any_saved_sites: bool,
    on_toggle_add: Rc<ClickHandler>,
    on_clear_all: ClearAllSitePermissionsHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    let header_actions = div()
        .flex()
        .items_center()
        .child(AnimatedHorizontalReveal::new(
            "settings-sites-add-toggle-reveal",
            !is_searching,
            move || {
                Button::new("settings-sites-add-toggle", s.sites_permissions_add_site)
                    .palette(palette)
                    .size(ButtonSize::Md)
                    .variant(ButtonVariant::Secondary)
                    .icon(IconGlyph::Plus)
                    .on_click(move |ev, win, cx| on_toggle_add(ev, win, cx))
            },
        ))
        .child(
            AnimatedHorizontalReveal::new(
                "settings-sites-clear-all-reveal",
                has_any_saved_sites,
                move || {
                    Button::new("settings-sites-clear-all", s.sites_permissions_clear_all)
                        .palette(palette)
                        .size(ButtonSize::Md)
                        .variant(ButtonVariant::Secondary)
                        .icon(IconGlyph::Trash2)
                        .danger_on_hover()
                        .on_click(move |ev, win, cx| on_clear_all(ev, win, cx))
                },
            )
            .leading_gap_px(if is_searching { 0.0 } else { 8.0 }),
        );

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(SectionHeader::new(s.sites_permissions_heading).palette(palette))
        .child(header_actions)
}

#[expect(
    clippy::too_many_arguments,
    reason = "site settings renderer receives flat permissions state, palette, and callbacks"
)]
fn render_add_site_form(
    palette: &UiPalette,
    language: Language,
    is_searching: bool,
    add_site: SiteAddInputView,
    on_add_mouse: Rc<TextInputMouseDownHandler>,
    on_clear_add: Rc<ClickHandler>,
    on_submit_add: Rc<ClickHandler>,
    on_toggle_add: Rc<ClickHandler>,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    let open = add_site.open && !is_searching;
    AnimatedCollapse::new("settings-sites-add-form-collapse", open, move || {
        let m_cb = on_add_mouse.clone();
        let c_cb = on_clear_add.clone();
        let s_cb = on_submit_add.clone();
        let x_cb = on_toggle_add.clone();
        let mut field = TextField::new("settings-sites-add-input", add_site.value.clone())
            .placeholder(s.sites_permissions_add_placeholder)
            .leading_icon(IconGlyph::Globe)
            .surface_control(true)
            .invalid(add_site.invalid)
            .focused(add_site.focused)
            .cursor(add_site.cursor)
            .selection(add_site.selection.clone())
            .caret_active_at(add_site.caret_active_at)
            .text_metrics(add_site.text_line.clone(), add_site.text_origin_x.clone())
            .palette(palette)
            .on_mouse_down(move |ev, win, cx| m_cb(ev, win, cx));
        if !add_site.value.is_empty() {
            field = field.on_clear(move |ev, win, cx| c_cb(ev, win, cx));
        }

        let mut box_col = div()
            .w_full()
            .p(px(12.0))
            .rounded(px(10.0))
            .bg(palette.card_bg)
            .border_1()
            .border_color(palette.card_border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(0.0)).child(field))
                    .child(
                        Button::new("settings-sites-add-submit", s.sites_permissions_add_confirm)
                            .palette(palette)
                            .size(ButtonSize::Lg)
                            .variant(ButtonVariant::Primary)
                            .on_click(move |ev, win, cx| s_cb(ev, win, cx)),
                    )
                    .child(
                        IconButton::new("settings-sites-add-cancel", IconGlyph::Close)
                            .palette(palette)
                            .box_size(34.0)
                            .icon_size(15.0)
                            .ghost()
                            .tooltip(s.tooltip_close)
                            .on_click(move |ev, win, cx| x_cb(ev, win, cx)),
                    ),
            );

        if add_site.invalid {
            box_col = box_col.child(
                div()
                    .text_size(px(13.0))
                    .text_color(palette.danger_text)
                    .child(s.sites_permissions_add_invalid),
            );
        }
        box_col
    })
    .top_gap_px(10.0)
    .fast(true)
}

#[derive(Clone)]
struct SiteCardHandlers {
    toggle_select: ToggleSiteSelectHandler,
    dismiss_select: DismissSiteSelectHandler,
    set_site_permission: SetSitePermissionHandler,
    set_site_zoom: SetSiteZoomHandler,
    remove_site: RemoveSitePermissionsHandler,
    toggle_expanded: ToggleSiteExpandedHandler,
}

impl SiteCardHandlers {
    fn noop() -> Self {
        Self {
            toggle_select: Rc::new(|_, _, _| {}),
            dismiss_select: Rc::new(|_, _, _| {}),
            set_site_permission: Rc::new(|_, _, _| {}),
            set_site_zoom: Rc::new(|_, _, _| {}),
            remove_site: Rc::new(|_, _, _| {}),
            toggle_expanded: Rc::new(|_, _, _| {}),
        }
    }
}

struct SiteCardInput {
    origin: String,
    palette: UiPalette,
    language: Language,
    favicon: Option<Arc<RenderImage>>,
    site_permissions: SitePermissions,
    select_state: SelectState,
    overrides_map: BTreeMap<SitePermission, PermissionDecision>,
    active_zoom_override: Option<u16>,
    zoom_entering: bool,
    closing_zoom: Option<u16>,
    settled_zoom_sink: Rc<RefCell<Vec<String>>>,
    entering_perms: HashSet<SitePermission>,
    closing_perms: BTreeMap<SitePermission, PermissionDecision>,
    settled_perms_sink: Rc<RefCell<Vec<(String, SitePermission)>>>,
    is_expanded: bool,
    handlers: SiteCardHandlers,
}

impl SiteCardInput {
    fn render_header(&self) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        let display_origin = format_permission_origin_for_display(&self.origin);
        let remove_origin = self.origin.clone();
        let on_remove = self.handlers.remove_site.clone();
        let leading_icon = if let Some(ref fav) = self.favicon {
            img(fav.clone())
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .rounded(px(3.0))
                .into_any_element()
        } else {
            VectorIcon::new(IconGlyph::Globe)
                .size(16.0)
                .color(palette.text_muted)
                .into_any_element()
        };

        div()
            .w_full()
            .px(px(16.0))
            .py(px(11.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .flex_1()
                    .min_w(px(0.0))
                    .child(leading_icon)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(palette.text_strong)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(display_origin),
                    ),
            )
            .child(
                IconButton::new(
                    SharedString::from(format!("site-perm-remove-{}", self.origin)),
                    IconGlyph::Trash2,
                )
                .palette(palette)
                .box_size(28.0)
                .icon_size(14.0)
                .ghost()
                .danger_on_hover()
                .tooltip(s.tooltip_remove)
                .on_click(move |_, win, cx| on_remove(&remove_origin, win, cx)),
            )
    }

    fn render_zoom_override_row(&self, shown_zoom: u16) -> impl IntoElement {
        let palette = self.palette;
        let language = self.language;
        let zoom_closing = self.active_zoom_override.is_none();
        let zoom_entering = !zoom_closing && self.zoom_entering;
        let global_def_zoom = self.site_permissions.default_zoom();
        let row_origin = self.origin.clone();
        let row_select_state = self.select_state.clone();
        let handlers = if zoom_closing {
            SiteCardHandlers::noop()
        } else {
            self.handlers.clone()
        };

        let mut zoom_collapse = AnimatedCollapse::new(
            SharedString::from(format!("site-zoom-override-{}", self.origin)),
            !zoom_closing,
            move || {
                let sel_ctx = SelectRenderCtx {
                    palette,
                    language,
                    select_state: &row_select_state,
                    on_toggle_select: &handlers.toggle_select,
                    on_dismiss_select: &handlers.dismiss_select,
                };
                let select = build_site_zoom_select(
                    &sel_ctx,
                    &row_origin,
                    Some(shown_zoom),
                    global_def_zoom,
                    &handlers.set_site_zoom,
                );
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(Divider::dialog().palette(palette))
                    .child(build_site_zoom_row(language, &palette, select, 14.0))
            },
        )
        .animate_on_mount(zoom_entering);

        if zoom_closing {
            let sink = self.settled_zoom_sink.clone();
            let closed_origin = self.origin.clone();
            zoom_collapse = zoom_collapse.on_settled_closed(move || {
                sink.borrow_mut().push(closed_origin);
            });
        }
        zoom_collapse
    }

    fn render_permission_override_row(
        &self,
        perm: SitePermission,
        decision: PermissionDecision,
        perm_closing: bool,
    ) -> impl IntoElement {
        let palette = self.palette;
        let language = self.language;
        let perm_entering = !perm_closing && self.entering_perms.contains(&perm);
        let global_def = self.site_permissions.default_policy(perm).to_decision();
        let row_origin = self.origin.clone();
        let row_select_state = self.select_state.clone();
        let handlers = if perm_closing {
            SiteCardHandlers::noop()
        } else {
            self.handlers.clone()
        };

        let mut row_collapse = AnimatedCollapse::new(
            SharedString::from(format!(
                "site-perm-override-{}-{}",
                self.origin,
                perm.config_key()
            )),
            !perm_closing,
            move || {
                let sel_ctx = SelectRenderCtx {
                    palette,
                    language,
                    select_state: &row_select_state,
                    on_toggle_select: &handlers.toggle_select,
                    on_dismiss_select: &handlers.dismiss_select,
                };
                let select = build_site_permission_select(
                    &sel_ctx,
                    &row_origin,
                    perm,
                    Some(decision),
                    global_def,
                    &handlers.set_site_permission,
                );
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(Divider::dialog().palette(palette))
                    .child(build_permission_row(perm, language, &palette, select, 14.0))
            },
        )
        .animate_on_mount(perm_entering);

        if perm_closing {
            let sink = self.settled_perms_sink.clone();
            let closed_origin = self.origin.clone();
            row_collapse = row_collapse.on_settled_closed(move || {
                sink.borrow_mut().push((closed_origin, perm));
            });
        }
        row_collapse
    }

    fn render_drawer_toggle(&self) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        let toggle_origin = self.origin.clone();
        let on_toggle = self.handlers.toggle_expanded.clone();
        let chevron = if self.is_expanded {
            IconGlyph::ChevronUp
        } else {
            IconGlyph::ChevronDown
        };
        div()
            .id(SharedString::from(format!(
                "site-perm-expand-{}",
                self.origin
            )))
            .w_full()
            .px(px(16.0))
            .py(px(9.0))
            .rounded_b(if self.is_expanded { px(0.0) } else { px(9.0) })
            .hover(move |st| st.bg(palette.control_hover_bg))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .on_click(move |_, win, cx| on_toggle(&toggle_origin, win, cx))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(palette.text_secondary)
                    .child(s.sites_permissions_all_for_site),
            )
            .child(
                VectorIcon::new(chevron)
                    .size(14.0)
                    .color(palette.text_muted),
            )
    }

    fn render_all_permissions_drawer(&self) -> impl IntoElement {
        let palette = self.palette;
        let language = self.language;
        let origin_for_body = self.origin.clone();
        let overrides_for_body = self.overrides_map.clone();
        let perms_for_body = self.site_permissions.clone();
        let select_state_body = self.select_state.clone();
        let handlers = self.handlers.clone();
        let has_custom_zoom = self.active_zoom_override.is_some();

        AnimatedCollapse::new(
            SharedString::from(format!("site-perm-all-collapse-{}", self.origin)),
            self.is_expanded,
            move || {
                let mut all_col = div().w_full().flex().flex_col();
                all_col = all_col.child(render_drawer_zoom_row(
                    &origin_for_body,
                    !has_custom_zoom,
                    perms_for_body.default_zoom(),
                    &palette,
                    language,
                    select_state_body.clone(),
                    handlers.clone(),
                ));
                for &group in SitePermissionGroup::ALL {
                    all_col = append_drawer_permission_group(
                        all_col,
                        group,
                        &origin_for_body,
                        &overrides_for_body,
                        &perms_for_body,
                        &palette,
                        language,
                        &select_state_body,
                        &handlers,
                    );
                }
                all_col
            },
        )
    }

    fn render_card(self) -> impl IntoElement {
        let palette = self.palette;
        let mut card = div()
            .w_full()
            .rounded(px(10.0))
            .bg(palette.card_bg)
            .border_1()
            .border_color(palette.card_border)
            .flex()
            .flex_col()
            .child(self.render_header());

        if let Some(shown_zoom) = self.active_zoom_override.or(self.closing_zoom) {
            card = card.child(self.render_zoom_override_row(shown_zoom));
        }

        let mut all_override_perms: BTreeSet<SitePermission> =
            self.overrides_map.keys().copied().collect();
        for &perm in self.closing_perms.keys() {
            all_override_perms.insert(perm);
        }
        for perm in all_override_perms {
            let perm_closing = !self.overrides_map.contains_key(&perm);
            let Some(decision) = self
                .overrides_map
                .get(&perm)
                .copied()
                .or_else(|| self.closing_perms.get(&perm).copied())
            else {
                continue;
            };
            card = card.child(self.render_permission_override_row(perm, decision, perm_closing));
        }

        card.child(Divider::dialog().palette(palette))
            .child(self.render_drawer_toggle())
            .child(self.render_all_permissions_drawer())
    }
}

fn render_drawer_zoom_row(
    origin: &str,
    visible: bool,
    global_def_zoom: u16,
    palette: &UiPalette,
    language: Language,
    select_state: SelectState,
    handlers: SiteCardHandlers,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let row_origin = origin.to_string();
    AnimatedCollapse::new(
        SharedString::from(format!("site-zoom-drawer-row-{origin}")),
        visible,
        move || {
            let sel_ctx = SelectRenderCtx {
                palette,
                language,
                select_state: &select_state,
                on_toggle_select: &handlers.toggle_select,
                on_dismiss_select: &handlers.dismiss_select,
            };
            let select = build_site_zoom_select(
                &sel_ctx,
                &row_origin,
                None,
                global_def_zoom,
                &handlers.set_site_zoom,
            );
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(Divider::dialog().palette(palette))
                .child(build_site_zoom_row(language, &palette, select, 14.0))
        },
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "site settings renderer receives flat permissions state, palette, and callbacks"
)]
fn append_drawer_permission_group(
    mut col: gpui::Div,
    group: SitePermissionGroup,
    origin: &str,
    overrides_map: &BTreeMap<SitePermission, PermissionDecision>,
    site_permissions: &SitePermissions,
    palette: &UiPalette,
    language: Language,
    select_state: &SelectState,
    handlers: &SiteCardHandlers,
) -> gpui::Div {
    let palette = *palette;
    let group_all_perms: Vec<SitePermission> = SitePermission::ALL
        .iter()
        .copied()
        .filter(|&p| p.group() == group)
        .collect();
    let group_has_defaults = group_all_perms
        .iter()
        .any(|p| !overrides_map.contains_key(p));

    col = col.child(AnimatedCollapse::new(
        SharedString::from(format!(
            "site-perm-drawer-grp-{origin}-{}",
            group.id_suffix()
        )),
        group_has_defaults,
        move || {
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(Divider::dialog().palette(palette))
                .child(
                    div()
                        .w_full()
                        .px(px(16.0))
                        .pt(px(10.0))
                        .pb(px(4.0))
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(palette.text_muted)
                        .child(group.title(language)),
                )
        },
    ));

    for perm in group_all_perms {
        let in_drawer = !overrides_map.contains_key(&perm);
        let row_origin = origin.to_string();
        let row_select_state = select_state.clone();
        let row_handlers = handlers.clone();
        let global_def = site_permissions.default_policy(perm).to_decision();

        col = col.child(AnimatedCollapse::new(
            SharedString::from(format!(
                "site-perm-drawer-row-{origin}-{}",
                perm.config_key()
            )),
            in_drawer,
            move || {
                let sel_ctx = SelectRenderCtx {
                    palette,
                    language,
                    select_state: &row_select_state,
                    on_toggle_select: &row_handlers.toggle_select,
                    on_dismiss_select: &row_handlers.dismiss_select,
                };
                let select = build_site_permission_select(
                    &sel_ctx,
                    &row_origin,
                    perm,
                    None,
                    global_def,
                    &row_handlers.set_site_permission,
                );
                build_permission_row(perm, language, &palette, select, 14.0)
            },
        ));
    }
    col
}

#[expect(
    clippy::too_many_arguments,
    reason = "site settings renderer receives flat permissions state, palette, and callbacks"
)]
fn render_default_zoom_card(
    palette: &UiPalette,
    language: Language,
    show_default_zoom: bool,
    current_def_zoom: u16,
    select_state: SelectState,
    on_toggle_select: ToggleSiteSelectHandler,
    on_dismiss_select: DismissSiteSelectHandler,
    on_set_default_zoom: SetDefaultZoomHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let s = language.strings();
    AnimatedCollapse::new(
        "settings-sites-default-zoom-collapse",
        show_default_zoom,
        move || {
            let sel_ctx = SelectRenderCtx {
                palette,
                language,
                select_state: &select_state,
                on_toggle_select: &on_toggle_select,
                on_dismiss_select: &on_dismiss_select,
            };
            let zoom_select =
                build_default_zoom_select(&sel_ctx, current_def_zoom, &on_set_default_zoom);
            div()
                .w_full()
                .rounded(px(10.0))
                .bg(palette.card_bg)
                .border_1()
                .border_color(palette.card_border)
                .px(px(16.0))
                .py(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(10.0))
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            div().pt(px(3.0)).flex_shrink_0().child(
                                VectorIcon::new(IconGlyph::ZoomIn)
                                    .size(16.0)
                                    .color(palette.text_muted),
                            ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(palette.text_strong)
                                        .child(s.sites_default_zoom_title),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .line_height(px(19.0))
                                        .text_color(palette.text_muted)
                                        .child(s.sites_default_zoom_description),
                                ),
                        ),
                )
                .child(div().flex_shrink_0().child(zoom_select))
        },
    )
    .top_gap_px(10.0)
    .fast(true)
}

#[expect(
    clippy::too_many_arguments,
    reason = "site settings renderer receives flat permissions state, palette, and callbacks"
)]
fn render_devices_defaults_card(
    palette: &UiPalette,
    language: Language,
    devices_perms: Vec<SitePermission>,
    site_permissions: &SitePermissions,
    select_state: &SelectState,
    on_toggle_select: &ToggleSiteSelectHandler,
    on_dismiss_select: &DismissSiteSelectHandler,
    on_set_default_permission: &SetDefaultPermissionHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let mut card = div()
        .w_full()
        .mt(px(10.0))
        .rounded(px(10.0))
        .bg(palette.card_bg)
        .border_1()
        .border_color(palette.card_border)
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(px(16.0))
                .pt(px(12.0))
                .pb(px(6.0))
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(palette.text_secondary)
                .child(SitePermissionGroup::DevicesAndPrivacy.title(language)),
        );

    let sel_ctx = SelectRenderCtx {
        palette,
        language,
        select_state,
        on_toggle_select,
        on_dismiss_select,
    };
    for perm in devices_perms {
        let current_policy = site_permissions.default_policy(perm);
        let select = build_default_permission_select(
            &sel_ctx,
            perm,
            current_policy,
            on_set_default_permission,
        );
        card = card
            .child(Divider::dialog().palette(palette))
            .child(build_permission_row(perm, language, &palette, select, 15.0));
    }
    card
}

#[expect(
    clippy::too_many_arguments,
    reason = "site settings renderer receives flat permissions state, palette, and callbacks"
)]
fn render_collapsible_default_group(
    group: SitePermissionGroup,
    group_perms: Vec<SitePermission>,
    expanded: bool,
    palette: &UiPalette,
    language: Language,
    site_permissions: SitePermissions,
    select_state: SelectState,
    on_toggle_select: ToggleSiteSelectHandler,
    on_dismiss_select: DismissSiteSelectHandler,
    on_set_default_permission: SetDefaultPermissionHandler,
    on_toggle_group: ToggleDefaultGroupExpandedHandler,
) -> impl IntoElement + use<> {
    let palette = *palette;
    let custom_count = site_permissions.custom_defaults_count_in_group(group);
    let badge = if custom_count > 0 {
        format!("{} · {custom_count}", group_perms.len())
    } else {
        group_perms.len().to_string()
    };
    let disc = DisclosureCard::new(
        SharedString::from(format!("settings-sites-group-{}", group.id_suffix())),
        group.title(language),
        expanded,
    )
    .badge(badge)
    .palette(palette)
    .on_toggle(move |_, win, cx| on_toggle_group(&group, win, cx))
    .body_fn(move || {
        let mut list = div().w_full().flex().flex_col();
        let sel_ctx = SelectRenderCtx {
            palette,
            language,
            select_state: &select_state,
            on_toggle_select: &on_toggle_select,
            on_dismiss_select: &on_dismiss_select,
        };
        for (idx, &perm) in group_perms.iter().enumerate() {
            if idx > 0 {
                list = list.child(Divider::dialog().palette(palette));
            }
            let current_policy = site_permissions.default_policy(perm);
            let select = build_default_permission_select(
                &sel_ctx,
                perm,
                current_policy,
                &on_set_default_permission,
            );
            list = list.child(build_permission_row(perm, language, &palette, select, 15.0));
        }
        list
    });
    div().w_full().mt(px(10.0)).child(disc)
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat site-overrides section visibility and state flags"
)]
struct SitesOverridesSection {
    palette: UiPalette,
    language: Language,
    is_searching: bool,
    show_sites_group: bool,
    top_gap: f32,
    has_any_saved_sites: bool,
    has_visible_site_cards: bool,
    all_origins: Vec<String>,
    live_origins: HashSet<String>,
    matched_set: HashSet<String>,
    site_permissions: SitePermissions,
    site_favicons: HashMap<String, Arc<RenderImage>>,
    select_state: SelectState,
    add_site: SiteAddInputView,
    expanded_site_origins: HashSet<String>,
    entering_site_origins: HashSet<String>,
    closing_sites: HashMap<String, ClosingSiteCardSnapshot>,
    settled_closed_sites: Rc<RefCell<Vec<String>>>,
    entering_site_perms: HashSet<(String, SitePermission)>,
    closing_site_perms: HashMap<(String, SitePermission), PermissionDecision>,
    settled_closed_site_perms: Rc<RefCell<Vec<(String, SitePermission)>>>,
    entering_site_zoom: HashSet<String>,
    closing_site_zoom: HashMap<String, u16>,
    settled_closed_site_zoom: Rc<RefCell<Vec<String>>>,
    handlers: SiteCardHandlers,
    on_clear_all: ClearAllSitePermissionsHandler,
    on_toggle_add: Rc<ClickHandler>,
    on_add_mouse: Rc<TextInputMouseDownHandler>,
    on_clear_add: Rc<ClickHandler>,
    on_submit_add: Rc<ClickHandler>,
}

impl SitesOverridesSection {
    fn build_card_collapse(&self, origin: &str) -> impl IntoElement {
        let is_closing = !self.live_origins.contains(origin);
        let card_open = !is_closing && (!self.is_searching || self.matched_set.contains(origin));
        let is_entering = self.entering_site_origins.contains(origin);
        let closing_snapshot = is_closing
            .then(|| self.closing_sites.get(origin).cloned())
            .flatten();
        let overrides_map = closing_snapshot.as_ref().map_or_else(
            || {
                self.site_permissions
                    .sites
                    .get(origin)
                    .cloned()
                    .unwrap_or_default()
            },
            |snap| snap.overrides.clone(),
        );
        let active_zoom_override = closing_snapshot.as_ref().map_or_else(
            || self.site_permissions.site_zoom_override(origin),
            |snap| snap.zoom_override,
        );
        let is_expanded = closing_snapshot.as_ref().map_or_else(
            || self.expanded_site_origins.contains(origin),
            |snap| snap.expanded,
        );
        let card_input = SiteCardInput {
            origin: origin.to_string(),
            palette: self.palette,
            language: self.language,
            favicon: self.site_favicons.get(origin).cloned(),
            site_permissions: self.site_permissions.clone(),
            select_state: self.select_state.clone(),
            overrides_map,
            active_zoom_override,
            zoom_entering: !is_closing && self.entering_site_zoom.contains(origin),
            closing_zoom: (!is_closing)
                .then(|| self.closing_site_zoom.get(origin).copied())
                .flatten(),
            settled_zoom_sink: self.settled_closed_site_zoom.clone(),
            entering_perms: if is_closing {
                HashSet::new()
            } else {
                self.entering_site_perms
                    .iter()
                    .filter(|(o, _)| o == origin)
                    .map(|(_, p)| *p)
                    .collect()
            },
            closing_perms: if is_closing {
                BTreeMap::new()
            } else {
                self.closing_site_perms
                    .iter()
                    .filter(|((o, _), _)| o == origin)
                    .map(|((_, p), d)| (*p, *d))
                    .collect()
            },
            settled_perms_sink: self.settled_closed_site_perms.clone(),
            is_expanded,
            handlers: if is_closing {
                SiteCardHandlers::noop()
            } else {
                self.handlers.clone()
            },
        };

        let mut card_collapse = AnimatedCollapse::new(
            SharedString::from(format!("site-card-collapse-{origin}")),
            card_open,
            move || card_input.render_card(),
        )
        .top_gap_px(10.0)
        .animate_on_mount(is_entering);

        if is_closing {
            let sink = self.settled_closed_sites.clone();
            let closed_origin = origin.to_string();
            card_collapse = card_collapse.on_settled_closed(move || {
                sink.borrow_mut().push(closed_origin);
            });
        }
        card_collapse
    }

    fn render(self) -> impl IntoElement {
        let show_sites_group = self.show_sites_group;
        let top_gap = self.top_gap;
        AnimatedCollapse::new(
            "settings-sites-overrides-group",
            show_sites_group,
            move || {
                let palette = self.palette;
                let s = self.language.strings();
                let mut sites_group = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(render_sites_overrides_header(
                        &palette,
                        self.language,
                        self.is_searching,
                        self.has_any_saved_sites,
                        self.on_toggle_add.clone(),
                        self.on_clear_all.clone(),
                    ))
                    .child(render_add_site_form(
                        &palette,
                        self.language,
                        self.is_searching,
                        self.add_site.clone(),
                        self.on_add_mouse.clone(),
                        self.on_clear_add.clone(),
                        self.on_submit_add.clone(),
                        self.on_toggle_add.clone(),
                    ))
                    .child(
                        AnimatedCollapse::new(
                            "settings-sites-empty-collapse",
                            !self.has_visible_site_cards,
                            move || {
                                div()
                                    .w_full()
                                    .px(px(16.0))
                                    .py(px(16.0))
                                    .rounded(px(10.0))
                                    .bg(palette.card_bg)
                                    .border_1()
                                    .border_color(palette.card_border)
                                    .text_size(px(14.0))
                                    .line_height(px(20.0))
                                    .text_color(palette.text_muted)
                                    .child(s.sites_permissions_empty)
                            },
                        )
                        .top_gap_px(10.0),
                    );

                for origin in &self.all_origins {
                    sites_group = sites_group.child(self.build_card_collapse(origin));
                }
                sites_group
            },
        )
        .top_gap_px(top_gap)
        .fast(true)
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat site-defaults section visibility and state flags"
)]
struct SitesDefaultsSection {
    palette: UiPalette,
    language: Language,
    is_searching: bool,
    has_defaults: bool,
    show_default_zoom: bool,
    has_custom_defaults: bool,
    top_gap: f32,
    site_permissions: SitePermissions,
    select_state: SelectState,
    matched_default_permissions: Vec<SitePermission>,
    expanded_default_groups: HashSet<SitePermissionGroup>,
    on_toggle_select: ToggleSiteSelectHandler,
    on_dismiss_select: DismissSiteSelectHandler,
    on_set_default_permission: SetDefaultPermissionHandler,
    on_set_default_zoom: SetDefaultZoomHandler,
    on_reset_default_permissions: ResetDefaultPermissionsHandler,
    on_toggle_default_group_expanded: ToggleDefaultGroupExpandedHandler,
}

impl SitesDefaultsSection {
    fn render_header(&self) -> impl IntoElement {
        let palette = self.palette;
        let s = self.language.strings();
        let on_reset = self.on_reset_default_permissions.clone();
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(SectionHeader::new(s.sites_default_permissions_heading).palette(palette))
            .child(AnimatedHorizontalReveal::new(
                "settings-sites-reset-defaults-reveal",
                self.has_custom_defaults,
                move || {
                    Button::new(
                        "settings-sites-reset-defaults",
                        s.sites_permissions_reset_defaults,
                    )
                    .palette(palette)
                    .size(ButtonSize::Md)
                    .variant(ButtonVariant::Secondary)
                    .icon(IconGlyph::RotateCw)
                    .danger_on_hover()
                    .on_click(move |ev, win, cx| on_reset(ev, win, cx))
                },
            ))
    }

    fn render(self) -> impl IntoElement {
        let has_defaults = self.has_defaults;
        let top_gap = self.top_gap;
        AnimatedCollapse::new("settings-sites-defaults-group", has_defaults, move || {
            let palette = self.palette;
            let s = self.language.strings();
            let mut defaults_section = div()
                .w_full()
                .flex()
                .flex_col()
                .child(self.render_header())
                .child(render_default_zoom_card(
                    &palette,
                    self.language,
                    self.show_default_zoom,
                    self.site_permissions.default_zoom(),
                    self.select_state.clone(),
                    self.on_toggle_select.clone(),
                    self.on_dismiss_select.clone(),
                    self.on_set_default_zoom.clone(),
                ));

            let devices_perms: Vec<SitePermission> = self
                .matched_default_permissions
                .iter()
                .copied()
                .filter(|p| p.group() == SitePermissionGroup::DevicesAndPrivacy)
                .collect();
            if !devices_perms.is_empty() {
                defaults_section = defaults_section.child(render_devices_defaults_card(
                    &palette,
                    self.language,
                    devices_perms,
                    &self.site_permissions,
                    &self.select_state,
                    &self.on_toggle_select,
                    &self.on_dismiss_select,
                    &self.on_set_default_permission,
                ));
            }

            for &group in &[
                SitePermissionGroup::MediaAndWindows,
                SitePermissionGroup::NetworkAndData,
                SitePermissionGroup::ContentAndAdvanced,
            ] {
                let group_perms: Vec<SitePermission> = self
                    .matched_default_permissions
                    .iter()
                    .copied()
                    .filter(|p| p.group() == group)
                    .collect();
                if group_perms.is_empty() {
                    continue;
                }
                let expanded = self.is_searching || self.expanded_default_groups.contains(&group);
                defaults_section = defaults_section.child(render_collapsible_default_group(
                    group,
                    group_perms,
                    expanded,
                    &palette,
                    self.language,
                    self.site_permissions.clone(),
                    self.select_state.clone(),
                    self.on_toggle_select.clone(),
                    self.on_dismiss_select.clone(),
                    self.on_set_default_permission.clone(),
                    self.on_toggle_default_group_expanded.clone(),
                ));
            }

            defaults_section.child(
                div()
                    .w_full()
                    .mt(px(10.0))
                    .child(CaptionText::new(s.sites_default_permissions_hint).palette(palette)),
            )
        })
        .top_gap_px(top_gap)
        .fast(true)
    }
}

struct SiteOriginsState {
    all_origins: Vec<String>,
    live_origins: HashSet<String>,
    matched_set: HashSet<String>,
    has_visible_site_cards: bool,
}

fn compute_site_origins_state(
    site_permissions: &SitePermissions,
    added_empty_sites: &[String],
    matched_site_origins: Vec<String>,
    closing_sites: &HashMap<String, ClosingSiteCardSnapshot>,
    is_searching: bool,
) -> SiteOriginsState {
    let mut live_origins: HashSet<String> =
        site_permissions.all_site_origins().into_iter().collect();
    for origin in added_empty_sites {
        live_origins.insert(origin.clone());
    }
    let mut matched_set: HashSet<String> = matched_site_origins.into_iter().collect();
    if !is_searching {
        for origin in added_empty_sites {
            matched_set.insert(origin.clone());
        }
    }
    let mut all_origins_set: BTreeSet<String> = live_origins.iter().cloned().collect();
    for origin in closing_sites.keys() {
        all_origins_set.insert(origin.clone());
    }
    let all_origins: Vec<String> = all_origins_set.into_iter().collect();
    let has_visible_site_cards = all_origins.iter().any(|origin| {
        live_origins.contains(origin) && (!is_searching || matched_set.contains(origin))
    });
    SiteOriginsState {
        all_origins,
        live_origins,
        matched_set,
        has_visible_site_cards,
    }
}

pub(super) fn render_sites_settings_section(
    data: SitesSettingsSectionData,
    actions: SitesSettingsSectionActions,
) -> impl IntoElement {
    let has_defaults = data.show_default_zoom || !data.matched_default_permissions.is_empty();
    let has_any_saved_sites =
        data.site_permissions.has_any_site_rules() || !data.added_empty_sites.is_empty();
    let has_custom_defaults = data.site_permissions.has_custom_defaults();
    let origins = compute_site_origins_state(
        &data.site_permissions,
        &data.added_empty_sites,
        data.matched_site_origins,
        &data.closing_sites,
        data.is_searching,
    );

    let overrides_section = SitesOverridesSection {
        palette: data.palette,
        language: data.language,
        is_searching: data.is_searching,
        show_sites_group: data.show_sites_group,
        top_gap: if data.is_anonymous { 22.0 } else { 0.0 },
        has_any_saved_sites,
        has_visible_site_cards: origins.has_visible_site_cards,
        all_origins: origins.all_origins,
        live_origins: origins.live_origins,
        matched_set: origins.matched_set,
        site_permissions: data.site_permissions.clone(),
        site_favicons: data.site_favicons,
        select_state: data.select_state.clone(),
        add_site: data.add_site,
        expanded_site_origins: data.expanded_site_origins,
        entering_site_origins: data.entering_site_origins,
        closing_sites: data.closing_sites,
        settled_closed_sites: data.settled_closed_sites,
        entering_site_perms: data.entering_site_perms,
        closing_site_perms: data.closing_site_perms,
        settled_closed_site_perms: data.settled_closed_site_perms,
        entering_site_zoom: data.entering_site_zoom,
        closing_site_zoom: data.closing_site_zoom,
        settled_closed_site_zoom: data.settled_closed_site_zoom,
        handlers: SiteCardHandlers {
            toggle_select: actions.toggle_select.clone(),
            dismiss_select: actions.dismiss_select.clone(),
            set_site_permission: actions.set_site_permission,
            set_site_zoom: actions.set_site_zoom,
            remove_site: actions.remove_site_permissions,
            toggle_expanded: actions.toggle_site_expanded,
        },
        on_clear_all: actions.request_clear_all_site_permissions,
        on_toggle_add: Rc::new(actions.toggle_add_site_form),
        on_add_mouse: Rc::new(actions.add_site_mouse_down),
        on_clear_add: Rc::new(actions.clear_add_site),
        on_submit_add: Rc::new(actions.submit_add_site),
    };

    let defaults_section = SitesDefaultsSection {
        palette: data.palette,
        language: data.language,
        is_searching: data.is_searching,
        has_defaults,
        show_default_zoom: data.show_default_zoom,
        has_custom_defaults,
        top_gap: if data.show_sites_group || data.is_anonymous {
            22.0
        } else {
            0.0
        },
        site_permissions: data.site_permissions,
        select_state: data.select_state,
        matched_default_permissions: data.matched_default_permissions,
        expanded_default_groups: data.expanded_default_groups,
        on_toggle_select: actions.toggle_select,
        on_dismiss_select: actions.dismiss_select,
        on_set_default_permission: actions.set_default_permission,
        on_set_default_zoom: actions.set_default_zoom,
        on_reset_default_permissions: actions.reset_default_permissions,
        on_toggle_default_group_expanded: actions.toggle_default_group_expanded,
    };

    let is_anonymous = data.is_anonymous;
    let palette = data.palette;
    let language = data.language;
    AnimatedCollapse::new("search-section-sites", data.visible, move || {
        let mut root = div().w_full().pb(px(12.0)).flex().flex_col();
        if is_anonymous {
            root = root.child(render_anonymous_sites_banner(&palette, language));
        }
        root.child(overrides_section.render())
            .child(defaults_section.render())
    })
    .fast(true)
}
