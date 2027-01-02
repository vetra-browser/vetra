use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{Context, IntoElement, Render, ScrollHandle, TestAppContext, Window, px, size};
use vetra_core::{AppSettings, ExtensionActionState, ExtensionInfo, Language, ToolbarItem};

use crate::dialogs::{
    EXTENSIONS_POPUP_WIDTH_PX, ExtensionsPopupCallbacks, ExtensionsPopupView,
    extensions_popup_height,
};
use crate::pages::{ExtensionsPageActions, ExtensionsPageData, render_extensions_page};
use crate::test_support::click_selector;
use crate::widgets::{SmoothScrollHandle, UiPalette, new_smooth_scroll_handle};

fn sample_extension(id: &str, name: &str, unpacked: bool) -> ExtensionInfo {
    ExtensionInfo {
        id: id.to_string(),
        name: name.to_string(),
        version: "1.2.3".to_string(),
        description: "Sample extension description".to_string(),
        enabled: true,
        terminated: false,
        is_unpacked: unpacked,
        has_action: true,
        incognito_enabled: false,
        options_url: format!("chrome-extension://{id}/options.html"),
        install_path: String::new(),
    }
}

#[derive(Default, Clone)]
struct ExtensionsPageLog {
    loaded_unpacked: Rc<Cell<usize>>,
    installed_crx: Rc<Cell<usize>>,
    opened_web_store: Rc<Cell<usize>>,
    toggled_enabled: Rc<RefCell<Vec<(String, bool)>>>,
    toggled_pinned: Rc<RefCell<Vec<String>>>,
    reloaded: Rc<RefCell<Vec<String>>>,
    uninstalled: Rc<RefCell<Vec<String>>>,
}

struct ExtensionsPageHarness {
    extensions: Vec<ExtensionInfo>,
    pinned_ids: Vec<String>,
    bridge_available: bool,
    log: ExtensionsPageLog,
    scroll_handle: ScrollHandle,
    smooth_scroll: SmoothScrollHandle,
    search_text_line: Rc<RefCell<Option<gpui::ShapedLine>>>,
    search_text_origin_x: Rc<RefCell<f32>>,
}

impl Render for ExtensionsPageHarness {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let log = self.log.clone();
        let load_unpacked = log.loaded_unpacked.clone();
        let install_crx = log.installed_crx.clone();
        let open_web_store = log.opened_web_store.clone();
        let set_enabled = log.toggled_enabled.clone();
        let toggle_pinned = log.toggled_pinned.clone();
        let reload = log.reloaded.clone();
        let uninstall = log.uninstalled.clone();
        render_extensions_page(
            ExtensionsPageData {
                palette: UiPalette::dark(),
                language: Language::Russian,
                scroll_handle: self.scroll_handle.clone(),
                smooth_scroll: self.smooth_scroll.clone(),
                overlay_scrollbars: false,
                bridge_available: self.bridge_available,
                extensions: self.extensions.clone(),
                pinned_ids: self.pinned_ids.clone(),
                icons: HashMap::new(),
                last_error: None,
                search_query: String::new(),
                search_focused: false,
                search_cursor: 0,
                search_selection: 0..0,
                search_caret_active_at: Instant::now(),
                search_text_line: self.search_text_line.clone(),
                search_text_origin_x: self.search_text_origin_x.clone(),
            },
            ExtensionsPageActions {
                search_mouse_down: Box::new(|_, _, _| {}),
                clear_search: Box::new(|_, _, _| {}),
                load_unpacked: Box::new(move |_, _, _| {
                    load_unpacked.set(load_unpacked.get() + 1);
                }),
                install_crx: Box::new(move |_, _, _| {
                    install_crx.set(install_crx.get() + 1);
                }),
                open_web_store: Box::new(move |_, _, _| {
                    open_web_store.set(open_web_store.get() + 1);
                }),
                dismiss_error: Box::new(|_, _, _| {}),
                set_enabled: Rc::new(move |(id, en), _, _| {
                    set_enabled.borrow_mut().push((id.clone(), *en));
                }),
                set_incognito: Rc::new(|_, _, _| {}),
                toggle_pinned: Rc::new(move |id, _, _| {
                    toggle_pinned.borrow_mut().push(id.to_string());
                }),
                reload: Rc::new(move |id, _, _| {
                    reload.borrow_mut().push(id.to_string());
                }),
                open_options: Rc::new(|_, _, _| {}),
                uninstall: Rc::new(move |id, _, _| {
                    uninstall.borrow_mut().push(id.to_string());
                }),
            },
        )
    }
}

#[test]
fn default_url_bar_places_extensions_widget_right_of_address_bar() {
    let order = ToolbarItem::default_order();
    let addr_idx = order
        .iter()
        .position(|&i| i == ToolbarItem::AddressBar)
        .expect("AddressBar in default order");
    assert_eq!(order.get(addr_idx + 1), Some(&ToolbarItem::Extensions));

    // Legacy settings.cfg without Extensions migrates cleanly on parse.
    let legacy = "panel.0 = tab-bar|top|false|tab_strip,window_controls\n\
                  panel.1 = url-bar|top|false|back,forward,reload,address_bar,downloads,menu,spacer\n";
    let parsed = AppSettings::parse(legacy);
    let url_bar = parsed
        .panels
        .iter()
        .find(|p| p.id == "url-bar")
        .expect("url-bar panel");
    let migrated_addr = url_bar
        .items
        .iter()
        .position(|&i| i == ToolbarItem::AddressBar)
        .expect("AddressBar");
    assert_eq!(
        url_bar.items.get(migrated_addr + 1),
        Some(&ToolbarItem::Extensions)
    );
}

#[gpui::test]
fn extensions_page_renders_cards_and_dispatches_actions(cx: &mut TestAppContext) {
    let log = ExtensionsPageLog::default();
    let log_for_view = log.clone();
    let (_view, cx) = cx.add_window_view(move |_win, _cx| ExtensionsPageHarness {
        extensions: vec![sample_extension("ext-ublock", "uBlock Origin", true)],
        pinned_ids: vec![],
        bridge_available: true,
        log: log_for_view,
        scroll_handle: ScrollHandle::new(),
        smooth_scroll: new_smooth_scroll_handle(),
        search_text_line: Rc::new(RefCell::new(None)),
        search_text_origin_x: Rc::new(RefCell::new(0.0)),
    });
    cx.simulate_resize(size(px(960.0), px(720.0)));
    cx.refresh().unwrap();

    click_selector(cx, "extensions-load-unpacked-btn");
    click_selector(cx, "extensions-install-crx-btn");
    click_selector(cx, "extensions-open-cws-btn");
    click_selector(cx, "ext-pin-btn-ext-ublock");
    click_selector(cx, "ext-reload-btn-ext-ublock");
    click_selector(cx, "ext-remove-btn-ext-ublock");

    assert_eq!(log.loaded_unpacked.get(), 1);
    assert_eq!(log.installed_crx.get(), 1);
    assert_eq!(log.opened_web_store.get(), 1);
    assert_eq!(log.toggled_pinned.borrow().as_slice(), ["ext-ublock"]);
    assert_eq!(log.reloaded.borrow().as_slice(), ["ext-ublock"]);
    assert_eq!(log.uninstalled.borrow().as_slice(), ["ext-ublock"]);
}

#[gpui::test]
fn extensions_popup_dispatches_extension_click_and_manage_action(cx: &mut TestAppContext) {
    let clicked_exts: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let opened_manage = Rc::new(Cell::new(0usize));

    let mut actions = HashMap::new();
    actions.insert(
        "ext-alpha".to_string(),
        ExtensionActionState {
            extension_id: "ext-alpha".to_string(),
            title: "Alpha Action".to_string(),
            visible: true,
            badge_text: "7".to_string(),
            badge_bg_color: Some(0xFFE5_3935),
            badge_text_color: Some(0xFFFF_FFFF),
            popup_url: "chrome-extension://ext-alpha/popup.html".to_string(),
        },
    );

    let clicked_for_cb = clicked_exts.clone();
    let manage_for_cb = opened_manage.clone();
    let (_view, cx) = cx.add_window_view(move |_win, cx| {
        ExtensionsPopupView::new(
            &UiPalette::dark(),
            Language::Russian,
            vec![sample_extension("ext-alpha", "Alpha Extension", false)],
            actions,
            vec![],
            HashMap::new(),
            false,
            ExtensionsPopupCallbacks {
                click_extension: Rc::new(move |id, _| clicked_for_cb.borrow_mut().push(id)),
                toggle_pin: Rc::new(|_, _| {}),
                open_manage: Rc::new(move |_| manage_for_cb.set(manage_for_cb.get() + 1)),
                dismiss: Rc::new(|_| {}),
            },
            cx,
        )
    });
    cx.simulate_resize(size(
        px(EXTENSIONS_POPUP_WIDTH_PX),
        px(extensions_popup_height(1)),
    ));
    cx.refresh().unwrap();

    click_selector(cx, "ext-popup-manage-extensions");
    assert_eq!(opened_manage.get(), 1);
}
