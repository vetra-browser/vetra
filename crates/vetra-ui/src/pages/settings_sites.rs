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
    pub on_toggle_select: ToggleSiteSelectHandler,
    pub on_dismiss_select: DismissSiteSelectHandler,
    pub on_set_site_permission: SetSitePermissionHandler,
    pub on_set_site_zoom: SetSiteZoomHandler,
    pub on_remove_site_permissions: RemoveSitePermissionsHandler,
    pub on_request_clear_all_site_permissions: ClearAllSitePermissionsHandler,
    pub on_set_default_permission: SetDefaultPermissionHandler,
    pub on_set_default_zoom: SetDefaultZoomHandler,
    pub on_reset_default_permissions: ResetDefaultPermissionsHandler,
    pub on_toggle_add_site_form: ClickHandler,
    pub on_add_site_mouse_down: TextInputMouseDownHandler,
    pub on_clear_add_site: ClickHandler,
    pub on_submit_add_site: ClickHandler,
    pub on_toggle_site_expanded: ToggleSiteExpandedHandler,
    pub on_toggle_default_group_expanded: ToggleDefaultGroupExpandedHandler,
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

pub(super) fn render_sites_settings_section(
    data: SitesSettingsSectionData,
    actions: SitesSettingsSectionActions,
) -> impl IntoElement {
    let SitesSettingsSectionData {
        palette,
        language,
        is_anonymous,
        is_searching,
        site_permissions,
        site_favicons,
        select_state,
        add_site,
        added_empty_sites,
        expanded_site_origins,
        expanded_default_groups,
        entering_site_origins,
        closing_sites,
        settled_closed_sites,
        entering_site_perms,
        closing_site_perms,
        settled_closed_site_perms,
        entering_site_zoom,
        closing_site_zoom,
        settled_closed_site_zoom,
        visible,
        show_sites_group,
        show_default_zoom,
        matched_site_origins,
        matched_default_permissions,
    } = data;
    let SitesSettingsSectionActions {
        on_toggle_select,
        on_dismiss_select,
        on_set_site_permission,
        on_set_site_zoom,
        on_remove_site_permissions,
        on_request_clear_all_site_permissions,
        on_set_default_permission,
        on_set_default_zoom,
        on_reset_default_permissions,
        on_toggle_add_site_form,
        on_add_site_mouse_down,
        on_clear_add_site,
        on_submit_add_site,
        on_toggle_site_expanded,
        on_toggle_default_group_expanded,
    } = actions;

    let s = language.strings();
    let has_defaults = show_default_zoom || !matched_default_permissions.is_empty();
    let has_any_saved_sites =
        site_permissions.has_any_site_rules() || !added_empty_sites.is_empty();
    let has_custom_defaults = site_permissions.has_custom_defaults();

    let mut live_origins: HashSet<String> =
        site_permissions.all_site_origins().into_iter().collect();
    for origin in &added_empty_sites {
        live_origins.insert(origin.clone());
    }
    let mut matched_set: HashSet<String> = matched_site_origins.into_iter().collect();
    if !is_searching {
        for origin in &added_empty_sites {
            matched_set.insert(origin.clone());
        }
    }
    let mut all_origins: BTreeSet<String> = live_origins.iter().cloned().collect();
    for origin in closing_sites.keys() {
        all_origins.insert(origin.clone());
    }
    let all_origins: Vec<String> = all_origins.into_iter().collect();
    let has_visible_site_cards = all_origins.iter().any(|origin| {
        live_origins.contains(origin) && (!is_searching || matched_set.contains(origin))
    });

    let on_toggle_add = Rc::new(on_toggle_add_site_form);
    let on_add_mouse = Rc::new(on_add_site_mouse_down);
    let on_clear_add = Rc::new(on_clear_add_site);
    let on_submit_add = Rc::new(on_submit_add_site);

    AnimatedCollapse::new("search-section-sites", visible, move || {
        let mut root = div().w_full().pb(px(12.0)).flex().flex_col();

        if is_anonymous {
            root = root.child(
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
                    ),
            );
        }

        let sites_group_top_gap = if is_anonymous { 22.0 } else { 0.0 };
        let site_permissions_for_sites = site_permissions.clone();
        let select_state_for_sites = select_state.clone();
        let on_toggle_sel_for_sites = on_toggle_select.clone();
        let on_dismiss_sel_for_sites = on_dismiss_select.clone();
        let on_set_site_for_sites = on_set_site_permission.clone();
        let on_set_site_zoom_for_sites = on_set_site_zoom.clone();
        let on_remove_for_sites = on_remove_site_permissions.clone();
        let on_clear_all_for_sites = on_request_clear_all_site_permissions.clone();
        let on_toggle_exp_for_sites = on_toggle_site_expanded.clone();
        let on_toggle_add_for_sites = on_toggle_add.clone();
        let on_add_mouse_for_sites = on_add_mouse.clone();
        let on_clear_add_for_sites = on_clear_add.clone();
        let on_submit_add_for_sites = on_submit_add.clone();
        let add_site_for_sites = add_site.clone();

        root = root.child(
            AnimatedCollapse::new(
                "settings-sites-overrides-group",
                show_sites_group,
                move || {
                    let cb_add = on_toggle_add_for_sites.clone();
                    let on_clear = on_clear_all_for_sites.clone();
                    let header_actions = div()
                        .flex()
                        .items_center()
                        .child(AnimatedHorizontalReveal::new(
                            "settings-sites-add-toggle-reveal",
                            !is_searching,
                            move || {
                                Button::new(
                                    "settings-sites-add-toggle",
                                    s.sites_permissions_add_site,
                                )
                                .palette(palette)
                                .size(ButtonSize::Md)
                                .variant(ButtonVariant::Secondary)
                                .icon(IconGlyph::Plus)
                                .on_click(move |ev, win, cx| cb_add(ev, win, cx))
                            },
                        ))
                        .child(
                            AnimatedHorizontalReveal::new(
                                "settings-sites-clear-all-reveal",
                                has_any_saved_sites,
                                move || {
                                    Button::new(
                                        "settings-sites-clear-all",
                                        s.sites_permissions_clear_all,
                                    )
                                    .palette(palette)
                                    .size(ButtonSize::Md)
                                    .variant(ButtonVariant::Secondary)
                                    .icon(IconGlyph::Trash2)
                                    .danger_on_hover()
                                    .on_click(move |ev, win, cx| on_clear(ev, win, cx))
                                },
                            )
                            .leading_gap_px(if !is_searching {
                                8.0
                            } else {
                                0.0
                            }),
                        );

                    let header_row = div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(SectionHeader::new(s.sites_permissions_heading).palette(palette))
                        .child(header_actions);

                    let mut sites_group = div().w_full().flex().flex_col().child(header_row);

                    // Collapsible "Add site" form
                    let add_site_view = add_site_for_sites.clone();
                    let add_mouse_cb = on_add_mouse_for_sites.clone();
                    let add_clear_cb = on_clear_add_for_sites.clone();
                    let add_submit_cb = on_submit_add_for_sites.clone();
                    let add_close_cb = on_toggle_add_for_sites.clone();
                    sites_group = sites_group.child(
                        AnimatedCollapse::new(
                            "settings-sites-add-form-collapse",
                            add_site_for_sites.open && !is_searching,
                            move || {
                                let m_cb = add_mouse_cb.clone();
                                let c_cb = add_clear_cb.clone();
                                let s_cb = add_submit_cb.clone();
                                let x_cb = add_close_cb.clone();
                                let mut field = TextField::new(
                                    "settings-sites-add-input",
                                    add_site_view.value.clone(),
                                )
                                .placeholder(s.sites_permissions_add_placeholder)
                                .leading_icon(IconGlyph::Globe)
                                .surface_control(true)
                                .invalid(add_site_view.invalid)
                                .focused(add_site_view.focused)
                                .cursor(add_site_view.cursor)
                                .selection(add_site_view.selection.clone())
                                .caret_active_at(add_site_view.caret_active_at)
                                .text_metrics(
                                    add_site_view.text_line.clone(),
                                    add_site_view.text_origin_x.clone(),
                                )
                                .palette(palette)
                                .on_mouse_down(move |ev, win, cx| m_cb(ev, win, cx));
                                if !add_site_view.value.is_empty() {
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
                                                Button::new(
                                                    "settings-sites-add-submit",
                                                    s.sites_permissions_add_confirm,
                                                )
                                                .palette(palette)
                                                .size(ButtonSize::Lg)
                                                .variant(ButtonVariant::Primary)
                                                .on_click(move |ev, win, cx| s_cb(ev, win, cx)),
                                            )
                                            .child(
                                                IconButton::new(
                                                    "settings-sites-add-cancel",
                                                    IconGlyph::Close,
                                                )
                                                .palette(palette)
                                                .box_size(34.0)
                                                .icon_size(15.0)
                                                .ghost()
                                                .tooltip(s.tooltip_close)
                                                .on_click(move |ev, win, cx| x_cb(ev, win, cx)),
                                            ),
                                    );

                                if add_site_view.invalid {
                                    box_col = box_col.child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(palette.danger_text)
                                            .child(s.sites_permissions_add_invalid),
                                    );
                                }
                                box_col
                            },
                        )
                        .top_gap_px(10.0)
                        .fast(true),
                    );

                    // Animated empty-state card
                    sites_group = sites_group.child(
                        AnimatedCollapse::new(
                            "settings-sites-empty-collapse",
                            !has_visible_site_cards,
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

                    for origin in &all_origins {
                        let is_closing = !live_origins.contains(origin);
                        let card_open =
                            !is_closing && (!is_searching || matched_set.contains(origin));
                        let is_entering = entering_site_origins.contains(origin);
                        let closing_snapshot = if is_closing {
                            closing_sites.get(origin).cloned()
                        } else {
                            None
                        };
                        let overrides_map: BTreeMap<SitePermission, PermissionDecision> =
                            if let Some(ref snap) = closing_snapshot {
                                snap.overrides.clone()
                            } else {
                                site_permissions_for_sites
                                    .sites
                                    .get(origin)
                                    .cloned()
                                    .unwrap_or_default()
                            };
                        let active_zoom_override: Option<u16> =
                            if let Some(ref snap) = closing_snapshot {
                                snap.zoom_override
                            } else {
                                site_permissions_for_sites.site_zoom_override(origin)
                            };
                        let zoom_entering_for_card =
                            !is_closing && entering_site_zoom.contains(origin);
                        let closing_zoom_for_card: Option<u16> = if is_closing {
                            None
                        } else {
                            closing_site_zoom.get(origin).copied()
                        };
                        let settled_zoom_sink = settled_closed_site_zoom.clone();
                        let is_expanded = if let Some(ref snap) = closing_snapshot {
                            snap.expanded
                        } else {
                            expanded_site_origins.contains(origin)
                        };

                        let origin_str = origin.clone();
                        let favicon = site_favicons.get(origin).cloned();
                        let site_perms_card = site_permissions_for_sites.clone();
                        let select_state_card = select_state_for_sites.clone();
                        let entering_perms_for_card: HashSet<SitePermission> = if is_closing {
                            HashSet::new()
                        } else {
                            entering_site_perms
                                .iter()
                                .filter(|(o, _)| o == origin)
                                .map(|(_, p)| *p)
                                .collect()
                        };
                        let closing_perms_for_card: BTreeMap<SitePermission, PermissionDecision> =
                            if is_closing {
                                BTreeMap::new()
                            } else {
                                closing_site_perms
                                    .iter()
                                    .filter(|((o, _), _)| o == origin)
                                    .map(|((_, p), d)| (*p, *d))
                                    .collect()
                            };
                        let settled_perms_sink = settled_closed_site_perms.clone();
                        let on_toggle_sel_card: ToggleSiteSelectHandler = if is_closing {
                            Rc::new(|_, _, _| {})
                        } else {
                            on_toggle_sel_for_sites.clone()
                        };
                        let on_dismiss_sel_card: DismissSiteSelectHandler = if is_closing {
                            Rc::new(|_, _, _| {})
                        } else {
                            on_dismiss_sel_for_sites.clone()
                        };
                        let on_set_site_card: SetSitePermissionHandler = if is_closing {
                            Rc::new(|_, _, _| {})
                        } else {
                            on_set_site_for_sites.clone()
                        };
                        let on_set_zoom_card: SetSiteZoomHandler = if is_closing {
                            Rc::new(|_, _, _| {})
                        } else {
                            on_set_site_zoom_for_sites.clone()
                        };
                        let on_remove_card: RemoveSitePermissionsHandler = if is_closing {
                            Rc::new(|_, _, _| {})
                        } else {
                            on_remove_for_sites.clone()
                        };
                        let on_toggle_exp_card: ToggleSiteExpandedHandler = if is_closing {
                            Rc::new(|_, _, _| {})
                        } else {
                            on_toggle_exp_for_sites.clone()
                        };

                        let mut card_collapse = AnimatedCollapse::new(
                            SharedString::from(format!("site-card-collapse-{origin}")),
                            card_open,
                            move || {
                                let display_origin =
                                    format_permission_origin_for_display(&origin_str);
                                let remove_origin = origin_str.clone();

                                let leading_icon = if let Some(fav) = favicon {
                                    img(fav)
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

                                let mut card = div()
                                    .w_full()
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
                                                    SharedString::from(format!(
                                                        "site-perm-remove-{origin_str}"
                                                    )),
                                                    IconGlyph::Trash2,
                                                )
                                                .palette(palette)
                                                .box_size(28.0)
                                                .icon_size(14.0)
                                                .ghost()
                                                .danger_on_hover()
                                                .tooltip(s.tooltip_remove)
                                                .on_click(move |_, win, cx| {
                                                    on_remove_card(&remove_origin, win, cx);
                                                }),
                                            ),
                                    );

                                // Active explicit page zoom override for this site (plus collapsing row)
                                if let Some(shown_zoom) =
                                    active_zoom_override.or(closing_zoom_for_card)
                                {
                                    let zoom_closing = active_zoom_override.is_none();
                                    let zoom_entering = !zoom_closing && zoom_entering_for_card;
                                    let global_def_zoom = site_perms_card.default_zoom();
                                    let row_origin = origin_str.clone();
                                    let row_select_state = select_state_card.clone();
                                    let row_on_toggle: ToggleSiteSelectHandler = if zoom_closing {
                                        Rc::new(|_, _, _| {})
                                    } else {
                                        on_toggle_sel_card.clone()
                                    };
                                    let row_on_dismiss: DismissSiteSelectHandler = if zoom_closing {
                                        Rc::new(|_, _, _| {})
                                    } else {
                                        on_dismiss_sel_card.clone()
                                    };
                                    let row_on_set_zoom: SetSiteZoomHandler = if zoom_closing {
                                        Rc::new(|_, _, _| {})
                                    } else {
                                        on_set_zoom_card.clone()
                                    };

                                    let mut zoom_collapse = AnimatedCollapse::new(
                                        SharedString::from(format!(
                                            "site-zoom-override-{origin_str}"
                                        )),
                                        !zoom_closing,
                                        move || {
                                            let sel_ctx = SelectRenderCtx {
                                                palette,
                                                language,
                                                select_state: &row_select_state,
                                                on_toggle_select: &row_on_toggle,
                                                on_dismiss_select: &row_on_dismiss,
                                            };
                                            let select = build_site_zoom_select(
                                                &sel_ctx,
                                                &row_origin,
                                                Some(shown_zoom),
                                                global_def_zoom,
                                                &row_on_set_zoom,
                                            );
                                            div()
                                                .w_full()
                                                .flex()
                                                .flex_col()
                                                .child(Divider::dialog().palette(palette))
                                                .child(build_site_zoom_row(
                                                    language, &palette, select, 14.0,
                                                ))
                                        },
                                    )
                                    .animate_on_mount(zoom_entering);

                                    if zoom_closing {
                                        let sink = settled_zoom_sink.clone();
                                        let closed_origin = origin_str.clone();
                                        zoom_collapse = zoom_collapse.on_settled_closed(move || {
                                            sink.borrow_mut().push(closed_origin);
                                        });
                                    }

                                    card = card.child(zoom_collapse);
                                }

                                // Active explicit overrides for this site (plus collapsing rows)
                                let mut all_override_perms: BTreeSet<SitePermission> =
                                    overrides_map.keys().copied().collect();
                                for &perm in closing_perms_for_card.keys() {
                                    all_override_perms.insert(perm);
                                }
                                for perm in all_override_perms {
                                    let perm_closing = !overrides_map.contains_key(&perm);
                                    let Some(decision) = overrides_map
                                        .get(&perm)
                                        .copied()
                                        .or_else(|| closing_perms_for_card.get(&perm).copied())
                                    else {
                                        continue;
                                    };
                                    let perm_entering =
                                        !perm_closing && entering_perms_for_card.contains(&perm);
                                    let global_def =
                                        site_perms_card.default_policy(perm).to_decision();
                                    let row_origin = origin_str.clone();
                                    let row_select_state = select_state_card.clone();
                                    let row_on_toggle: ToggleSiteSelectHandler = if perm_closing {
                                        Rc::new(|_, _, _| {})
                                    } else {
                                        on_toggle_sel_card.clone()
                                    };
                                    let row_on_dismiss: DismissSiteSelectHandler = if perm_closing
                                    {
                                        Rc::new(|_, _, _| {})
                                    } else {
                                        on_dismiss_sel_card.clone()
                                    };
                                    let row_on_set: SetSitePermissionHandler = if perm_closing {
                                        Rc::new(|_, _, _| {})
                                    } else {
                                        on_set_site_card.clone()
                                    };

                                    let mut row_collapse = AnimatedCollapse::new(
                                        SharedString::from(format!(
                                            "site-perm-override-{origin_str}-{}",
                                            perm.config_key()
                                        )),
                                        !perm_closing,
                                        move || {
                                            let sel_ctx = SelectRenderCtx {
                                                palette,
                                                language,
                                                select_state: &row_select_state,
                                                on_toggle_select: &row_on_toggle,
                                                on_dismiss_select: &row_on_dismiss,
                                            };
                                            let select = build_site_permission_select(
                                                &sel_ctx,
                                                &row_origin,
                                                perm,
                                                Some(decision),
                                                global_def,
                                                &row_on_set,
                                            );
                                            div()
                                                .w_full()
                                                .flex()
                                                .flex_col()
                                                .child(Divider::dialog().palette(palette))
                                                .child(build_permission_row(
                                                    perm, language, &palette, select, 14.0,
                                                ))
                                        },
                                    )
                                    .animate_on_mount(perm_entering);

                                    if perm_closing {
                                        let sink = settled_perms_sink.clone();
                                        let closed_origin = origin_str.clone();
                                        row_collapse = row_collapse.on_settled_closed(move || {
                                            sink.borrow_mut().push((closed_origin, perm));
                                        });
                                    }

                                    card = card.child(row_collapse);
                                }

                                // Expandable "All permissions for this site" drawer
                                let toggle_origin = origin_str.clone();
                                let chevron = if is_expanded {
                                    IconGlyph::ChevronUp
                                } else {
                                    IconGlyph::ChevronDown
                                };
                                let origin_for_body = origin_str.clone();
                                let overrides_for_body = overrides_map.clone();
                                let perms_for_body = site_perms_card.clone();
                                let select_state_body = select_state_card.clone();
                                let on_toggle_sel_body = on_toggle_sel_card.clone();
                                let on_dismiss_sel_body = on_dismiss_sel_card.clone();
                                let on_set_site_body = on_set_site_card.clone();
                                let on_set_zoom_body = on_set_zoom_card.clone();
                                let has_custom_zoom_for_body = active_zoom_override.is_some();

                                card = card
                                    .child(Divider::dialog().palette(palette))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "site-perm-expand-{origin_str}"
                                            )))
                                            .w_full()
                                            .px(px(16.0))
                                            .py(px(9.0))
                                            .rounded_b(if is_expanded { px(0.0) } else { px(9.0) })
                                            .hover(move |st| st.bg(palette.control_hover_bg))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(10.0))
                                            .on_click(move |_, win, cx| {
                                                on_toggle_exp_card(&toggle_origin, win, cx);
                                            })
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
                                            ),
                                    )
                                    .child(AnimatedCollapse::new(
                                        SharedString::from(format!(
                                            "site-perm-all-collapse-{origin_str}"
                                        )),
                                        is_expanded,
                                        move || {
                                            let mut all_col = div().w_full().flex().flex_col();
                                            {
                                                let zoom_in_drawer = !has_custom_zoom_for_body;
                                                let row_origin = origin_for_body.clone();
                                                let row_select_state = select_state_body.clone();
                                                let row_on_toggle = on_toggle_sel_body.clone();
                                                let row_on_dismiss = on_dismiss_sel_body.clone();
                                                let row_on_set_zoom = on_set_zoom_body.clone();
                                                let global_def_zoom = perms_for_body.default_zoom();
                                                all_col = all_col.child(AnimatedCollapse::new(
                                                    SharedString::from(format!(
                                                        "site-zoom-drawer-row-{origin_for_body}"
                                                    )),
                                                    zoom_in_drawer,
                                                    move || {
                                                        let sel_ctx = SelectRenderCtx {
                                                            palette,
                                                            language,
                                                            select_state: &row_select_state,
                                                            on_toggle_select: &row_on_toggle,
                                                            on_dismiss_select: &row_on_dismiss,
                                                        };
                                                        let select = build_site_zoom_select(
                                                            &sel_ctx,
                                                            &row_origin,
                                                            None,
                                                            global_def_zoom,
                                                            &row_on_set_zoom,
                                                        );
                                                        div()
                                                            .w_full()
                                                            .flex()
                                                            .flex_col()
                                                            .child(
                                                                Divider::dialog().palette(palette),
                                                            )
                                                            .child(build_site_zoom_row(
                                                                language, &palette, select, 14.0,
                                                            ))
                                                    },
                                                ));
                                            }
                                            for &group in SitePermissionGroup::ALL {
                                                let group_all_perms: Vec<SitePermission> =
                                                    SitePermission::ALL
                                                        .iter()
                                                        .copied()
                                                        .filter(|&p| p.group() == group)
                                                        .collect();
                                                let group_has_defaults = group_all_perms
                                                    .iter()
                                                    .any(|p| !overrides_for_body.contains_key(p));

                                                all_col = all_col.child(AnimatedCollapse::new(
                                                    SharedString::from(format!(
                                                        "site-perm-drawer-grp-{origin_for_body}-{}",
                                                        group.id_suffix()
                                                    )),
                                                    group_has_defaults,
                                                    move || {
                                                        div()
                                                            .w_full()
                                                            .flex()
                                                            .flex_col()
                                                            .child(
                                                                Divider::dialog().palette(palette),
                                                            )
                                                            .child(
                                                                div()
                                                                    .w_full()
                                                                    .px(px(16.0))
                                                                    .pt(px(10.0))
                                                                    .pb(px(4.0))
                                                                    .text_size(px(12.0))
                                                                    .font_weight(
                                                                        gpui::FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(palette.text_muted)
                                                                    .child(group.title(language)),
                                                            )
                                                    },
                                                ));

                                                for perm in group_all_perms {
                                                    let in_drawer =
                                                        !overrides_for_body.contains_key(&perm);
                                                    let row_origin = origin_for_body.clone();
                                                    let row_select_state =
                                                        select_state_body.clone();
                                                    let row_on_toggle = on_toggle_sel_body.clone();
                                                    let row_on_dismiss =
                                                        on_dismiss_sel_body.clone();
                                                    let row_on_set = on_set_site_body.clone();
                                                    let global_def = perms_for_body
                                                        .default_policy(perm)
                                                        .to_decision();

                                                    all_col = all_col.child(AnimatedCollapse::new(
                                                        SharedString::from(format!(
                                                            "site-perm-drawer-row-{origin_for_body}-{}",
                                                            perm.config_key()
                                                        )),
                                                        in_drawer,
                                                        move || {
                                                            let sel_ctx = SelectRenderCtx {
                                                                palette,
                                                                language,
                                                                select_state: &row_select_state,
                                                                on_toggle_select: &row_on_toggle,
                                                                on_dismiss_select: &row_on_dismiss,
                                                            };
                                                            let select =
                                                                build_site_permission_select(
                                                                    &sel_ctx,
                                                                    &row_origin,
                                                                    perm,
                                                                    None,
                                                                    global_def,
                                                                    &row_on_set,
                                                                );
                                                            build_permission_row(
                                                                perm, language, &palette, select,
                                                                14.0,
                                                            )
                                                        },
                                                    ));
                                                }
                                            }
                                            all_col
                                        },
                                    ));

                                card
                            },
                        )
                        .top_gap_px(10.0)
                        .animate_on_mount(is_entering);

                        if is_closing {
                            let sink = settled_closed_sites.clone();
                            let closed_origin = origin.clone();
                            card_collapse = card_collapse.on_settled_closed(move || {
                                sink.borrow_mut().push(closed_origin);
                            });
                        }

                        sites_group = sites_group.child(card_collapse);
                    }

                    sites_group
                },
            )
            .top_gap_px(sites_group_top_gap)
            .fast(true),
        );

        let defaults_top_gap = if show_sites_group || is_anonymous {
            22.0
        } else {
            0.0
        };
        root = root.child(
            AnimatedCollapse::new("settings-sites-defaults-group", has_defaults, move || {
                let on_reset = on_reset_default_permissions.clone();
                let defaults_header = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(SectionHeader::new(s.sites_default_permissions_heading).palette(palette))
                    .child(AnimatedHorizontalReveal::new(
                        "settings-sites-reset-defaults-reveal",
                        has_custom_defaults,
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
                    ));

                let mut defaults_section = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(defaults_header);

                // Default page zoom card
                {
                    let current_def_zoom = site_permissions.default_zoom();
                    let sel_state_zoom = select_state.clone();
                    let on_toggle_sel_zoom = on_toggle_select.clone();
                    let on_dismiss_sel_zoom = on_dismiss_select.clone();
                    let on_set_def_zoom = on_set_default_zoom.clone();
                    defaults_section = defaults_section.child(
                        AnimatedCollapse::new(
                            "settings-sites-default-zoom-collapse",
                            show_default_zoom,
                            move || {
                                let sel_ctx = SelectRenderCtx {
                                    palette,
                                    language,
                                    select_state: &sel_state_zoom,
                                    on_toggle_select: &on_toggle_sel_zoom,
                                    on_dismiss_select: &on_dismiss_sel_zoom,
                                };
                                let zoom_select = build_default_zoom_select(
                                    &sel_ctx,
                                    current_def_zoom,
                                    &on_set_def_zoom,
                                );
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
                                                            .child(
                                                                s.sites_default_zoom_description,
                                                            ),
                                                    ),
                                            ),
                                    )
                                    .child(div().flex_shrink_0().child(zoom_select))
                            },
                        )
                        .top_gap_px(10.0)
                        .fast(true),
                    );
                }

                // Group 1 (Core & devices): always expanded directly in a card
                let devices_perms: Vec<SitePermission> = matched_default_permissions
                    .iter()
                    .copied()
                    .filter(|p| p.group() == SitePermissionGroup::DevicesAndPrivacy)
                    .collect();
                if !devices_perms.is_empty() {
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
                        select_state: &select_state,
                        on_toggle_select: &on_toggle_select,
                        on_dismiss_select: &on_dismiss_select,
                    };
                    for perm in devices_perms {
                        let current_policy = site_permissions.default_policy(perm);
                        let select = build_default_permission_select(
                            &sel_ctx,
                            perm,
                            current_policy,
                            &on_set_default_permission,
                        );
                        card = card
                            .child(Divider::dialog().palette(palette))
                            .child(build_permission_row(perm, language, &palette, select, 15.0));
                    }
                    defaults_section = defaults_section.child(card);
                }

                // Groups 2, 3, 4: collapsible DisclosureCards (auto-opened while searching)
                for &group in &[
                    SitePermissionGroup::MediaAndWindows,
                    SitePermissionGroup::NetworkAndData,
                    SitePermissionGroup::ContentAndAdvanced,
                ] {
                    let group_perms: Vec<SitePermission> = matched_default_permissions
                        .iter()
                        .copied()
                        .filter(|p| p.group() == group)
                        .collect();
                    if group_perms.is_empty() {
                        continue;
                    }
                    let custom_count = site_permissions.custom_defaults_count_in_group(group);
                    let badge = if custom_count > 0 {
                        format!("{} · {custom_count}", group_perms.len())
                    } else {
                        group_perms.len().to_string()
                    };
                    let expanded = is_searching || expanded_default_groups.contains(&group);
                    let on_toggle_grp = on_toggle_default_group_expanded.clone();
                    let perms_store = site_permissions.clone();
                    let sel_state = select_state.clone();
                    let on_toggle_sel = on_toggle_select.clone();
                    let on_dismiss_sel = on_dismiss_select.clone();
                    let on_set_def = on_set_default_permission.clone();

                    let disc = DisclosureCard::new(
                        SharedString::from(format!("settings-sites-group-{}", group.id_suffix())),
                        group.title(language),
                        expanded,
                    )
                    .badge(badge)
                    .palette(palette)
                    .on_toggle(move |_, win, cx| on_toggle_grp(&group, win, cx))
                    .body_fn(move || {
                        let mut list = div().w_full().flex().flex_col();
                        let sel_ctx = SelectRenderCtx {
                            palette,
                            language,
                            select_state: &sel_state,
                            on_toggle_select: &on_toggle_sel,
                            on_dismiss_select: &on_dismiss_sel,
                        };
                        for (idx, &perm) in group_perms.iter().enumerate() {
                            if idx > 0 {
                                list = list.child(Divider::dialog().palette(palette));
                            }
                            let current_policy = perms_store.default_policy(perm);
                            let select = build_default_permission_select(
                                &sel_ctx,
                                perm,
                                current_policy,
                                &on_set_def,
                            );
                            list = list
                                .child(build_permission_row(perm, language, &palette, select, 15.0));
                        }
                        list
                    });

                    defaults_section =
                        defaults_section.child(div().w_full().mt(px(10.0)).child(disc));
                }

                defaults_section.child(
                    div().w_full().mt(px(10.0)).child(
                        CaptionText::new(s.sites_default_permissions_hint).palette(palette),
                    ),
                )
            })
            .top_gap_px(defaults_top_gap)
            .fast(true),
        );

        root
    })
    .fast(true)
}
