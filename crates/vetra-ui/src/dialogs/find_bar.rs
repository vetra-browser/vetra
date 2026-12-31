use gpui::{
    App, Bounds, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Render, SharedString, Window, canvas, div, prelude::*, px,
};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;
use vetra_core::{
    Language, TextInputState, format_shortcut, is_system_close_window_shortcut,
    map_key_to_us_qwerty,
};

use super::popup_motion::{PopupAppCallback, PopupWindowMotion};
use crate::platform::raw_window_hwnd_usize;
use crate::text_input::{TextInputController, TextInputKeyOutcome, text_drag_capture_canvas};
use crate::widgets::{
    BoundsProbe, IconButton, IconGlyph, TextField, UiPalette, sync_window_hover_state,
};

pub const FIND_BAR_WIDTH_PX: f32 = 364.0;
pub const FIND_BAR_HEIGHT_PX: f32 = 48.0;
pub const FIND_BAR_TOP_MARGIN_PX: f32 = 2.0;
pub const FIND_BAR_RIGHT_MARGIN_PX: f32 = 24.0;
pub const FIND_BAR_LEFT_MARGIN_PX: f32 = 16.0;
pub const FIND_BAR_SLIDE_OFFSET_PX: f32 = 8.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FindBarMatchState {
    pub active_match: usize,
    pub total_matches: usize,
    pub final_update: bool,
}

impl FindBarMatchState {
    /// Returns `(formatted_label, is_no_matches)` for the trailing match badge inside the input.
    ///
    /// Returns `None` while the query is empty or while an initial async search has not yet
    /// reported any matches or a final update (avoiding a 1-frame red `0/0` flash).
    #[must_use]
    pub fn counter_badge(self, query: &str) -> Option<(String, bool)> {
        if query.is_empty() {
            return None;
        }
        if self.total_matches > 0 {
            Some((
                format!("{}/{}", self.active_match, self.total_matches),
                false,
            ))
        } else if self.final_update {
            Some(("0/0".to_string(), true))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn is_no_matches(self, query: &str) -> bool {
        !query.is_empty() && self.total_matches == 0 && self.final_update
    }
}

pub type FindBarQueryHandler = Rc<dyn Fn(String, &mut App)>;
pub type FindBarStepHandler = Rc<dyn Fn(bool, &mut App)>;
pub type FindBarShortcutHandler = Rc<dyn Fn(String, &mut App)>;
pub type FindBarTooltipHoverHandler = Rc<dyn Fn(FindBarTooltipHover, &mut App)>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindBarShortcutHints {
    pub prev: Option<SharedString>,
    pub next: Option<SharedString>,
}

#[derive(Debug, Clone)]
pub struct FindBarTooltipHover {
    pub key: SharedString,
    pub hovered: bool,
    pub label: SharedString,
    pub shortcut: Option<SharedString>,
    pub anchor_bounds: Option<Bounds<Pixels>>,
    pub anchor_hwnd: usize,
}

#[derive(Clone)]
pub struct FindBarCallbacks {
    pub query_changed: FindBarQueryHandler,
    pub step: FindBarStepHandler,
    pub close: PopupAppCallback,
    pub shortcut: FindBarShortcutHandler,
    pub close_window: PopupAppCallback,
    pub tooltip_hover: FindBarTooltipHoverHandler,
}

#[derive(Debug, Clone, Default)]
pub struct FindBarTabSnapshot {
    pub query: String,
    pub saved_input: Option<TextInputState>,
    pub matches: FindBarMatchState,
}

#[derive(Debug, Clone)]
pub struct FindBarOpenProps {
    pub palette: UiPalette,
    pub language: Language,
    pub shortcut_hints: FindBarShortcutHints,
    pub snapshot: FindBarTabSnapshot,
    pub select_all: bool,
    pub animations_enabled: bool,
}

#[derive(Default)]
struct FindBarTestBounds {
    prev: Option<Bounds<Pixels>>,
    next: Option<Bounds<Pixels>>,
    close: Option<Bounds<Pixels>>,
    last_written: String,
}

#[derive(Clone, Copy)]
enum FindBarButtonSlot {
    Prev,
    Next,
    Close,
}

struct FindBarActionButtonSpec {
    id: &'static str,
    glyph: IconGlyph,
    icon_size: f32,
    disabled: bool,
    tooltip_label: &'static str,
    tooltip_shortcut: Option<SharedString>,
    slot: FindBarButtonSlot,
}

fn test_popup_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        std::env::var_os("VETRA_TEST_POPUP_DIR")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
    })
    .as_deref()
}

pub struct FindBarPopupView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    shortcut_hints: FindBarShortcutHints,
    input: TextInputController,
    matches: FindBarMatchState,
    last_counter_text: SharedString,
    last_counter_no_match: bool,
    motion: PopupWindowMotion,
    callbacks: FindBarCallbacks,
    test_bounds: Rc<RefCell<FindBarTestBounds>>,
}

impl FindBarPopupView {
    pub fn new(
        props: FindBarOpenProps,
        callbacks: FindBarCallbacks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let FindBarOpenProps {
            palette,
            language,
            shortcut_hints,
            snapshot,
            select_all,
            animations_enabled,
        } = props;
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let now = Instant::now();
        let mut input = if let Some(saved) = snapshot.saved_input {
            let mut ctrl = TextInputController::new("", now);
            ctrl.input = saved;
            ctrl.focused = true;
            ctrl.caret_active_at = now;
            if select_all {
                ctrl.input.select_all();
            }
            ctrl
        } else {
            let mut ctrl = TextInputController::new(snapshot.query, now);
            if select_all {
                ctrl.focus_select_all(now);
            } else {
                ctrl.focused = true;
                ctrl.caret_active_at = now;
            }
            ctrl
        };
        let (last_counter_text, last_counter_no_match) = snapshot
            .matches
            .counter_badge(input.input.text())
            .map_or_else(
                || (SharedString::default(), false),
                |(label, no_match)| (SharedString::from(label), no_match),
            );
        input.caret_active_at = now;

        let on_close_win = callbacks.close_window.clone();
        window.on_window_should_close(cx, move |_win, cx| {
            (on_close_win)(cx);
            false
        });

        cx.observe_window_activation(window, |this, win, cx| {
            let active = win.is_window_active() && this.motion.can_accept_input();
            if this.input.focused != active {
                this.input.focused = active;
                if active {
                    this.input.caret_active_at = Instant::now();
                } else {
                    this.input.stop_dragging();
                }
                cx.notify();
            }
        })
        .detach();

        Self {
            focus_handle,
            palette,
            language,
            shortcut_hints,
            input,
            matches: snapshot.matches,
            last_counter_text,
            last_counter_no_match,
            motion: PopupWindowMotion::new(
                animations_enabled,
                FIND_BAR_WIDTH_PX,
                FIND_BAR_HEIGHT_PX,
                FIND_BAR_SLIDE_OFFSET_PX,
            ),
            callbacks,
            test_bounds: Rc::new(RefCell::new(FindBarTestBounds::default())),
        }
    }

    pub fn set_palette(&mut self, palette: &UiPalette, cx: &mut Context<Self>) {
        self.palette = *palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_shortcut_hints(&mut self, hints: FindBarShortcutHints, cx: &mut Context<Self>) {
        if self.shortcut_hints != hints {
            self.shortcut_hints = hints;
            cx.notify();
        }
    }

    pub fn set_match_state(&mut self, matches: FindBarMatchState, cx: &mut Context<Self>) {
        if self.matches != matches {
            self.matches = matches;
            if let Some((label, no_match)) = matches.counter_badge(self.input.input.text()) {
                self.last_counter_text = SharedString::from(label);
                self.last_counter_no_match = no_match;
            }
            cx.notify();
        }
    }

    pub fn snapshot_input_state(&self) -> TextInputState {
        self.input.input.clone()
    }

    #[cfg(test)]
    pub(crate) fn current_counter_badge(&self) -> Option<(String, bool)> {
        self.matches.counter_badge(self.input.input.text())
    }

    pub fn focus_and_select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.motion.can_accept_input() {
            return;
        }
        self.focus_handle.focus(window, cx);
        self.input.focus_select_all(Instant::now());
        cx.notify();
    }

    pub fn replace_tab_state(
        &mut self,
        snapshot: FindBarTabSnapshot,
        select_all: bool,
        focus_input: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        if let Some(saved) = snapshot.saved_input {
            self.input.input = saved;
            if select_all {
                self.input.input.select_all();
            }
        } else {
            self.input.input.set_text(snapshot.query);
            if select_all {
                self.input.input.select_all();
            }
        }
        self.input.stop_dragging();
        if focus_input {
            self.focus_handle.focus(window, cx);
            self.input.focused = true;
            self.input.caret_active_at = now;
        }
        self.matches = snapshot.matches;
        if let Some((label, no_match)) = snapshot.matches.counter_badge(self.input.input.text()) {
            self.last_counter_text = SharedString::from(label);
            self.last_counter_no_match = no_match;
        }
        cx.notify();
    }

    pub fn sync_anchor(
        &mut self,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.motion.set_anchor_and_size(
            target_left_px,
            target_top_px,
            FIND_BAR_WIDTH_PX,
            FIND_BAR_HEIGHT_PX,
            scale_factor,
        );
        cx.notify();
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

    pub fn begin_exit(&mut self, on_complete: PopupAppCallback, cx: &mut Context<Self>) -> bool {
        self.input.stop_dragging();
        self.input.focused = false;
        self.motion.begin_exit(on_complete, cx)
    }

    fn dispatch_live(&self, cb: impl FnOnce(&mut App) + 'static, cx: &mut Context<Self>) {
        self.motion.dispatch_live(cb, cx);
    }

    fn dispatch_close(&mut self, cx: &mut Context<Self>) {
        let on_close = self.callbacks.close.clone();
        self.motion.dispatch_terminal(move |cx| on_close(cx), cx);
    }

    fn emit_query_changed(&self, query: String, cx: &mut Context<Self>) {
        let cb = self.callbacks.query_changed.clone();
        self.dispatch_live(move |cx| cb(query, cx), cx);
    }

    fn emit_step(&self, forward: bool, cx: &mut Context<Self>) {
        if self.input.input.text().is_empty() {
            return;
        }
        let cb = self.callbacks.step.clone();
        self.dispatch_live(move |cx| cb(forward, cx), cx);
    }

    fn handle_input_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.motion.can_accept_input() {
            return;
        }
        self.focus_handle.focus(window, cx);
        self.input.handle_mouse_down(
            f32::from(ev.position.x),
            ev.click_count,
            ev.modifiers.shift,
            Instant::now(),
        );
        cx.notify();
    }

    fn handle_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.pressed_button == Some(MouseButton::Left) {
            if self
                .input
                .handle_drag_move(f32::from(ev.position.x), Instant::now())
            {
                cx.notify();
            }
        } else if self.input.is_dragging() {
            let ex = f32::from(ev.position.x);
            let ey = f32::from(ev.position.y);
            if ex != crate::widgets::OFF_WINDOW_CURSOR_COORD
                || ey != crate::widgets::OFF_WINDOW_CURSOR_COORD
            {
                self.input.stop_dragging();
            }
        }
    }

    fn render_drag_capture_layer(cx: &mut Context<Self>) -> impl IntoElement {
        let weak_move = cx.entity().downgrade();
        let weak_up = cx.entity().downgrade();
        div()
            .absolute()
            .left_0()
            .top_0()
            .size(px(0.0))
            .child(text_drag_capture_canvas(
                move |ev, _win, cx| {
                    let ex = f32::from(ev.position.x);
                    let ey = f32::from(ev.position.y);
                    if ev.pressed_button.is_none()
                        && ex == crate::widgets::OFF_WINDOW_CURSOR_COORD
                        && ey == crate::widgets::OFF_WINDOW_CURSOR_COORD
                    {
                        return;
                    }
                    let _ = weak_move.update(cx, |this, cx| {
                        if ev.pressed_button == Some(MouseButton::Left) {
                            if this.input.handle_drag_move(ex, Instant::now()) {
                                cx.notify();
                            }
                        } else {
                            this.input.stop_dragging();
                        }
                    });
                },
                move |_ev, _win, cx| {
                    let _ = weak_up.update(cx, |this, _cx| {
                        this.input.stop_dragging();
                    });
                },
            ))
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _win: &mut Window, cx: &mut Context<Self>) {
        if !self.motion.can_accept_input() {
            return;
        }
        let ks = &ev.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;
        let canonical =
            map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_ascii_lowercase());

        if !ctrl && !alt && !shift && canonical == "escape" {
            self.dispatch_close(cx);
            return;
        }

        if !ctrl && !alt && canonical == "enter" {
            self.emit_step(!shift, cx);
            return;
        }

        if let Some(shortcut) = format_shortcut(ctrl, shift, alt, &ks.key)
            && is_system_close_window_shortcut(&shortcut)
        {
            if !ev.is_held {
                let on_close_win = self.callbacks.close_window.clone();
                cx.defer(move |cx| on_close_win(cx));
            }
            return;
        }

        self.input.focused = true;
        match self.input.handle_key_down(ev, &canonical, cx) {
            TextInputKeyOutcome::TextChanged => {
                let query = self.input.input.text().to_string();
                if query.is_empty() {
                    self.matches = FindBarMatchState::default();
                }
                self.emit_query_changed(query, cx);
                cx.notify();
            }
            TextInputKeyOutcome::Handled => {
                cx.notify();
            }
            TextInputKeyOutcome::Submitted => {
                self.emit_step(!shift, cx);
            }
            TextInputKeyOutcome::Escaped => {
                self.dispatch_close(cx);
            }
            TextInputKeyOutcome::Ignored => {
                if !ev.is_held
                    && let Some(shortcut) = format_shortcut(ctrl, shift, alt, &ks.key)
                {
                    let cb = self.callbacks.shortcut.clone();
                    cx.defer(move |cx| cb(shortcut, cx));
                }
            }
        }
    }

    fn render_test_bounds_probe(&self, can_step: bool) -> Option<impl IntoElement> {
        let dir = test_popup_dir()?;
        let after_bounds = self.test_bounds.clone();
        let query = self.input.input.text().to_string();
        let counter = self
            .matches
            .counter_badge(&query)
            .map_or_else(String::new, |(text, _)| text);
        Some(
            canvas(
                move |_bounds, window, _cx| {
                    let hwnd = raw_window_hwnd_usize(window);
                    if hwnd == 0 {
                        return;
                    }
                    let scale = window.scale_factor();
                    let vp = window.viewport_size();
                    let cw = vetra_core::num::f32_to_i32((f32::from(vp.width) * scale).round());
                    let ch = vetra_core::num::f32_to_i32((f32::from(vp.height) * scale).round());
                    let mut st = after_bounds.borrow_mut();
                    let mut out = format!("size\t{cw}\t{ch}\t{scale:.4}\t3\t0\t0\n");
                    {
                        use std::fmt::Write as _;
                        let _ = writeln!(out, "meta\tquery\t{query}");
                        let _ = writeln!(out, "meta\tcounter\t{counter}");
                    }
                    let items = [
                        ("find-bar-prev", "prev", !can_step, st.prev),
                        ("find-bar-next", "next", !can_step, st.next),
                        ("find-bar-close", "close", false, st.close),
                    ];
                    for (id, label, dis, b_opt) in items {
                        if let Some(b) = b_opt {
                            use std::fmt::Write as _;
                            let center_x = vetra_core::num::f32_to_i32(
                                (f32::from(b.center().x) * scale).round(),
                            );
                            let center_y = vetra_core::num::f32_to_i32(
                                (f32::from(b.center().y) * scale).round(),
                            );
                            let w_px = vetra_core::num::f32_to_i32(
                                (f32::from(b.size.width) * scale).round().max(1.0),
                            );
                            let h_px = vetra_core::num::f32_to_i32(
                                (f32::from(b.size.height) * scale).round().max(1.0),
                            );
                            let _ = writeln!(
                                out,
                                "item\t{id}\t{label}\t\t{}\t{center_x}\t{center_y}\t{w_px}\t{h_px}",
                                u8::from(dis)
                            );
                        }
                    }
                    let target = dir.join(format!("popup_{hwnd}.tsv"));
                    if st.last_written != out || !target.exists() {
                        let _ = std::fs::create_dir_all(dir);
                        let tmp = dir.join(format!("popup_{hwnd}.tmp"));
                        if std::fs::write(&tmp, out.as_bytes()).is_ok()
                            && std::fs::rename(&tmp, &target).is_ok()
                        {
                            st.last_written = out;
                        }
                    }
                },
                |_bounds, (), _window, _cx| {},
            )
            .absolute()
            .inset_0(),
        )
    }
    fn render_search_input(&mut self, cx: &mut Context<Self>) -> TextField {
        let palette = self.palette;
        let strings = self.language.strings();
        let query = self.input.input.text();
        let badge = self.matches.counter_badge(query);
        let badge_visible = badge.is_some();
        let (badge_text, badge_is_no_match) = if let Some((text, no_match)) = badge {
            let shared = SharedString::from(text);
            self.last_counter_text = shared.clone();
            self.last_counter_no_match = no_match;
            (shared, no_match)
        } else {
            (self.last_counter_text.clone(), self.last_counter_no_match)
        };
        let badge_color = if badge_is_no_match {
            palette.danger_text
        } else {
            palette.text_subtle
        };
        let is_no_matches = self.matches.is_no_matches(query);

        TextField::new("find-bar-input", query.to_string())
            .placeholder(strings.find_bar_placeholder)
            .surface_control(true)
            .invalid(is_no_matches)
            .focused(self.input.focused)
            .cursor(self.input.input.cursor())
            .selection(self.input.input.selected_range())
            .caret_active_at(self.input.caret_active_at)
            .text_metrics(
                self.input.shaped_line.clone(),
                self.input.text_origin_x.clone(),
            )
            .trailing_badge(badge_visible, badge_text, badge_color)
            .palette(palette)
            .on_mouse_down(cx.listener(Self::handle_input_mouse_down))
    }

    fn emit_tooltip_hover(&self, hover: FindBarTooltipHover, cx: &mut Context<Self>) {
        if hover.hovered && !self.motion.can_accept_input() {
            return;
        }
        let cb = self.callbacks.tooltip_hover.clone();
        cx.defer(move |app| cb(hover, app));
    }

    fn render_action_button(
        &self,
        spec: FindBarActionButtonSpec,
        on_click: impl Fn(&mut Self, &gpui::ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let bounds_read = self.test_bounds.clone();
        let bounds_write = self.test_bounds.clone();
        let slot = spec.slot;
        let tip_key = spec.id;
        let tip_label = spec.tooltip_label;
        let tip_shortcut = spec.tooltip_shortcut;
        let wrap_id = gpui::ElementId::Name(SharedString::from(format!("{}-wrap", spec.id)));

        div()
            .id(wrap_id)
            .on_hover(cx.listener(move |this, hovered: &bool, win, cx| {
                let b = bounds_read.borrow();
                let anchor_bounds = match slot {
                    FindBarButtonSlot::Prev => b.prev,
                    FindBarButtonSlot::Next => b.next,
                    FindBarButtonSlot::Close => b.close,
                };
                this.emit_tooltip_hover(
                    FindBarTooltipHover {
                        key: SharedString::from(tip_key),
                        hovered: *hovered,
                        label: SharedString::from(tip_label),
                        shortcut: tip_shortcut.clone(),
                        anchor_bounds,
                        anchor_hwnd: raw_window_hwnd_usize(win),
                    },
                    cx,
                );
            }))
            .child(BoundsProbe::new(
                IconButton::new(spec.id, spec.glyph)
                    .palette(self.palette)
                    .box_size(28.0)
                    .icon_size(spec.icon_size)
                    .ghost()
                    .disabled(spec.disabled)
                    .on_click(cx.listener(on_click)),
                move |b| {
                    let mut st = bounds_write.borrow_mut();
                    match slot {
                        FindBarButtonSlot::Prev => st.prev = Some(b),
                        FindBarButtonSlot::Next => st.next = Some(b),
                        FindBarButtonSlot::Close => st.close = Some(b),
                    }
                },
            ))
    }

    fn render_action_buttons(&self, can_step: bool, cx: &mut Context<Self>) -> gpui::Div {
        let strings = self.language.strings();
        div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .child(self.render_action_button(
                FindBarActionButtonSpec {
                    id: "find-bar-prev",
                    glyph: IconGlyph::ChevronUp,
                    icon_size: 14.5,
                    disabled: !can_step,
                    tooltip_label: strings.find_bar_prev_tooltip,
                    tooltip_shortcut: self.shortcut_hints.prev.clone(),
                    slot: FindBarButtonSlot::Prev,
                },
                |this, _, _, cx| this.emit_step(false, cx),
                cx,
            ))
            .child(self.render_action_button(
                FindBarActionButtonSpec {
                    id: "find-bar-next",
                    glyph: IconGlyph::ChevronDown,
                    icon_size: 14.5,
                    disabled: !can_step,
                    tooltip_label: strings.find_bar_next_tooltip,
                    tooltip_shortcut: self.shortcut_hints.next.clone(),
                    slot: FindBarButtonSlot::Next,
                },
                |this, _, _, cx| this.emit_step(true, cx),
                cx,
            ))
            .child(self.render_action_button(
                FindBarActionButtonSpec {
                    id: "find-bar-close",
                    glyph: IconGlyph::Close,
                    icon_size: 14.0,
                    disabled: false,
                    tooltip_label: strings.find_bar_close_tooltip,
                    tooltip_shortcut: Some(SharedString::from("Esc")),
                    slot: FindBarButtonSlot::Close,
                },
                |this, _, _, cx| this.dispatch_close(cx),
                cx,
            ))
    }
}

impl Render for FindBarPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.motion.step_motion(window, cx);

        let palette = self.palette;
        let opacity = self.motion.opacity();
        let can_step = !self.input.input.text().is_empty() && self.matches.total_matches > 0;
        let text_field = self.render_search_input(cx);
        let actions = self.render_action_buttons(can_step, cx);

        let mut root = div()
            .id("find-bar-popup")
            .relative()
            .size_full()
            .rounded(px(8.0))
            .bg(palette.popup_bg)
            .border_1()
            .border_color(palette.popup_border)
            .text_color(palette.text_primary)
            .opacity(opacity)
            .track_focus(&self.focus_handle)
            .flex()
            .flex_row()
            .items_center()
            .px(px(8.0))
            .py(px(6.0))
            .gap(px(6.0))
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(Self::handle_mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _cx| {
                    this.input.stop_dragging();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _cx| {
                    this.input.stop_dragging();
                }),
            )
            .child(div().flex_1().min_w(px(0.0)).child(text_field))
            .child(
                div()
                    .w(px(1.0))
                    .h(px(18.0))
                    .flex_shrink_0()
                    .bg(palette.control_border),
            )
            .child(actions);

        if self.input.is_dragging() {
            root = root.child(Self::render_drag_capture_layer(cx));
        }

        if let Some(probe) = self.render_test_bounds_probe(can_step) {
            root = root.child(probe);
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_counter_badge_handles_empty_pending_found_and_no_matches() {
        let pending = FindBarMatchState::default();
        assert_eq!(pending.counter_badge(""), None);
        assert_eq!(pending.counter_badge("rust"), None);
        assert!(!pending.is_no_matches("rust"));

        let no_matches = FindBarMatchState {
            active_match: 0,
            total_matches: 0,
            final_update: true,
        };
        assert_eq!(no_matches.counter_badge(""), None);
        assert_eq!(
            no_matches.counter_badge("xyz"),
            Some(("0/0".to_string(), true))
        );
        assert!(no_matches.is_no_matches("xyz"));

        let found = FindBarMatchState {
            active_match: 2,
            total_matches: 7,
            final_update: false,
        };
        assert_eq!(
            found.counter_badge("rust"),
            Some(("2/7".to_string(), false))
        );
        assert!(!found.is_no_matches("rust"));
    }
}
