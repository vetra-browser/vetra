use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use gpui::{Context, IntoElement, Render, TestAppContext, Window, px, size};
use vetra_core::{
    CloseTabActivation, FindBarPosition, Language, LinkClickBindings, ShortcutBindings,
    UrlDisplaySettings, UrlPart, UrlPartDisplayMode,
};

use super::{noop_settings_page_actions, sample_settings_page_data};
use crate::pages::{LinkClickEditState, SettingsSection, ShortcutEditState, render_settings_page};
use crate::test_support::click_selector;

#[gpui::test]
fn tabs_settings_page_clicks_close_tab_toggle_and_select(cx: &mut TestAppContext) {
    struct TabsSettingsHarness {
        select_open: bool,
        prefer_related: bool,
        close_mode: CloseTabActivation,
        toggled_prefer_related: Rc<Cell<usize>>,
        toggled_select: Rc<Cell<usize>>,
        selected_modes: Rc<RefCell<Vec<CloseTabActivation>>>,
    }

    impl Render for TabsSettingsHarness {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut data = sample_settings_page_data(
                Language::Russian,
                SettingsSection::TabsAndPanels,
                false,
                LinkClickBindings::default(),
                LinkClickEditState::Idle,
                ShortcutBindings::default(),
                ShortcutEditState::Idle,
            );
            data.prefer_related_tab_on_close = self.prefer_related;
            data.close_tab_activation = self.close_mode;
            data.close_tab_activation_select_open = self.select_open;

            let mut actions = noop_settings_page_actions();
            let prefer_related_count = self.toggled_prefer_related.clone();
            actions.toggle_prefer_related_tab_on_close = Box::new(move |_, _, _| {
                prefer_related_count.set(prefer_related_count.get() + 1);
            });
            let select_toggle_count = self.toggled_select.clone();
            actions.toggle_close_tab_activation_select =
                Box::new(cx.listener(move |this, _, _, cx| {
                    select_toggle_count.set(select_toggle_count.get() + 1);
                    this.select_open = !this.select_open;
                    cx.notify();
                }));
            let sel_modes = self.selected_modes.clone();
            actions.select_close_tab_activation =
                Rc::new(cx.listener(move |this, &mode, _, cx| {
                    sel_modes.borrow_mut().push(mode);
                    this.close_mode = mode;
                    this.select_open = false;
                    cx.notify();
                }));

            render_settings_page(data, actions)
        }
    }

    let toggled_prefer_related = Rc::new(Cell::new(0));
    let toggled_select = Rc::new(Cell::new(0));
    let selected_modes = Rc::new(RefCell::new(Vec::new()));

    let rel_c = toggled_prefer_related.clone();
    let sel_c = toggled_select.clone();
    let modes_c = selected_modes.clone();

    let (_view, vcx) = cx.add_window_view(move |_window, _cx| TabsSettingsHarness {
        select_open: false,
        prefer_related: true,
        close_mode: CloseTabActivation::Right,
        toggled_prefer_related: rel_c,
        toggled_select: sel_c,
        selected_modes: modes_c,
    });
    vcx.simulate_resize(size(px(960.0), px(1400.0)));
    vcx.run_until_parked();

    click_selector(vcx, "setting-prefer-related-tab-on-close");
    assert_eq!(toggled_prefer_related.get(), 1);

    click_selector(vcx, "setting-close-tab-activation-select");
    assert_eq!(toggled_select.get(), 1);
    vcx.run_until_parked();

    click_selector(vcx, "setting-close-tab-activation-recently_used");
    assert_eq!(
        *selected_modes.borrow(),
        vec![CloseTabActivation::RecentlyUsed]
    );
}

struct UrlPartsSettingsHarness {
    url_display: UrlDisplaySettings,
    open_select: Option<UrlPart>,
    selected_updates: Rc<RefCell<Vec<(UrlPart, UrlPartDisplayMode)>>>,
}

impl Render for UrlPartsSettingsHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut data = sample_settings_page_data(
            Language::Russian,
            SettingsSection::AddressBar,
            false,
            LinkClickBindings::default(),
            LinkClickEditState::Idle,
            ShortcutBindings::default(),
            ShortcutEditState::Idle,
        );
        data.url_display = self.url_display;
        data.open_url_part_select = self.open_select;

        let mut actions = noop_settings_page_actions();
        actions.toggle_url_part_select = Rc::new(cx.listener(|this, &part, _, cx| {
            this.open_select = if this.open_select == Some(part) {
                None
            } else {
                Some(part)
            };
            cx.notify();
        }));
        actions.dismiss_url_part_select = Box::new(cx.listener(|this, _, _, cx| {
            this.open_select = None;
            cx.notify();
        }));
        let updates = self.selected_updates.clone();
        actions.select_url_part_mode = Rc::new(cx.listener(move |this, &(part, mode), _, cx| {
            updates.borrow_mut().push((part, mode));
            this.url_display.set_mode(part, mode);
            this.open_select = None;
            cx.notify();
        }));
        actions.reset_url_parts = Box::new(cx.listener(|this, _, _, cx| {
            this.url_display = UrlDisplaySettings::default();
            cx.notify();
        }));

        render_settings_page(data, actions)
    }
}

#[gpui::test]
fn address_bar_url_parts_preview_renders_and_select_updates_mode(cx: &mut TestAppContext) {
    let selected_updates = Rc::new(RefCell::new(Vec::new()));
    let updates_c = selected_updates.clone();
    let (view, vcx) = cx.add_window_view(move |_window, _cx| UrlPartsSettingsHarness {
        url_display: UrlDisplaySettings::default(),
        open_select: None,
        selected_updates: updates_c,
    });
    vcx.simulate_resize(size(px(960.0), px(1400.0)));
    vcx.run_until_parked();

    let preview_y_before = vcx
        .debug_bounds("setting-url-parts-preview")
        .expect("url parts preview bounds")
        .origin
        .y;
    assert!(vcx.debug_bounds("setting-url-parts-reset").is_none());
    assert!(vcx.debug_bounds("setting-url-preview-host").is_some());
    assert!(vcx.debug_bounds("setting-url-preview-port").is_some());
    assert!(vcx.debug_bounds("setting-url-preview-scheme").is_none());
    assert!(vcx.debug_bounds("setting-url-preview-www").is_none());

    click_selector(vcx, "setting-url-part-port-select");
    vcx.run_until_parked();

    click_selector(vcx, "setting-url-part-port-dim");
    vcx.run_until_parked();
    assert_eq!(
        *selected_updates.borrow(),
        vec![(UrlPart::Port, UrlPartDisplayMode::Dim)]
    );

    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-url-part-port-dim").is_none());
    assert!(vcx.debug_bounds("setting-url-parts-reset").is_some());
    let preview_y_with_reset = vcx
        .debug_bounds("setting-url-parts-preview")
        .expect("url parts preview bounds with reset visible")
        .origin
        .y;
    assert_eq!(
        preview_y_with_reset, preview_y_before,
        "group header must keep constant height when the reset button appears"
    );
    click_selector(vcx, "setting-url-part-scheme-select");
    vcx.run_until_parked();
    click_selector(vcx, "setting-url-part-scheme-show");
    vcx.run_until_parked();
    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-url-preview-scheme").is_some());

    click_selector(vcx, "setting-url-parts-reset");
    vcx.run_until_parked();
    view.read_with(vcx, |this, _| {
        assert_eq!(this.url_display, UrlDisplaySettings::default());
    });
    let deadline = Instant::now() + std::time::Duration::from_secs(1);
    while Instant::now() < deadline && vcx.debug_bounds("setting-url-preview-scheme").is_some() {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-url-preview-scheme").is_none());
}

#[gpui::test]
fn tabs_settings_group_reset_buttons_appear_when_custom_and_reset_groups(cx: &mut TestAppContext) {
    struct TabsResetHarness {
        restore_previous_tabs: bool,
        defer_background_tab_media: bool,
        prefer_related_tab_on_close: bool,
        startup_resets: Rc<Cell<usize>>,
        background_resets: Rc<Cell<usize>>,
        closing_resets: Rc<Cell<usize>>,
    }

    impl Render for TabsResetHarness {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut data = sample_settings_page_data(
                Language::Russian,
                SettingsSection::TabsAndPanels,
                false,
                LinkClickBindings::default(),
                LinkClickEditState::Idle,
                ShortcutBindings::default(),
                ShortcutEditState::Idle,
            );
            data.restore_previous_tabs = self.restore_previous_tabs;
            data.defer_background_tab_media = self.defer_background_tab_media;
            data.prefer_related_tab_on_close = self.prefer_related_tab_on_close;

            let mut actions = noop_settings_page_actions();
            let s_c = self.startup_resets.clone();
            actions.reset_tabs_startup = Box::new(cx.listener(move |this, _, _, cx| {
                s_c.set(s_c.get() + 1);
                this.restore_previous_tabs = true;
                cx.notify();
            }));
            let b_c = self.background_resets.clone();
            actions.reset_tabs_background = Box::new(cx.listener(move |this, _, _, cx| {
                b_c.set(b_c.get() + 1);
                this.defer_background_tab_media = true;
                cx.notify();
            }));
            let c_c = self.closing_resets.clone();
            actions.reset_tabs_closing = Box::new(cx.listener(move |this, _, _, cx| {
                c_c.set(c_c.get() + 1);
                this.prefer_related_tab_on_close = true;
                cx.notify();
            }));

            render_settings_page(data, actions)
        }
    }

    let startup_resets = Rc::new(Cell::new(0));
    let background_resets = Rc::new(Cell::new(0));
    let closing_resets = Rc::new(Cell::new(0));
    let (s_c, b_c, c_c) = (
        startup_resets.clone(),
        background_resets.clone(),
        closing_resets.clone(),
    );

    let (_view, vcx) = cx.add_window_view(move |_window, _cx| TabsResetHarness {
        restore_previous_tabs: false,
        defer_background_tab_media: false,
        prefer_related_tab_on_close: false,
        startup_resets: s_c,
        background_resets: b_c,
        closing_resets: c_c,
    });
    vcx.simulate_resize(size(px(960.0), px(1400.0)));
    vcx.run_until_parked();

    click_selector(vcx, "setting-tabs-startup-reset");
    // Resetting Startup turns `restore_previous_tabs` back on, which expands the nested
    // startup sub-row above the lower groups; wait for that layout shift to settle so
    // `MouseDown -> MouseUp` on lower reset buttons never straddles a mid-flight jump.
    let settle_deadline = Instant::now() + std::time::Duration::from_secs(1);
    let mut stable_ticks = 0u8;
    let mut prev_closing_bounds = vcx.debug_bounds("setting-tabs-closing-reset");
    while stable_ticks < 2 && Instant::now() < settle_deadline {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
        let next_bounds = vcx.debug_bounds("setting-tabs-closing-reset");
        if next_bounds == prev_closing_bounds {
            stable_ticks += 1;
        } else {
            stable_ticks = 0;
            prev_closing_bounds = next_bounds;
        }
    }
    click_selector(vcx, "setting-tabs-background-reset");
    click_selector(vcx, "setting-tabs-closing-reset");
    vcx.run_until_parked();

    assert_eq!(startup_resets.get(), 1);
    assert_eq!(background_resets.get(), 1);
    assert_eq!(closing_resets.get(), 1);

    let deadline = Instant::now() + std::time::Duration::from_secs(1);
    while (vcx.debug_bounds("setting-tabs-startup-reset").is_some()
        || vcx.debug_bounds("setting-tabs-background-reset").is_some()
        || vcx.debug_bounds("setting-tabs-closing-reset").is_some())
        && Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-tabs-startup-reset").is_none());
    assert!(vcx.debug_bounds("setting-tabs-background-reset").is_none());
    assert!(vcx.debug_bounds("setting-tabs-closing-reset").is_none());
}

#[gpui::test]
fn find_in_page_settings_select_toggle_and_reset_update_state(cx: &mut TestAppContext) {
    struct FindInPageSettingsHarness {
        position: FindBarPosition,
        position_select_open: bool,
        toggle_on_shortcut: bool,
    }

    impl Render for FindInPageSettingsHarness {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut data = sample_settings_page_data(
                Language::Russian,
                SettingsSection::Search,
                false,
                LinkClickBindings::default(),
                LinkClickEditState::Idle,
                ShortcutBindings::default(),
                ShortcutEditState::Idle,
            );
            data.find_bar_position = self.position;
            data.find_bar_position_select_open = self.position_select_open;
            data.find_in_page_toggle_on_shortcut = self.toggle_on_shortcut;

            let mut actions = noop_settings_page_actions();
            actions.toggle_find_bar_position_select = Box::new(cx.listener(|this, _, _, cx| {
                this.position_select_open = !this.position_select_open;
                cx.notify();
            }));
            actions.dismiss_find_bar_position_select = Box::new(cx.listener(|this, _, _, cx| {
                this.position_select_open = false;
                cx.notify();
            }));
            actions.select_find_bar_position = Rc::new(cx.listener(|this, &pos, _, cx| {
                this.position = pos;
                this.position_select_open = false;
                cx.notify();
            }));
            actions.toggle_find_in_page_toggle_on_shortcut =
                Box::new(cx.listener(|this, _, _, cx| {
                    this.toggle_on_shortcut = !this.toggle_on_shortcut;
                    cx.notify();
                }));
            actions.reset_find_in_page = Box::new(cx.listener(|this, _, _, cx| {
                this.position = FindBarPosition::default();
                this.toggle_on_shortcut = false;
                cx.notify();
            }));

            render_settings_page(data, actions)
        }
    }

    let (view, vcx) = cx.add_window_view(|_window, _cx| FindInPageSettingsHarness {
        position: FindBarPosition::TopRight,
        position_select_open: false,
        toggle_on_shortcut: false,
    });
    vcx.simulate_resize(size(px(960.0), px(1400.0)));
    vcx.run_until_parked();

    assert!(vcx.debug_bounds("setting-find-in-page-reset").is_none());

    click_selector(vcx, "setting-find-bar-position-select");
    vcx.run_until_parked();
    click_selector(vcx, "setting-find-bar-position-top_center");
    vcx.run_until_parked();
    click_selector(vcx, "setting-find-in-page-toggle-on-shortcut");
    vcx.run_until_parked();

    view.read_with(vcx, |this, _| {
        assert_eq!(this.position, FindBarPosition::TopCenter);
        assert!(this.toggle_on_shortcut);
    });

    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
    }
    assert!(vcx.debug_bounds("setting-find-in-page-reset").is_some());

    click_selector(vcx, "setting-find-in-page-reset");
    vcx.run_until_parked();
    view.read_with(vcx, |this, _| {
        assert_eq!(this.position, FindBarPosition::TopRight);
        assert!(!this.toggle_on_shortcut);
    });
}
