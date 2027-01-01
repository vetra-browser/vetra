use gpui::{App, Context, FocusHandle, IntoElement, Render, SharedString, Window, div, prelude::*};
use std::rc::Rc;
use vetra_core::Language;

use super::MENU_POPUP_SLIDE_OFFSET_PX;
use crate::dialogs::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::widgets::{
    MENU_POPUP_DEFAULT_MAX_WIDTH, MenuItem, PopupShell, UiPalette, measure_menu_popup_width,
    menu_popup_height, sync_window_hover_state,
};

type AppCallback = Rc<dyn Fn(&mut App)>;
type MenuPopupCallback = PopupAppCallback;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarContextMenuKind {
    Default,
    ReloadIgnoreCache,
    Panel {
        has_move_to_other_edge: bool,
        is_vertical: bool,
    },
}

pub fn toolbar_context_menu_height(kind: ToolbarContextMenuKind) -> f32 {
    match kind {
        ToolbarContextMenuKind::Panel {
            has_move_to_other_edge,
            is_vertical,
        } => {
            let rows = 4 + usize::from(has_move_to_other_edge) + usize::from(is_vertical);
            menu_popup_height(rows, 2)
        }
        ToolbarContextMenuKind::ReloadIgnoreCache => menu_popup_height(2, 1),
        ToolbarContextMenuKind::Default => menu_popup_height(1, 0),
    }
}

pub fn measure_toolbar_context_menu_width(
    language: Language,
    customizing_toolbar: bool,
    has_reload_ignore_cache: bool,
    reload_ignore_cache_hint: Option<&str>,
    panel_other_edge_label: Option<&'static str>,
    has_panel_actions: bool,
    window: &Window,
) -> f32 {
    let strings = language.strings();
    let toggle_label = if customizing_toolbar {
        strings.menu_done_customizing
    } else {
        strings.menu_customize_toolbar
    };
    let mut rows = Vec::with_capacity(7);
    if has_panel_actions {
        rows.push((strings.toolbar_panel_auto_hide, None));
        rows.push((strings.toolbar_panel_full_height, None));
        rows.push((strings.toolbar_panel_move_up, None));
        rows.push((strings.toolbar_panel_move_down, None));
        if let Some(edge_label) = panel_other_edge_label {
            rows.push((edge_label, None));
        }
    } else if has_reload_ignore_cache {
        rows.push((
            strings.toolbar_menu_reload_ignore_cache,
            reload_ignore_cache_hint,
        ));
    }
    rows.push((toggle_label, None));
    measure_menu_popup_width(
        &rows,
        has_panel_actions,
        MENU_POPUP_DEFAULT_MAX_WIDTH,
        window,
    )
}

#[derive(Clone)]
pub struct ToolbarReloadActionSpec {
    pub enabled: bool,
    pub hint: Option<SharedString>,
    pub on_trigger: AppCallback,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "captures independent panel orientation, auto-hide, and reorder capability flags"
)]
#[derive(Clone)]
pub struct ToolbarPanelMenuSpec {
    pub is_vertical: bool,
    pub auto_hide: bool,
    pub full_height: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
    pub move_to_other_edge_label: Option<&'static str>,
    pub on_toggle_auto_hide: AppCallback,
    pub on_toggle_full_height: AppCallback,
    pub on_move_up: AppCallback,
    pub on_move_down: AppCallback,
    pub on_move_to_other_edge: AppCallback,
}

pub struct ToolbarContextMenuView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    customizing_toolbar: bool,
    reload_ignore_cache: Option<ToolbarReloadActionSpec>,
    panel_actions: Option<ToolbarPanelMenuSpec>,
    motion: PopupWindowMotion,
    on_toggle_customize: AppCallback,
    on_dismiss: MenuPopupCallback,
}

impl ToolbarContextMenuView {
    #[expect(
        clippy::too_many_arguments,
        reason = "menu view and placement helpers receive flat items, geometry, and callbacks"
    )]
    pub fn new(
        palette: &UiPalette,
        language: Language,
        customizing_toolbar: bool,
        reload_ignore_cache: Option<ToolbarReloadActionSpec>,
        panel_actions: Option<ToolbarPanelMenuSpec>,
        animations_enabled: bool,
        width_logical: f32,
        height_logical: f32,
        on_toggle_customize: AppCallback,
        on_dismiss: MenuPopupCallback,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            palette: *palette,
            language,
            customizing_toolbar,
            reload_ignore_cache,
            panel_actions,
            motion: PopupWindowMotion::new(
                animations_enabled,
                width_logical,
                height_logical,
                MENU_POPUP_SLIDE_OFFSET_PX,
            ),
            on_toggle_customize,
            on_dismiss,
        }
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion
            .begin_enter(popup_hwnd, target_left_px, target_top_px, scale_factor, cx);
    }

    pub fn begin_exit(&mut self, on_complete: MenuPopupCallback, cx: &mut Context<Self>) -> bool {
        self.motion.begin_exit(on_complete, cx)
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_reload_ignore_cache_hint(
        &mut self,
        hint: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        if let Some(ref mut spec) = self.reload_ignore_cache {
            spec.hint = hint;
            cx.notify();
        }
    }

    pub fn set_customizing_toolbar(&mut self, customizing_toolbar: bool, cx: &mut Context<Self>) {
        self.customizing_toolbar = customizing_toolbar;
        if customizing_toolbar {
            self.reload_ignore_cache = None;
        }
        cx.notify();
    }

    fn append_panel_actions_section(
        &self,
        mut shell: PopupShell,
        spec: ToolbarPanelMenuSpec,
        cx: &mut Context<Self>,
    ) -> PopupShell {
        let p = self.palette;
        let strings = self.language.strings();
        let on_auto_hide = spec.on_toggle_auto_hide;
        let on_full_height = spec.on_toggle_full_height;
        let on_up = spec.on_move_up;
        let on_down = spec.on_move_down;
        let on_edge = spec.on_move_to_other_edge;
        let (move_prev_label, move_next_label) = if spec.is_vertical {
            (
                strings.toolbar_panel_move_left,
                strings.toolbar_panel_move_right,
            )
        } else {
            (
                strings.toolbar_panel_move_up,
                strings.toolbar_panel_move_down,
            )
        };
        shell = shell.item(
            MenuItem::new("toolbar-panel-auto-hide", strings.toolbar_panel_auto_hide)
                .palette(p)
                .checked(spec.auto_hide)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    let cb = on_auto_hide.clone();
                    this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                })),
        );
        if spec.is_vertical {
            shell = shell.item(
                MenuItem::new(
                    "toolbar-panel-full-height",
                    strings.toolbar_panel_full_height,
                )
                .palette(p)
                .checked(spec.full_height)
                .on_click(cx.listener(move |this, _, _window, cx| {
                    let cb = on_full_height.clone();
                    this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                })),
            );
        }
        shell = shell
            .divider()
            .item(
                MenuItem::new("toolbar-panel-move-up", move_prev_label)
                    .palette(p)
                    .disabled(!spec.can_move_up)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_up.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            )
            .item(
                MenuItem::new("toolbar-panel-move-down", move_next_label)
                    .palette(p)
                    .disabled(!spec.can_move_down)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_down.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            );
        if let Some(edge_label) = spec.move_to_other_edge_label {
            shell = shell.item(
                MenuItem::new("toolbar-panel-move-edge", edge_label)
                    .palette(p)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_edge.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            );
        }
        shell.divider()
    }
}

impl Render for ToolbarContextMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);
        let p = self.palette;
        let strings = self.language.strings();
        let closing = self.motion.is_closing();
        let opacity = self.motion.opacity();
        let on_dismiss = self.on_dismiss.clone();
        let on_toggle = self.on_toggle_customize.clone();
        let toggle_label = if self.customizing_toolbar {
            strings.menu_done_customizing
        } else {
            strings.menu_customize_toolbar
        };

        let mut shell = PopupShell::new(self.focus_handle.clone())
            .palette(p)
            .animate(false)
            .closing(closing)
            .close_on_escape(false)
            .on_key_down(move |event, _window, cx| {
                if !closing && event.keystroke.key.eq_ignore_ascii_case("escape") {
                    on_dismiss(cx);
                }
            });
        if self.customizing_toolbar
            && let Some(spec) = self.panel_actions.clone()
        {
            shell = self.append_panel_actions_section(shell, spec, cx);
        } else if !self.customizing_toolbar
            && let Some(spec) = self.reload_ignore_cache.clone()
        {
            let on_reload_no_cache = spec.on_trigger;
            let mut item = MenuItem::new(
                "toolbar-menu-reload-ignore-cache",
                strings.toolbar_menu_reload_ignore_cache,
            )
            .palette(p)
            .disabled(!spec.enabled)
            .on_click(cx.listener(move |this, _, _window, cx| {
                let cb = on_reload_no_cache.clone();
                this.motion.dispatch_terminal(move |cx| cb(cx), cx);
            }));
            if let Some(hint) = spec.hint {
                item = item.hint(hint);
            }
            shell = shell.item(item).divider();
        }

        div().size_full().opacity(opacity).child(
            shell.item(
                MenuItem::new("toolbar-menu-customize", toggle_label)
                    .palette(p)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        let cb = on_toggle.clone();
                        this.motion.dispatch_terminal(move |cx| cb(cx), cx);
                    })),
            ),
        )
    }
}
