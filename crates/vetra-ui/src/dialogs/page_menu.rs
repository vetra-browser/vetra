use gpui::{
    App, Context, ElementId, FocusHandle, IntoElement, Render, ScrollHandle, SharedString, Window,
};
use std::rc::Rc;
use vetra_core::{
    PageMenuAction, PageMenuEntrySpec, PageMenuRowKind, PageMenuShortcutHints, PageMenuSubmenuKind,
    ShortcutAction, ShortcutBindings,
};

use crate::widgets::{
    FLUENT_SCROLLBAR_THICKNESS_PX, MENU_DIVIDER_HEIGHT_PX, MENU_DIVIDER_MARGIN_Y_PX,
    MENU_ITEM_HEIGHT_PX, MENU_POPUP_BORDER_PX, MENU_POPUP_DEFAULT_MAX_WIDTH,
    MENU_POPUP_DEFAULT_WIDTH, MENU_POPUP_PADDING_PX, MenuItem, PopupShell, UiPalette,
    measure_menu_popup_width_with_submenus, menu_popup_height, sync_window_hover_state,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSubmenuEvent {
    HoverEnter(PageMenuSubmenuKind),
    HoverLeave,
    Click(PageMenuSubmenuKind),
}

type PageMenuActionCallback = Rc<dyn Fn(PageMenuAction, &mut App)>;
type PageSubmenuCallback = Rc<dyn Fn(PageSubmenuEvent, &mut App)>;
type PageDismissCallback = Rc<dyn Fn(&mut App)>;

pub fn resolve_page_menu_shortcut_hints(shortcuts: &ShortcutBindings) -> PageMenuShortcutHints {
    PageMenuShortcutHints {
        back: shortcuts.primary_display(ShortcutAction::GoBack),
        forward: shortcuts.primary_display(ShortcutAction::GoForward),
        reload: shortcuts.primary_display(ShortcutAction::ReloadTab),
        save_as: Some("Ctrl+S".to_string()),
        print: Some("Ctrl+P".to_string()),
        view_source: Some("Ctrl+U".to_string()),
        inspect: Some("Ctrl+Shift+I".to_string()),
        undo: Some("Ctrl+Z".to_string()),
        redo: Some("Ctrl+Y".to_string()),
        cut: Some("Ctrl+X".to_string()),
        copy: Some("Ctrl+C".to_string()),
        paste: Some("Ctrl+V".to_string()),
        paste_plain: Some("Ctrl+Shift+V".to_string()),
        select_all: Some("Ctrl+A".to_string()),
    }
}

pub fn page_context_menu_height(entries: &[PageMenuEntrySpec]) -> f32 {
    let mut items = 0usize;
    let mut dividers = 0usize;
    for entry in entries {
        match entry {
            PageMenuEntrySpec::Item(_) => items += 1,
            PageMenuEntrySpec::Divider => dividers += 1,
        }
    }
    menu_popup_height(items, dividers)
}

pub fn page_context_menu_submenu_row_top_y(
    entries: &[PageMenuEntrySpec],
    target_kind: PageMenuSubmenuKind,
) -> Option<f32> {
    let mut y = MENU_POPUP_BORDER_PX + MENU_POPUP_PADDING_PX;
    for entry in entries {
        match entry {
            PageMenuEntrySpec::Item(row) => {
                if matches!(row.kind, PageMenuRowKind::Submenu { kind, .. } if kind == target_kind)
                {
                    return Some(y);
                }
                y += MENU_ITEM_HEIGHT_PX;
            }
            PageMenuEntrySpec::Divider => {
                y += MENU_DIVIDER_HEIGHT_PX + 2.0 * MENU_DIVIDER_MARGIN_Y_PX;
            }
        }
    }
    None
}

pub fn measure_page_context_menu_width(entries: &[PageMenuEntrySpec], window: &Window) -> f32 {
    let has_leading = entries.iter().any(|entry| match entry {
        PageMenuEntrySpec::Item(row) => row.checked.is_some(),
        PageMenuEntrySpec::Divider => false,
    });
    let has_submenu = entries.iter().any(|entry| match entry {
        PageMenuEntrySpec::Item(row) => matches!(row.kind, PageMenuRowKind::Submenu { .. }),
        PageMenuEntrySpec::Divider => false,
    });
    let rows: Vec<(&str, Option<&str>)> = entries
        .iter()
        .filter_map(|entry| match entry {
            PageMenuEntrySpec::Item(row) => Some((row.label.as_str(), row.hint.as_deref())),
            PageMenuEntrySpec::Divider => None,
        })
        .collect();
    measure_menu_popup_width_with_submenus(
        &rows,
        has_leading,
        has_submenu,
        MENU_POPUP_DEFAULT_MAX_WIDTH,
        window,
    )
    .max(MENU_POPUP_DEFAULT_WIDTH)
}

/// Computes `(popup_width, popup_height, needs_scroll)` for a `PageContextMenuView`, clamping
/// tall combined menus to `max_avail_height` and adding the non-overlay Fluent scrollbar gutter
/// only when vertical scrolling is required.
pub fn resolve_page_context_menu_box_size(
    entries: &[PageMenuEntrySpec],
    measured_width: f32,
    max_avail_height: f32,
    overlay_scrollbars: bool,
) -> (f32, f32, bool) {
    let natural_h = page_context_menu_height(entries);
    let capped_max_h = max_avail_height.max(160.0);
    let needs_scroll = natural_h > capped_max_h;
    let popup_h = natural_h.min(capped_max_h);
    let popup_w = if needs_scroll && !overlay_scrollbars {
        (measured_width + FLUENT_SCROLLBAR_THICKNESS_PX).min(MENU_POPUP_DEFAULT_MAX_WIDTH)
    } else {
        measured_width
    };
    (popup_w, popup_h, needs_scroll)
}

pub struct PageContextMenuView {
    focus_handle: FocusHandle,
    scroll_handle: Option<ScrollHandle>,
    palette: UiPalette,
    entries: Vec<PageMenuEntrySpec>,
    open_submenu: Option<PageMenuSubmenuKind>,
    closing: bool,
    on_action: PageMenuActionCallback,
    on_submenu: PageSubmenuCallback,
    on_dismiss: PageDismissCallback,
}

impl PageContextMenuView {
    #[expect(
        clippy::too_many_arguments,
        reason = "popup view constructor receives flat menu entries, palette, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        entries: Vec<PageMenuEntrySpec>,
        scrollable: bool,
        on_action: PageMenuActionCallback,
        on_submenu: PageSubmenuCallback,
        on_dismiss: PageDismissCallback,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            scroll_handle: scrollable.then(ScrollHandle::new),
            palette: *palette,
            entries,
            open_submenu: None,
            closing: false,
            on_action,
            on_submenu,
            on_dismiss,
        }
    }

    pub fn scroll_offset_y(&self) -> f32 {
        self.scroll_handle
            .as_ref()
            .map_or(0.0, |h| (-f32::from(h.offset().y)).max(0.0))
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_open_submenu(
        &mut self,
        open_submenu: Option<PageMenuSubmenuKind>,
        cx: &mut Context<Self>,
    ) {
        if self.open_submenu != open_submenu {
            self.open_submenu = open_submenu;
            cx.notify();
        }
    }

    pub fn begin_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.closing {
            return false;
        }
        self.closing = true;
        cx.notify();
        true
    }
}

impl Render for PageContextMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let p = self.palette;
        let closing = self.closing;
        let open_submenu = self.open_submenu;
        let on_dismiss = self.on_dismiss.clone();

        let mut shell = PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .scroll_handle(self.scroll_handle.clone())
            .closing(closing)
            .close_on_escape(false)
            .on_key_down(move |event, _window, cx| {
                if closing {
                    return;
                }
                if event.keystroke.key.eq_ignore_ascii_case("escape") {
                    on_dismiss(cx);
                }
            });

        for entry in &self.entries {
            match entry {
                PageMenuEntrySpec::Divider => {
                    shell = shell.divider();
                }
                PageMenuEntrySpec::Item(row) => {
                    let elem_id = ElementId::Name(SharedString::from(row.id.clone()));
                    let mut item = MenuItem::new(elem_id, SharedString::from(row.label.clone()))
                        .palette(p)
                        .disabled(!row.enabled || closing);

                    if let Some(ref hint) = row.hint {
                        item = item.hint(SharedString::from(hint.clone()));
                    }
                    if let Some(checked) = row.checked {
                        item = item.checked(checked);
                    }

                    match row.kind {
                        PageMenuRowKind::Action(action) => {
                            let on_action = self.on_action.clone();
                            let on_sub_leave = self.on_submenu.clone();
                            item = item
                                .on_hover(move |hovered, _win, cx| {
                                    if hovered {
                                        on_sub_leave(PageSubmenuEvent::HoverLeave, cx);
                                    }
                                })
                                .on_click(cx.listener(move |this, _, _win, cx| {
                                    if !this.closing {
                                        on_action(action, cx);
                                    }
                                }));
                        }
                        PageMenuRowKind::Submenu { kind, .. } => {
                            item = item
                                .submenu(true)
                                .submenu_open(!closing && open_submenu == Some(kind));
                            if row.enabled {
                                let on_sub_hover = self.on_submenu.clone();
                                let on_sub_click = self.on_submenu.clone();
                                item = item
                                    .on_hover(move |hovered, _win, cx| {
                                        if hovered {
                                            on_sub_hover(PageSubmenuEvent::HoverEnter(kind), cx);
                                        }
                                    })
                                    .on_click(cx.listener(move |this, _, _win, cx| {
                                        if !this.closing {
                                            on_sub_click(PageSubmenuEvent::Click(kind), cx);
                                        }
                                    }));
                            } else {
                                let on_sub_leave = self.on_submenu.clone();
                                item = item.on_hover(move |hovered, _win, cx| {
                                    if hovered {
                                        on_sub_leave(PageSubmenuEvent::HoverLeave, cx);
                                    }
                                });
                            }
                        }
                        PageMenuRowKind::LabelOnly => {
                            let on_sub_leave = self.on_submenu.clone();
                            item = item.on_hover(move |hovered, _win, cx| {
                                if hovered {
                                    on_sub_leave(PageSubmenuEvent::HoverLeave, cx);
                                }
                            });
                        }
                    }

                    shell = shell.item(item);
                }
            }
        }

        shell
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vetra_core::{
        Language, PageContextMenuRequest, PageContextTabSnapshot, build_page_context_menu,
    };

    #[test]
    fn computes_submenu_row_offsets_and_popup_height_for_link_and_subframe_menus() {
        let link_req = PageContextMenuRequest {
            page_url: "https://example.com".to_string(),
            link_url: "https://example.com/article".to_string(),
            link_text: "Read article".to_string(),
            ..Default::default()
        };
        let tab = PageContextTabSnapshot {
            tab_url: "https://example.com".to_string(),
            ..Default::default()
        };
        let hints = resolve_page_menu_shortcut_hints(&ShortcutBindings::default());
        assert!(hints.reload.is_some());
        assert_eq!(hints.save_as.as_deref(), Some("Ctrl+S"));

        let link_entries = build_page_context_menu(&link_req, &tab, Language::Russian, &hints);
        let open_link_y =
            page_context_menu_submenu_row_top_y(&link_entries, PageMenuSubmenuKind::OpenLink)
                .expect("expected OpenLink submenu row");
        assert_eq!(open_link_y, MENU_POPUP_BORDER_PX + MENU_POPUP_PADDING_PX);
        assert!(page_context_menu_height(&link_entries) > open_link_y + MENU_ITEM_HEIGHT_PX);

        let frame_req = PageContextMenuRequest {
            page_url: "https://example.com".to_string(),
            frame_url: "https://embed.example.com/frame".to_string(),
            is_subframe: true,
            ..Default::default()
        };
        let frame_entries = build_page_context_menu(&frame_req, &tab, Language::Russian, &hints);
        let frame_y =
            page_context_menu_submenu_row_top_y(&frame_entries, PageMenuSubmenuKind::ThisFrame)
                .expect("expected ThisFrame submenu row");
        assert!(frame_y > MENU_POPUP_BORDER_PX + MENU_POPUP_PADDING_PX + MENU_ITEM_HEIGHT_PX);
        assert!(page_context_menu_height(&frame_entries) > frame_y + MENU_ITEM_HEIGHT_PX);

        let natural_h = page_context_menu_height(&link_entries);
        assert_eq!(
            resolve_page_context_menu_box_size(&link_entries, 240.0, 900.0, false),
            (240.0, natural_h, false)
        );
        assert_eq!(
            resolve_page_context_menu_box_size(&link_entries, 240.0, 260.0, false),
            (240.0 + FLUENT_SCROLLBAR_THICKNESS_PX, 260.0, true)
        );
        assert_eq!(
            resolve_page_context_menu_box_size(&link_entries, 240.0, 260.0, true),
            (240.0, 260.0, true)
        );
    }
}
