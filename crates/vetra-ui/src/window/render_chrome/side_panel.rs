use super::*;

pub(in crate::window) const SIDE_PANEL_COLLAPSED_WIDTH_PX: f32 = 50.0;
pub(in crate::window) const SIDE_PANEL_ADDRESS_MIN_WIDTH_PX: f32 = 110.0;
pub(in crate::window) const SIDE_PANEL_BUTTON_MIN_WIDTH_PX: f32 = 34.0;
pub(in crate::window) const SIDE_PANEL_COMPACT_BUTTON_WIDTH_PX: f32 = 32.0;
pub(in crate::window) const SIDE_PANEL_WINDOW_CONTROLS_MIN_WIDTH_PX: f32 = 96.0;
pub(in crate::window) const SIDE_PANEL_RESIZE_HANDLE_WIDTH_PX: f32 = 6.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::window) enum SidePanelRow {
    /// Full-width vertical tab strip (`flex_1` vertically).
    TabStrip(usize),
    /// Full-width vertical bookmarks bar list.
    BookmarksBar(usize),
    /// Full-width horizontal separator line.
    Separator(usize),
    /// Vertical fixed or flexible spacer.
    Spacer { item_idx: usize, flexible: bool },
    /// Horizontal row of buttons sharing width equally (`flex_1` each),
    /// or a single button taking full width.
    ButtonRow(Vec<usize>),
    /// Horizontal row containing `AddressBar` (priority remaining width, `flex_1`)
    /// plus optional compact buttons (`flex_shrink_0`) on the same level.
    AddressRow(Vec<usize>),
}

const fn is_block_side_panel_item(item: ToolbarItem) -> bool {
    matches!(
        item,
        ToolbarItem::TabStrip
            | ToolbarItem::BookmarksBar
            | ToolbarItem::Separator
            | ToolbarItem::Spacer
            | ToolbarItem::FlexibleSpacer
    )
}

const fn compact_item_width_px(item: ToolbarItem) -> f32 {
    match item {
        ToolbarItem::WindowControls => SIDE_PANEL_WINDOW_CONTROLS_MIN_WIDTH_PX,
        ToolbarItem::AddressBar => SIDE_PANEL_ADDRESS_MIN_WIDTH_PX,
        _ => SIDE_PANEL_COMPACT_BUTTON_WIDTH_PX,
    }
}

const fn button_row_min_width_px(item: ToolbarItem) -> f32 {
    match item {
        ToolbarItem::WindowControls => SIDE_PANEL_WINDOW_CONTROLS_MIN_WIDTH_PX,
        _ => SIDE_PANEL_BUTTON_MIN_WIDTH_PX,
    }
}

fn pack_button_rows(
    entries: &[(usize, ToolbarItem)],
    avail_width_px: f32,
    gap_px: f32,
    out: &mut Vec<SidePanelRow>,
) {
    let mut current: Vec<usize> = Vec::new();
    let mut current_min_w = 0.0_f32;
    for &(idx, item) in entries {
        let item_w = button_row_min_width_px(item);
        let needed = if current.is_empty() {
            item_w
        } else {
            current_min_w + gap_px + item_w
        };
        if !current.is_empty() && needed > avail_width_px + 0.5 {
            out.push(SidePanelRow::ButtonRow(std::mem::take(&mut current)));
            current_min_w = item_w;
            current.push(idx);
        } else {
            current_min_w = needed;
            current.push(idx);
        }
    }
    if !current.is_empty() {
        out.push(SidePanelRow::ButtonRow(current));
    }
}

fn pack_inline_run(
    run: &[(usize, ToolbarItem)],
    avail_width_px: f32,
    gap_px: f32,
    out: &mut Vec<SidePanelRow>,
) {
    if run.is_empty() {
        return;
    }
    let Some(addr_pos) = run
        .iter()
        .position(|&(_, item)| item == ToolbarItem::AddressBar)
    else {
        pack_button_rows(run, avail_width_px, gap_px, out);
        return;
    };

    let total_min_w: f32 = run
        .iter()
        .enumerate()
        .map(|(i, &(_, item))| compact_item_width_px(item) + if i > 0 { gap_px } else { 0.0 })
        .sum();
    if total_min_w <= avail_width_px + 0.5 {
        out.push(SidePanelRow::AddressRow(
            run.iter().map(|&(idx, _)| idx).collect(),
        ));
        return;
    }

    // Too crowded for all buttons + address bar on one line: keep buttons before
    // the address bar in their own equal-share row(s), give the address bar full
    // priority on its row (keeping trailing buttons on the same line only if they
    // fit alongside the address bar's minimum width), and wrap any overflow after.
    let before = &run[..addr_pos];
    let after = &run[addr_pos + 1..];
    pack_button_rows(before, avail_width_px, gap_px, out);

    let mut addr_row = vec![run[addr_pos].0];
    let mut used_w = SIDE_PANEL_ADDRESS_MIN_WIDTH_PX;
    let mut trailing_start = 0usize;
    for &(idx, item) in after {
        let next_w = used_w + gap_px + compact_item_width_px(item);
        if next_w <= avail_width_px + 0.5 {
            addr_row.push(idx);
            used_w = next_w;
            trailing_start += 1;
        } else {
            break;
        }
    }
    out.push(SidePanelRow::AddressRow(addr_row));
    pack_button_rows(&after[trailing_start..], avail_width_px, gap_px, out);
}

/// Groups a vertical side panel's flat item list into visual rows.
///
/// - When `collapsed` is `true` (favicon-only rail), every visible item gets its own row.
/// - Block items (`TabStrip`, `Separator`, `Spacer`, `FlexibleSpacer`) always occupy
///   their own full-width row.
/// - Consecutive buttons share width equally in a horizontal row (wrapping if crowded).
/// - When `AddressBar` appears alongside buttons, it takes priority width on the same
///   row with compact buttons beside it, or moves to its own full-width row if crowded.
pub(in crate::window) fn pack_side_panel_rows(
    items: &[ToolbarItem],
    visible: &[bool],
    avail_width_px: f32,
    gap_px: f32,
    collapsed: bool,
) -> Vec<SidePanelRow> {
    let mut rows = Vec::new();
    let mut inline_run: Vec<(usize, ToolbarItem)> = Vec::new();

    for (idx, &item) in items.iter().enumerate() {
        if !visible.get(idx).copied().unwrap_or(true) && item != ToolbarItem::BookmarksBar {
            continue;
        }
        if collapsed {
            match item {
                ToolbarItem::TabStrip => rows.push(SidePanelRow::TabStrip(idx)),
                ToolbarItem::BookmarksBar => rows.push(SidePanelRow::BookmarksBar(idx)),
                ToolbarItem::Separator => rows.push(SidePanelRow::Separator(idx)),
                ToolbarItem::Spacer => rows.push(SidePanelRow::Spacer {
                    item_idx: idx,
                    flexible: false,
                }),
                ToolbarItem::FlexibleSpacer => rows.push(SidePanelRow::Spacer {
                    item_idx: idx,
                    flexible: true,
                }),
                ToolbarItem::AddressBar => rows.push(SidePanelRow::AddressRow(vec![idx])),
                _ => rows.push(SidePanelRow::ButtonRow(vec![idx])),
            }
            continue;
        }

        if is_block_side_panel_item(item) {
            pack_inline_run(&inline_run, avail_width_px, gap_px, &mut rows);
            inline_run.clear();
            match item {
                ToolbarItem::TabStrip => rows.push(SidePanelRow::TabStrip(idx)),
                ToolbarItem::BookmarksBar => rows.push(SidePanelRow::BookmarksBar(idx)),
                ToolbarItem::Separator => rows.push(SidePanelRow::Separator(idx)),
                ToolbarItem::Spacer => rows.push(SidePanelRow::Spacer {
                    item_idx: idx,
                    flexible: false,
                }),
                ToolbarItem::FlexibleSpacer => rows.push(SidePanelRow::Spacer {
                    item_idx: idx,
                    flexible: true,
                }),
                _ => {}
            }
        } else {
            inline_run.push((idx, item));
        }
    }

    if !inline_run.is_empty() {
        pack_inline_run(&inline_run, avail_width_px, gap_px, &mut rows);
    }

    rows
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::window) struct HorizontalSeparatorDeviceMetrics {
    pub(in crate::window) box_height: i32,
    pub(in crate::window) line_height: i32,
    pub(in crate::window) vertical_pad: i32,
    pub(in crate::window) horizontal_pad: i32,
}

pub(in crate::window) fn compute_horizontal_separator_device_metrics(
    scale_factor: f32,
) -> HorizontalSeparatorDeviceMetrics {
    let sf = sanitize_scale_factor(scale_factor);
    let line_height = vetra_core::num::f32_to_i32(gpui_round_to_device_px(1.0, sf)).max(1);
    let vertical_pad = vetra_core::num::f32_to_i32(gpui_round_to_device_px(4.0, sf)).max(1);
    let box_height = 2 * vertical_pad + line_height;
    let horizontal_pad = vetra_core::num::f32_to_i32(gpui_round_to_device_px(4.0, sf)).max(1);
    HorizontalSeparatorDeviceMetrics {
        box_height,
        line_height,
        vertical_pad,
        horizontal_pad,
    }
}

pub(in crate::window) fn build_horizontal_separator_box(
    occurrence: usize,
    scale_factor: f32,
    line_color: Hsla,
) -> gpui::Stateful<gpui::Div> {
    let sf = sanitize_scale_factor(scale_factor);
    let m = compute_horizontal_separator_device_metrics(sf);
    let to_logical = |dev: i32| px(vetra_core::num::i32_to_f32(dev) / sf);

    let line = div()
        .id(("nav-hseparator-line", occurrence))
        .w_full()
        .h(to_logical(m.line_height))
        .bg(line_color);
    #[cfg(test)]
    let line = {
        let sel = format!("nav-hseparator-line-{occurrence}");
        line.debug_selector(move || sel.clone())
    };
    div()
        .id(("nav-hseparator", occurrence))
        .relative()
        .w_full()
        .h(to_logical(m.box_height))
        .pt(to_logical(m.vertical_pad))
        .px(to_logical(m.horizontal_pad))
        .rounded(px(4.0))
        .flex()
        .items_start()
        .justify_start()
        .child(line)
}

impl ChromePanelRenderCtx<'_> {
    pub(super) fn render_collapsed_address_bar_button(
        &self,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let st = self.nav_btn_style.clone();
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let on_click = Rc::new(cx.listener(|this, _, window, cx| {
            this.focus_address_bar(window, cx);
        }));
        let btn_border_insets = style_border_widths(&st.base);
        let btn_radius = st.base.border_radius.unwrap_or(6.0);
        let tip_bounds = Rc::new(RefCell::new(None));
        let tip_bounds_probe = tip_bounds.clone();
        let strings = self.window_ref.settings.language.strings();
        let on_hover = VetraWindow::chrome_tooltip_hover_listener(
            "nav-address-collapsed",
            strings.toolbar_item_address_bar,
            self.window_ref
                .chrome_tooltip_shortcut_hint(ShortcutAction::FocusAddressBar),
            tip_bounds,
            cx,
        );
        let customizing = self.customizing;
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;
        let focused = !customizing && self.window_ref.address.focused;

        let btn = InteractiveMotion::new("nav-address-collapsed", move |frame| {
            let on_click_cb = on_click.clone();
            let mut el = apply_animated_interactive_style(
                div()
                    .id("nav-address-collapsed")
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center(),
                &st,
                None,
                frame,
            );
            if customizing {
                el = ChromePanelRenderCtx::<'static>::apply_customizing_button_chrome(
                    el,
                    is_dragged,
                    customize_border,
                    handlers,
                );
            } else {
                el = el
                    .on_hover(on_hover)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
                    .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
                    .on_click(move |ev, win, cx| on_click_cb(ev, win, cx));
            }
            el.child(bounds_probe)
                .child(nav_icon_slot(IconGlyph::Search))
                .when(customizing, |el| {
                    ChromePanelRenderCtx::<'static>::apply_customizing_button_overlays(
                        el,
                        btn_border_insets,
                        btn_radius,
                        item_customize_border,
                        is_dragged,
                        None,
                    )
                })
        })
        .active(focused)
        .hover_spring(self.btn_hover_spring)
        .on_bounds(move |b| *tip_bounds_probe.borrow_mut() = Some(b));

        self.wrap_toolbar_item(
            item_state,
            div().w_full().child(btn).into_any_element(),
            ToolbarSlotFlex::EqualShare,
        )
    }

    pub(super) fn render_vertical_separator_item(
        &self,
        item_state: &ToolbarItemRenderState,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;
        let line_color = self.window_ref.ui_palette().text_muted.opacity(0.35);
        let sep = build_horizontal_separator_box(
            item_state.key.occurrence,
            self.scale_factor,
            line_color,
        )
        .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
        .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
        .when(self.customizing, |el| {
            el.on_mouse_down(gpui::MouseButton::Left, handlers.drag_start)
                .child(customize_outline_overlay(
                    (0.0, 0.0, 0.0, 0.0),
                    4.0,
                    item_customize_border,
                    !is_dragged,
                    Some(customize_border.opacity(if is_dragged { 0.14 } else { 0.06 })),
                ))
        })
        .child(bounds_probe);
        self.wrap_toolbar_item(
            item_state,
            div().w_full().child(sep).into_any_element(),
            ToolbarSlotFlex::Fixed,
        )
    }

    pub(super) fn render_vertical_spacer_item(
        &self,
        item_state: &ToolbarItemRenderState,
        is_flexible: bool,
        cx: &mut Context<VetraWindow>,
    ) -> AnyElement {
        let bounds_probe = self.make_bounds_probe(item_state.key, item_state.visual_dx, None);
        let handlers = self.make_toolbar_drag_handlers(item_state.item_idx, cx);
        let is_dragged = item_state.is_dragged;
        let customize_border = self.customize_border;
        let item_customize_border = item_state.item_customize_border;
        let icon_color = self.window_ref.ui_palette().text_muted.opacity(0.65);
        let id_prefix = if is_flexible {
            "nav-vflexible-spacer"
        } else {
            "nav-vspacer"
        };
        let mut spacer = div()
            .id((id_prefix, item_state.key.occurrence))
            .relative()
            .w_full()
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(gpui::MouseButton::Right, handlers.right_down)
            .on_mouse_up(gpui::MouseButton::Right, handlers.right_up)
            .when(self.customizing, |el| {
                el.on_mouse_down(gpui::MouseButton::Left, handlers.drag_start)
                    .child(customize_outline_overlay(
                        (0.0, 0.0, 0.0, 0.0),
                        6.0,
                        item_customize_border,
                        !is_dragged,
                        Some(customize_border.opacity(if is_dragged { 0.14 } else { 0.06 })),
                    ))
                    .when(is_flexible, |el| {
                        el.child(
                            div()
                                .text_color(icon_color)
                                .child(VectorIcon::new(IconGlyph::FlexibleSpacer).size(14.0)),
                        )
                    })
            })
            .child(bounds_probe);
        if is_flexible {
            spacer = spacer.h_full().min_h(px(WINDOW_DRAG_HANDLE_MIN_WIDTH_PX));
        } else {
            spacer = spacer.h(px(WINDOW_DRAG_HANDLE_MIN_WIDTH_PX));
        }
        let mut outer = div().w_full().child(spacer);
        if is_flexible {
            outer = outer.flex_1().min_h(px(WINDOW_DRAG_HANDLE_MIN_WIDTH_PX));
        } else {
            outer = outer.flex_shrink_0();
        }
        outer.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_rows_single_and_multiple_buttons_share_row_and_wrap_when_crowded() {
        let items = [ToolbarItem::Back, ToolbarItem::Forward, ToolbarItem::Reload];
        let vis = [true; 3];
        let rows = pack_side_panel_rows(&items, &vis, 224.0, 6.0, false);
        assert_eq!(rows, vec![SidePanelRow::ButtonRow(vec![0, 1, 2])]);

        // 6 buttons at 160px width: 4 fit (4*34 + 3*6 = 154 <= 160), 2 wrap to row 2.
        let six = [
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Reload,
            ToolbarItem::History,
            ToolbarItem::Downloads,
            ToolbarItem::Menu,
        ];
        let vis6 = [true; 6];
        let wrapped = pack_side_panel_rows(&six, &vis6, 160.0, 6.0, false);
        assert_eq!(
            wrapped,
            vec![
                SidePanelRow::ButtonRow(vec![0, 1, 2, 3]),
                SidePanelRow::ButtonRow(vec![4, 5]),
            ]
        );
    }

    #[test]
    fn pack_rows_address_bar_shares_row_with_compact_buttons_or_wraps_when_crowded() {
        // 224px width: Back(32) + Forward(32) + Reload(32) + AddressBar(110) + 3*6 = 224 <= 224.
        let items = [
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Reload,
            ToolbarItem::AddressBar,
        ];
        let vis = [true; 4];
        let fits = pack_side_panel_rows(&items, &vis, 224.0, 6.0, false);
        assert_eq!(fits, vec![SidePanelRow::AddressRow(vec![0, 1, 2, 3])]);

        // Narrower panel (180px): buttons move above, address bar gets its own full-width row.
        let crowded = pack_side_panel_rows(&items, &vis, 180.0, 6.0, false);
        assert_eq!(
            crowded,
            vec![
                SidePanelRow::ButtonRow(vec![0, 1, 2]),
                SidePanelRow::AddressRow(vec![3]),
            ]
        );
    }

    #[test]
    fn pack_rows_blocks_separate_top_buttons_address_tabs_and_bottom_buttons() {
        let items = [
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::Separator,
            ToolbarItem::AddressBar,
            ToolbarItem::TabStrip,
            ToolbarItem::History,
            ToolbarItem::Menu,
        ];
        let vis = [true; 7];
        let rows = pack_side_panel_rows(&items, &vis, 224.0, 6.0, false);
        assert_eq!(
            rows,
            vec![
                SidePanelRow::ButtonRow(vec![0, 1]),
                SidePanelRow::Separator(2),
                SidePanelRow::AddressRow(vec![3]),
                SidePanelRow::TabStrip(4),
                SidePanelRow::ButtonRow(vec![5, 6]),
            ]
        );
    }

    #[test]
    fn pack_rows_collapsed_puts_every_visible_item_in_its_own_row() {
        let items = [
            ToolbarItem::Back,
            ToolbarItem::Forward,
            ToolbarItem::AddressBar,
            ToolbarItem::TabStrip,
            ToolbarItem::Menu,
        ];
        let vis = [true, false, true, true, true];
        let rows = pack_side_panel_rows(&items, &vis, 34.0, 6.0, true);
        assert_eq!(
            rows,
            vec![
                SidePanelRow::ButtonRow(vec![0]),
                SidePanelRow::AddressRow(vec![2]),
                SidePanelRow::TabStrip(3),
                SidePanelRow::ButtonRow(vec![4]),
            ]
        );
    }

    #[test]
    fn horizontal_separator_is_symmetric_in_device_pixels() {
        for sf in [1.0_f32, 1.25, 1.5, 2.0] {
            let m = compute_horizontal_separator_device_metrics(sf);
            assert_eq!(m.box_height, 2 * m.vertical_pad + m.line_height);
            assert!(m.line_height >= 1);
        }
    }
}
