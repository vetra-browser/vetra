use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, ScrollHandle, SharedString, SpringState, Window, div,
    prelude::*, px,
};
use std::rc::Rc;
use std::time::Instant;
use vetra_core::{
    BookmarkFolderOption, BookmarkId, Language, format_shortcut, is_system_close_window_shortcut,
    map_key_to_us_qwerty, normalize_bookmark_url_input,
};

use super::popup_motion::PopupAppCallback;
use crate::motion::{
    InteractiveMotion, PopupMotionState, apply_press_tint, effects_fast_spring, lerp_hsla,
    lerp_optional_hsla, spring_for_duration_ms,
};
use crate::platform::sync_popup_hwnd_rect;
use crate::text_input::{TextInputController, TextInputKeyOutcome, text_drag_capture_canvas};
use crate::widgets::{
    AnimatedCollapse, Button, ButtonSize, FLUENT_SCROLLBAR_THICKNESS_PX, IconButton, IconGlyph,
    SmoothScrollHandle, TextField, UiLabel, UiPalette, VectorIcon, VerticalScrollbar,
    new_smooth_scroll_handle, sync_window_hover_state, system_prefers_overlay_scrollbars,
};

pub const BOOKMARK_POPUP_WIDTH_PX: f32 = 356.0;
pub const BOOKMARK_POPUP_GAP_BELOW_BAR_PX: f32 = 6.0;
pub const BOOKMARK_POPUP_SLIDE_OFFSET_PX: f32 = 8.0;

const BOOKMARK_POPUP_BASE_HEIGHT_PX: f32 = 294.0;
const BOOKMARK_FOLDER_POPUP_BASE_HEIGHT_PX: f32 = 228.0;
const FOLDER_PICKER_ROW_HEIGHT_PX: f32 = 28.0;
const FOLDER_PICKER_MAX_VISIBLE_ROWS: usize = 5;
const FOLDER_PICKER_CHROME_PX: f32 = 10.0;
const NEW_FOLDER_ROW_HEIGHT_PX: f32 = 42.0;
const ERROR_ROW_HEIGHT_PX: f32 = 22.0;
const DRAWER_SPRING_MS: u32 = 145;
const HEIGHT_SETTLE_EPSILON: f32 = 0.35;

#[cfg(test)]
#[must_use]
pub const fn bookmark_popup_base_height() -> f32 {
    BOOKMARK_POPUP_BASE_HEIGHT_PX
}

#[must_use]
pub const fn bookmark_popup_base_height_for(is_folder: bool) -> f32 {
    if is_folder {
        BOOKMARK_FOLDER_POPUP_BASE_HEIGHT_PX
    } else {
        BOOKMARK_POPUP_BASE_HEIGHT_PX
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookmarkPopupSavePayload {
    pub existing_id: Option<BookmarkId>,
    pub is_folder: bool,
    pub title: String,
    pub url: String,
    pub folder_id: BookmarkId,
}

pub type BookmarkPopupSaveHandler = Rc<dyn Fn(BookmarkPopupSavePayload, &mut App)>;
pub type BookmarkPopupDeleteHandler = Rc<dyn Fn(BookmarkId, &mut App)>;
pub type BookmarkPopupCreateFolderHandler =
    Rc<dyn Fn(BookmarkId, String, &mut App) -> Option<(BookmarkId, Vec<BookmarkFolderOption>)>>;
pub type BookmarkPopupShortcutHandler = Rc<dyn Fn(String, &mut App)>;

#[derive(Clone)]
pub struct BookmarkPopupCallbacks {
    pub save: BookmarkPopupSaveHandler,
    pub delete: BookmarkPopupDeleteHandler,
    pub create_folder: BookmarkPopupCreateFolderHandler,
    pub dismiss: PopupAppCallback,
    pub dismiss_on_deactivate: PopupAppCallback,
    pub shortcut: BookmarkPopupShortcutHandler,
}

pub struct BookmarkPopupOpenProps {
    pub palette: UiPalette,
    pub language: Language,
    pub existing_id: Option<BookmarkId>,
    pub is_folder: bool,
    pub initial_title: String,
    pub initial_url: String,
    pub initial_folder_id: BookmarkId,
    pub folders: Vec<BookmarkFolderOption>,
    pub animations_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveField {
    Title,
    Url,
    NewFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BookmarkPopupDrawer {
    Closed,
    FolderPicker,
    NewFolder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PopupActivationState {
    Pending,
    Active,
    Deactivated,
}

pub struct BookmarkPopupView {
    focus_handle: FocusHandle,
    palette: UiPalette,
    language: Language,
    existing_id: Option<BookmarkId>,
    is_folder: bool,
    title_input: TextInputController,
    url_input: TextInputController,
    new_folder_input: TextInputController,
    active_field: ActiveField,
    selected_folder_id: BookmarkId,
    folders: Vec<BookmarkFolderOption>,
    drawer: BookmarkPopupDrawer,
    folder_scroll_handle: ScrollHandle,
    folder_smooth_scroll: SmoothScrollHandle,
    error_message: Option<SharedString>,
    animations_enabled: bool,
    phase_motion: PopupMotionState,
    height_spring: SpringState,
    last_motion_step: Instant,
    was_animating_height: bool,
    activation_state: PopupActivationState,
    popup_hwnd: usize,
    target_x_px: i32,
    target_y_px: i32,
    scale_factor: f32,
    last_synced_rect_px: Option<(i32, i32, i32, i32)>,
    on_exit_complete: Option<PopupAppCallback>,
    callbacks: BookmarkPopupCallbacks,
}

impl BookmarkPopupView {
    pub fn new(
        props: BookmarkPopupOpenProps,
        callbacks: BookmarkPopupCallbacks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let now = Instant::now();
        let mut title_input = TextInputController::new(props.initial_title, now);
        title_input.focus_select_all(now);
        let url_input = TextInputController::new(props.initial_url, now);
        let new_folder_input = TextInputController::new("", now);
        let folder_scroll_handle = ScrollHandle::new();
        let folder_smooth_scroll = new_smooth_scroll_handle();

        let on_dismiss = callbacks.dismiss.clone();
        window.on_window_should_close(cx, move |_win, cx| {
            on_dismiss(cx);
            false
        });

        cx.observe_window_activation(window, |this, win, cx| {
            if win.is_window_active() {
                this.activation_state = PopupActivationState::Active;
            } else if this.activation_state == PopupActivationState::Active {
                this.activation_state = PopupActivationState::Deactivated;
                if !this.phase_motion.is_closing() {
                    this.trigger_dismiss_from_deactivation(cx);
                }
            }
        })
        .detach();

        let activation_state = if window.is_window_active() {
            PopupActivationState::Active
        } else {
            PopupActivationState::Pending
        };

        let base_h = bookmark_popup_base_height_for(props.is_folder);
        Self {
            focus_handle,
            palette: props.palette,
            language: props.language,
            existing_id: props.existing_id,
            is_folder: props.is_folder,
            title_input,
            url_input,
            new_folder_input,
            active_field: ActiveField::Title,
            selected_folder_id: props.initial_folder_id,
            folders: props.folders,
            drawer: BookmarkPopupDrawer::Closed,
            folder_scroll_handle,
            folder_smooth_scroll,
            error_message: None,
            animations_enabled: props.animations_enabled,
            phase_motion: PopupMotionState::new(props.animations_enabled),
            height_spring: SpringState {
                position: base_h,
                velocity: 0.0,
            },
            last_motion_step: now,
            was_animating_height: false,
            activation_state,
            popup_hwnd: 0,
            target_x_px: 0,
            target_y_px: 0,
            scale_factor: 1.0,
            last_synced_rect_px: None,
            on_exit_complete: None,
            callbacks,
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

    #[must_use]
    pub const fn is_window_active_tracked(&self) -> bool {
        matches!(self.activation_state, PopupActivationState::Active)
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_left_px: i32,
        target_top_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.popup_hwnd = popup_hwnd;
        self.target_x_px = target_left_px;
        self.target_y_px = target_top_px;
        self.scale_factor = scale_factor.max(0.5);
        self.last_synced_rect_px = None;
        self.phase_motion.begin_enter(Instant::now());
        cx.notify();
    }

    pub fn begin_exit(&mut self, on_complete: PopupAppCallback, cx: &mut Context<Self>) -> bool {
        if self.phase_motion.is_closing() {
            return false;
        }
        self.on_exit_complete = Some(on_complete);
        let started = self.phase_motion.begin_exit(Instant::now());
        cx.notify();
        started
    }

    fn folder_picker_target_height(&self) -> f32 {
        if self.drawer != BookmarkPopupDrawer::FolderPicker {
            return 0.0;
        }
        let visible_rows = self.folders.len().clamp(1, FOLDER_PICKER_MAX_VISIBLE_ROWS);
        vetra_core::num::usize_to_f32(visible_rows) * FOLDER_PICKER_ROW_HEIGHT_PX
            + FOLDER_PICKER_CHROME_PX
            + 6.0
    }

    fn target_height_logical(&self) -> f32 {
        let mut h = bookmark_popup_base_height_for(self.is_folder);
        h += self.folder_picker_target_height();
        if self.drawer == BookmarkPopupDrawer::NewFolder {
            h += NEW_FOLDER_ROW_HEIGHT_PX;
        }
        if self.error_message.is_some() {
            h += ERROR_ROW_HEIGHT_PX;
        }
        h
    }

    fn set_active_field(&mut self, field: ActiveField, select_all: bool) {
        let now = Instant::now();
        self.active_field = field;
        self.title_input.focused = field == ActiveField::Title;
        self.url_input.focused = field == ActiveField::Url;
        self.new_folder_input.focused = field == ActiveField::NewFolder;
        if field != ActiveField::Title {
            self.title_input.stop_dragging();
        }
        if field != ActiveField::Url {
            self.url_input.stop_dragging();
        }
        if field != ActiveField::NewFolder {
            self.new_folder_input.stop_dragging();
        }
        let active = self.active_controller_mut();
        active.caret_active_at = now;
        if select_all {
            active.input.select_all();
        }
    }

    fn active_controller_mut(&mut self) -> &mut TextInputController {
        match self.active_field {
            ActiveField::Title => &mut self.title_input,
            ActiveField::Url => &mut self.url_input,
            ActiveField::NewFolder => &mut self.new_folder_input,
        }
    }

    fn any_text_dragging(&self) -> bool {
        self.title_input.is_dragging()
            || self.url_input.is_dragging()
            || self.new_folder_input.is_dragging()
    }

    fn stop_all_drags(&mut self) -> bool {
        let a = self.title_input.stop_dragging();
        let b = self.url_input.stop_dragging();
        let c = self.new_folder_input.stop_dragging();
        a || b || c
    }

    fn selected_folder_label(&self) -> SharedString {
        if let Some(opt) = self
            .folders
            .iter()
            .find(|f| f.id == self.selected_folder_id)
        {
            return SharedString::from(opt.title.clone());
        }
        SharedString::from(self.language.strings().bookmarks_root_folder)
    }

    fn submit_new_folder(&mut self, cx: &mut Context<Self>) {
        let name = self.new_folder_input.input.text().trim().to_string();
        if name.is_empty() {
            self.error_message = Some(SharedString::from(
                self.language.strings().bookmarks_error_empty_folder_name,
            ));
            cx.notify();
            return;
        }
        self.error_message = None;
        let parent_id = self.selected_folder_id;
        let created = (self.callbacks.create_folder)(parent_id, name, cx);
        if let Some((new_id, updated_folders)) = created {
            self.folders = updated_folders;
            self.selected_folder_id = new_id;
            self.drawer = BookmarkPopupDrawer::Closed;
            self.new_folder_input.input.set_text("");
            self.set_active_field(ActiveField::Title, false);
        }
        cx.notify();
    }

    fn submit_bookmark(&mut self, cx: &mut Context<Self>) {
        if self.phase_motion.is_closing() {
            return;
        }
        let title = self.title_input.input.text().trim().to_string();
        if self.is_folder {
            if title.is_empty() {
                self.error_message = Some(SharedString::from(
                    self.language.strings().bookmarks_error_empty_folder_name,
                ));
                self.set_active_field(ActiveField::Title, false);
                cx.notify();
                return;
            }
            let payload = BookmarkPopupSavePayload {
                existing_id: self.existing_id,
                is_folder: true,
                title,
                url: String::new(),
                folder_id: self.selected_folder_id,
            };
            let on_save = self.callbacks.save.clone();
            cx.defer(move |cx| on_save(payload, cx));
            return;
        }
        let raw_url = self.url_input.input.text().to_string();
        let Some(url) = normalize_bookmark_url_input(&raw_url) else {
            self.error_message = Some(SharedString::from(
                self.language.strings().bookmarks_error_empty_url,
            ));
            self.set_active_field(ActiveField::Url, false);
            cx.notify();
            return;
        };
        let payload = BookmarkPopupSavePayload {
            existing_id: self.existing_id,
            is_folder: false,
            title,
            url,
            folder_id: self.selected_folder_id,
        };
        let on_save = self.callbacks.save.clone();
        cx.defer(move |cx| on_save(payload, cx));
    }

    fn trigger_delete(&mut self, cx: &mut Context<Self>) {
        if self.phase_motion.is_closing() {
            return;
        }
        if let Some(id) = self.existing_id {
            let on_delete = self.callbacks.delete.clone();
            cx.defer(move |cx| on_delete(id, cx));
        }
    }

    fn trigger_dismiss(&mut self, cx: &mut Context<Self>) {
        if self.phase_motion.is_closing() {
            return;
        }
        let on_dismiss = self.callbacks.dismiss.clone();
        cx.defer(move |cx| on_dismiss(cx));
    }

    fn trigger_dismiss_from_deactivation(&mut self, cx: &mut Context<Self>) {
        if self.phase_motion.is_closing() {
            return;
        }
        let on_deactivate = self.callbacks.dismiss_on_deactivate.clone();
        cx.defer(move |cx| on_deactivate(cx));
    }

    fn cycle_field(&mut self, backwards: bool) {
        let order: &[ActiveField] = if self.is_folder {
            if self.drawer == BookmarkPopupDrawer::NewFolder {
                &[ActiveField::Title, ActiveField::NewFolder]
            } else {
                &[ActiveField::Title]
            }
        } else if self.drawer == BookmarkPopupDrawer::NewFolder {
            &[ActiveField::Title, ActiveField::Url, ActiveField::NewFolder]
        } else {
            &[ActiveField::Title, ActiveField::Url]
        };
        let idx = order
            .iter()
            .position(|&f| f == self.active_field)
            .unwrap_or(0);
        let next_idx = if backwards {
            (idx + order.len() - 1) % order.len()
        } else {
            (idx + 1) % order.len()
        };
        self.set_active_field(order[next_idx], true);
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _win: &mut Window, cx: &mut Context<Self>) {
        if self.phase_motion.is_closing() {
            return;
        }
        let ks = &ev.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;
        let canonical =
            map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_ascii_lowercase());

        if let Some(shortcut) = format_shortcut(ctrl, shift, alt, &ks.key)
            && is_system_close_window_shortcut(&shortcut)
        {
            self.trigger_dismiss(cx);
            return;
        }

        if !ctrl && !alt && !shift && canonical == "escape" {
            match self.drawer {
                BookmarkPopupDrawer::NewFolder => {
                    self.drawer = BookmarkPopupDrawer::Closed;
                    self.error_message = None;
                    self.set_active_field(ActiveField::Title, false);
                    cx.notify();
                }
                BookmarkPopupDrawer::FolderPicker => {
                    self.drawer = BookmarkPopupDrawer::Closed;
                    cx.notify();
                }
                BookmarkPopupDrawer::Closed => {
                    self.trigger_dismiss(cx);
                }
            }
            return;
        }

        if !ctrl && !alt && canonical == "tab" {
            self.cycle_field(shift);
            cx.notify();
            return;
        }

        if !ctrl && !alt && !shift && canonical == "enter" {
            if self.active_field == ActiveField::NewFolder {
                self.submit_new_folder(cx);
            } else {
                self.submit_bookmark(cx);
            }
            return;
        }

        let outcome = self
            .active_controller_mut()
            .handle_key_down(ev, &canonical, cx);
        match outcome {
            TextInputKeyOutcome::TextChanged => {
                self.error_message = None;
                cx.notify();
            }
            TextInputKeyOutcome::Handled
            | TextInputKeyOutcome::Submitted
            | TextInputKeyOutcome::Escaped => {
                cx.notify();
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

    fn step_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (f32, f32) {
        let now = Instant::now();
        let reduce_motion = !self.animations_enabled || cx.reduce_motion();
        let phase_frame = self.phase_motion.step(now);
        let phase = phase_frame.phase;
        let phase_animating = phase_frame.animating;
        let exit_done = phase_frame.should_close;

        let target_h = self.target_height_logical();
        let height_animating = if reduce_motion || self.phase_motion.is_closing() {
            self.height_spring = SpringState {
                position: target_h,
                velocity: 0.0,
            };
            self.was_animating_height = false;
            false
        } else {
            let raw_dt = now
                .saturating_duration_since(self.last_motion_step)
                .as_secs_f32();
            let dt = if self.was_animating_height {
                raw_dt.min(0.05)
            } else {
                raw_dt.min(1.0 / 120.0)
            };
            if (self.height_spring.position - target_h).abs() > HEIGHT_SETTLE_EPSILON
                || self.height_spring.velocity.abs() > 2.0
            {
                let cfg = spring_for_duration_ms(DRAWER_SPRING_MS, 1.0)
                    .unwrap_or_else(effects_fast_spring);
                self.height_spring = cfg.step(self.height_spring, target_h, dt.max(1.0 / 240.0));
                let settled = (self.height_spring.position - target_h).abs()
                    <= HEIGHT_SETTLE_EPSILON
                    && self.height_spring.velocity.abs() <= 4.0;
                if settled {
                    self.height_spring = SpringState {
                        position: target_h,
                        velocity: 0.0,
                    };
                }
                self.was_animating_height = !settled;
                !settled
            } else {
                self.height_spring = SpringState {
                    position: target_h,
                    velocity: 0.0,
                };
                self.was_animating_height = false;
                false
            }
        };
        self.last_motion_step = now;

        let current_h = self
            .height_spring
            .position
            .max(BOOKMARK_POPUP_BASE_HEIGHT_PX);
        let slide_y = -BOOKMARK_POPUP_SLIDE_OFFSET_PX * (1.0 - phase);

        if self.popup_hwnd != 0 {
            let sf = self.scale_factor;
            let x_px = self.target_x_px;
            let y_px = self.target_y_px + vetra_core::num::f32_to_i32((slide_y * sf).round());
            let w_px = vetra_core::num::f32_to_i32((BOOKMARK_POPUP_WIDTH_PX * sf).round().max(1.0));
            let h_px = vetra_core::num::f32_to_i32((current_h * sf).round().max(1.0));
            let rect = (x_px, y_px, w_px, h_px);
            if self.last_synced_rect_px != Some(rect) {
                self.last_synced_rect_px = Some(rect);
                let hwnd = self.popup_hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        sync_popup_hwnd_rect(hwnd, x_px, y_px, w_px, h_px, true, true);
                    })
                    .detach();
            }
        }

        if exit_done && let Some(cb) = self.on_exit_complete.take() {
            cx.defer(move |cx| cb(cx));
        }

        if phase_animating || height_animating {
            window.request_animation_frame();
        }
        (phase, current_h)
    }

    fn render_folder_trigger(&self, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let selected_label = self.selected_folder_label();
        let picker_open = self.drawer == BookmarkPopupDrawer::FolderPicker;
        let trigger_entity = cx.entity().downgrade();

        InteractiveMotion::new("bookmark-popup-folder-trigger", move |frame| {
            let bg = lerp_hsla(
                p.control_bg,
                p.control_hover_bg,
                frame.hover.max(frame.active * 0.5),
            );
            let bg = apply_press_tint(bg, frame.press);
            let border = lerp_hsla(
                lerp_hsla(p.control_border, p.card_hover_border, frame.hover),
                p.accent_border,
                frame.active,
            );
            let entity = trigger_entity.clone();
            #[cfg_attr(
                not(test),
                expect(
                    unused_mut,
                    reason = "mutated only in #[cfg(test)] to attach debug selectors"
                )
            )]
            let mut el = div()
                .id("bookmark-popup-folder-trigger")
                .flex_1()
                .min_w(px(0.0))
                .h(px(34.0))
                .px(px(10.0))
                .rounded(px(7.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .cursor_default()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .on_click(move |_, _, cx| {
                    let _ = entity.update(cx, |this, cx| {
                        this.drawer = if this.drawer == BookmarkPopupDrawer::FolderPicker {
                            BookmarkPopupDrawer::Closed
                        } else {
                            BookmarkPopupDrawer::FolderPicker
                        };
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(p.accent_border)
                        .child(VectorIcon::new(IconGlyph::Folder).size(14.5)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.5))
                        .text_color(p.text_primary)
                        .truncate()
                        .child(UiLabel::new(selected_label.clone())),
                )
                .child(
                    div().flex_shrink_0().text_color(p.text_muted).child(
                        VectorIcon::new(if picker_open {
                            IconGlyph::ChevronUp
                        } else {
                            IconGlyph::ChevronDown
                        })
                        .size(14.0),
                    ),
                );
            #[cfg(test)]
            {
                el = el.debug_selector(|| "bookmark-popup-folder-trigger".to_string());
            }
            el
        })
        .active(picker_open)
        .hover_spring(Some(effects_fast_spring()))
    }

    fn render_folder_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let s = self.language.strings();
        let new_folder_open = self.drawer == BookmarkPopupDrawer::NewFolder;
        let trigger = self.render_folder_trigger(cx);

        let add_folder_btn =
            IconButton::new("bookmark-popup-new-folder-btn", IconGlyph::FolderPlus)
                .palette(p)
                .box_size(34.0)
                .icon_size(15.0)
                .active(new_folder_open)
                .tooltip(s.bookmarks_tooltip_new_subfolder)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.error_message = None;
                    if this.drawer == BookmarkPopupDrawer::NewFolder {
                        this.drawer = BookmarkPopupDrawer::Closed;
                        this.set_active_field(ActiveField::Title, false);
                    } else {
                        this.drawer = BookmarkPopupDrawer::NewFolder;
                        this.new_folder_input.input.set_text("");
                        this.set_active_field(ActiveField::NewFolder, false);
                    }
                    cx.notify();
                }));

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .line_height(px(16.0))
                    .text_color(p.text_muted)
                    .child(s.bookmarks_field_folder),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(trigger)
                    .child(add_folder_btn),
            )
    }

    fn render_folder_option_row(
        folder: &BookmarkFolderOption,
        selected_folder_id: BookmarkId,
        palette: &UiPalette,
        entity: gpui::WeakEntity<Self>,
    ) -> impl IntoElement {
        let palette = *palette;
        let fid = folder.id;
        let is_selected = fid == selected_folder_id;
        let indent = vetra_core::num::usize_to_f32(folder.depth.min(6)) * 14.0;
        let label = SharedString::from(folder.title.clone());
        InteractiveMotion::new(("bookmark-popup-folder-opt", fid.0), move |frame| {
            let weak = entity.clone();
            let bg = lerp_optional_hsla(
                is_selected.then_some(palette.accent_bg.opacity(0.28)),
                Some(palette.popup_item_hover_bg),
                frame.hover,
            );
            let text_col = if is_selected {
                palette.text_strong
            } else {
                palette.text_primary
            };
            #[cfg_attr(
                not(test),
                expect(
                    unused_mut,
                    reason = "mutated only in #[cfg(test)] to attach debug selectors"
                )
            )]
            let mut row_el = div()
                .id(("bookmark-popup-folder-opt", fid.0))
                .w_full()
                .h(px(FOLDER_PICKER_ROW_HEIGHT_PX))
                .pl(px(8.0 + indent))
                .pr(px(8.0))
                .rounded(px(5.0))
                .cursor_default()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .when_some(bg, gpui::Styled::bg)
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.selected_folder_id = fid;
                        this.drawer = BookmarkPopupDrawer::Closed;
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(if is_selected {
                            palette.accent_border
                        } else {
                            palette.text_muted
                        })
                        .child(VectorIcon::new(IconGlyph::Folder).size(13.5)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .text_color(text_col)
                        .truncate()
                        .child(UiLabel::new(label.clone())),
                )
                .when(is_selected, |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .text_color(palette.accent_border)
                            .child(VectorIcon::new(IconGlyph::Check).size(13.0)),
                    )
                });
            #[cfg(test)]
            {
                row_el =
                    row_el.debug_selector(move || format!("bookmark-popup-folder-opt:{}", fid.0));
            }
            row_el
        })
        .active(is_selected)
        .pressable(false)
    }

    fn render_folder_picker_drawer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.drawer == BookmarkPopupDrawer::FolderPicker;
        let p = self.palette;
        let overlay_scrollbars = system_prefers_overlay_scrollbars();
        let visible_rows = self.folders.len().clamp(1, FOLDER_PICKER_MAX_VISIBLE_ROWS);
        let list_h = vetra_core::num::usize_to_f32(visible_rows) * FOLDER_PICKER_ROW_HEIGHT_PX
            + FOLDER_PICKER_CHROME_PX;
        let folders = self.folders.clone();
        let selected_folder_id = self.selected_folder_id;
        let scroll_handle = self.folder_scroll_handle.clone();
        let smooth_scroll = self.folder_smooth_scroll.clone();
        let entity = cx.entity().downgrade();

        AnimatedCollapse::new("bookmark-popup-folder-drawer", open, move || {
            let mut list = div()
                .id("bookmark-popup-folder-list")
                .w_full()
                .max_h(px(list_h - 2.0))
                .p(px(4.0))
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&scroll_handle)
                .on_scroll(|_, window, _| window.refresh());
            if !overlay_scrollbars {
                list = list.pr(px(FLUENT_SCROLLBAR_THICKNESS_PX + 2.0));
            }

            for folder in &folders {
                list = list.child(Self::render_folder_option_row(
                    folder,
                    selected_folder_id,
                    &p,
                    entity.clone(),
                ));
            }

            div()
                .relative()
                .w_full()
                .h(px(list_h))
                .rounded(px(7.0))
                .border_1()
                .border_color(p.card_border)
                .bg(p.card_bg)
                .overflow_hidden()
                .child(list)
                .child(
                    VerticalScrollbar::new(
                        "bookmark-popup-folder-scrollbar",
                        scroll_handle.clone(),
                    )
                    .smooth_scroll(smooth_scroll.clone())
                    .overlay(overlay_scrollbars)
                    .palette(p),
                )
        })
        .top_gap_px(6.0)
        .fast(true)
    }

    fn render_new_folder_drawer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.drawer == BookmarkPopupDrawer::NewFolder;
        let p = self.palette;
        let s = self.language.strings();
        let val = self.new_folder_input.input.text().to_string();
        let focused = self.new_folder_input.focused;
        let cursor = self.new_folder_input.input.cursor();
        let selection = self.new_folder_input.input.selected_range();
        let caret_at = self.new_folder_input.caret_active_at;
        let line = self.new_folder_input.shaped_line.clone();
        let origin_x = self.new_folder_input.text_origin_x.clone();
        let on_down = cx.listener(|this, ev: &MouseDownEvent, win, cx| {
            this.focus_handle.focus(win, cx);
            this.set_active_field(ActiveField::NewFolder, false);
            this.new_folder_input.handle_mouse_down(
                f32::from(ev.position.x),
                ev.click_count,
                ev.modifiers.shift,
                Instant::now(),
            );
            cx.notify();
        });
        let on_create = cx.listener(|this, _, _, cx| {
            this.submit_new_folder(cx);
        });

        AnimatedCollapse::new("bookmark-popup-new-folder-drawer", open, move || {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div().flex_1().min_w(px(0.0)).child(
                        TextField::new("bookmark-popup-new-folder-input", val)
                            .placeholder(s.bookmarks_field_folder_name_placeholder)
                            .focused(focused)
                            .cursor(cursor)
                            .selection(selection)
                            .caret_active_at(caret_at)
                            .text_metrics(line, origin_x)
                            .palette(p)
                            .on_mouse_down(on_down),
                    ),
                )
                .child(
                    Button::new(
                        "bookmark-popup-create-folder-btn",
                        s.bookmarks_create_button,
                    )
                    .primary()
                    .size(ButtonSize::Lg)
                    .palette(p)
                    .on_click(on_create),
                )
        })
        .top_gap_px(8.0)
        .fast(true)
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let s = self.language.strings();
        let is_editing = self.existing_id.is_some();
        let primary_label = if is_editing {
            s.bookmarks_save_button
        } else if self.is_folder {
            s.bookmarks_create_button
        } else {
            s.bookmarks_add_button
        };
        let submit_disabled = if self.is_folder {
            self.title_input.input.text().trim().is_empty()
        } else {
            self.url_input.input.text().trim().is_empty()
        };

        div()
            .w_full()
            .mt(px(14.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(div().flex().items_center().when(is_editing, |slot| {
                slot.child(
                    Button::new("bookmark-popup-delete-btn", s.bookmarks_delete_button)
                        .size(ButtonSize::Md)
                        .icon(IconGlyph::Trash2)
                        .danger_on_hover()
                        .palette(p)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.trigger_delete(cx);
                        })),
                )
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Button::new("bookmark-popup-cancel-btn", s.bookmarks_cancel_button)
                            .size(ButtonSize::Md)
                            .palette(p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trigger_dismiss(cx);
                            })),
                    )
                    .child(
                        Button::new("bookmark-popup-save-btn", primary_label)
                            .primary()
                            .size(ButtonSize::Md)
                            .disabled(submit_disabled)
                            .palette(p)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_bookmark(cx);
                            })),
                    ),
            )
    }
    fn render_labeled_field(
        &self,
        id: &'static str,
        label: &'static str,
        placeholder: &'static str,
        field: ActiveField,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let ctrl = match field {
            ActiveField::Title => &self.title_input,
            ActiveField::Url => &self.url_input,
            ActiveField::NewFolder => &self.new_folder_input,
        };
        div()
            .w_full()
            .mt(px(10.0))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .line_height(px(16.0))
                    .text_color(p.text_muted)
                    .child(label),
            )
            .child(
                TextField::new(id, ctrl.input.text().to_string())
                    .placeholder(placeholder)
                    .focused(ctrl.focused)
                    .cursor(ctrl.input.cursor())
                    .selection(ctrl.input.selected_range())
                    .caret_active_at(ctrl.caret_active_at)
                    .text_metrics(ctrl.shaped_line.clone(), ctrl.text_origin_x.clone())
                    .palette(p)
                    .on_mouse_down(cx.listener(move |this, ev: &MouseDownEvent, win, cx| {
                        this.focus_handle.focus(win, cx);
                        this.set_active_field(field, false);
                        this.active_controller_mut().handle_mouse_down(
                            f32::from(ev.position.x),
                            ev.click_count,
                            ev.modifiers.shift,
                            Instant::now(),
                        );
                        cx.notify();
                    })),
            )
    }

    fn render_drag_capture_layer(cx: &Context<Self>) -> impl IntoElement {
        let weak_move = cx.entity().downgrade();
        let weak_up = cx.entity().downgrade();
        text_drag_capture_canvas(
            move |event: &MouseMoveEvent, _win, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    let x = f32::from(event.position.x);
                    let _ = weak_move.update(cx, |this, cx| {
                        let now = Instant::now();
                        let changed = this.title_input.handle_drag_move(x, now)
                            || this.url_input.handle_drag_move(x, now)
                            || this.new_folder_input.handle_drag_move(x, now);
                        if changed {
                            cx.notify();
                        }
                    });
                } else if f32::from(event.position.x) > -10_000.0 {
                    let _ = weak_move.update(cx, |this, cx| {
                        if this.stop_all_drags() {
                            cx.notify();
                        }
                    });
                }
            },
            move |event: &MouseUpEvent, _win, cx| {
                if event.button == MouseButton::Left {
                    let _ = weak_up.update(cx, |this, cx| {
                        if this.stop_all_drags() {
                            cx.notify();
                        }
                    });
                }
            },
        )
    }
    fn handle_root_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.pressed_button == Some(MouseButton::Left) {
            let x = f32::from(ev.position.x);
            let now = Instant::now();
            let changed = self.title_input.handle_drag_move(x, now)
                || self.url_input.handle_drag_move(x, now)
                || self.new_folder_input.handle_drag_move(x, now);
            if changed {
                cx.notify();
            }
        }
    }

    fn handle_root_mouse_up(
        &mut self,
        _ev: &MouseUpEvent,
        _win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.stop_all_drags() {
            cx.notify();
        }
    }
}

impl Render for BookmarkPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        let (phase, _current_h) = self.step_motion(window, cx);
        let p = self.palette;
        let s = self.language.strings();
        let heading = match (self.is_folder, self.existing_id.is_some()) {
            (true, true) => s.bookmarks_edit_folder,
            (true, false) => s.bookmarks_new_folder,
            (false, true) => s.bookmarks_edit_bookmark,
            (false, false) => s.bookmarks_add_bookmark,
        };
        let title_placeholder = if self.is_folder {
            s.bookmarks_field_folder_name_placeholder
        } else {
            s.bookmarks_field_name_placeholder
        };
        let has_err = self.error_message.is_some();
        let err_text = self.error_message.clone().unwrap_or_default();

        let mut root = div()
            .id("bookmark-popup-root")
            .size_full()
            .rounded(px(8.0))
            .bg(p.popup_bg)
            .border_1()
            .border_color(p.popup_border)
            .opacity(phase)
            .p(px(14.0))
            .flex()
            .flex_col()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(Self::handle_root_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_root_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::handle_root_mouse_up))
            .child(
                div()
                    .w_full()
                    .text_size(px(15.0))
                    .line_height(px(20.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text_strong)
                    .child(heading),
            )
            .child(self.render_labeled_field(
                "bookmark-popup-title-input",
                s.bookmarks_field_name,
                title_placeholder,
                ActiveField::Title,
                cx,
            ))
            .when(!self.is_folder, |el| {
                el.child(self.render_labeled_field(
                    "bookmark-popup-url-input",
                    s.bookmarks_field_url,
                    s.bookmarks_field_url_placeholder,
                    ActiveField::Url,
                    cx,
                ))
            })
            .child(
                div()
                    .w_full()
                    .mt(px(10.0))
                    .flex()
                    .flex_col()
                    .child(self.render_folder_row(cx))
                    .child(self.render_folder_picker_drawer(cx))
                    .child(self.render_new_folder_drawer(cx)),
            )
            .child(
                AnimatedCollapse::new("bookmark-popup-error", has_err, move || {
                    div()
                        .text_size(px(12.5))
                        .line_height(px(16.0))
                        .text_color(p.danger_text)
                        .child(err_text)
                })
                .top_gap_px(6.0)
                .fast(true),
            )
            .child(self.render_footer(cx));

        if self.any_text_dragging() {
            root = root.child(Self::render_drag_capture_layer(cx));
        }

        root
    }
}
