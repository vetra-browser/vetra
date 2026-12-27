use gpui::{
    App, Bounds, Context, IntoElement, KeyDownEvent, Pixels, Render, SharedString, Window, canvas,
    div, prelude::*, px,
};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;
use vetra_core::{
    Language, can_step_page_zoom_in, can_step_page_zoom_out, format_shortcut, format_zoom_percent,
    map_key_to_us_qwerty,
};

use crate::motion::{
    POPUP_ENTER_DURATION, POPUP_EXIT_DURATION, m3_emphasized_accelerate, m3_standard,
};
use crate::platform::{make_popup_hwnd_clickthrough, raw_window_hwnd_usize, sync_popup_hwnd_rect};
use crate::widgets::{BoundsProbe, IconButton, IconGlyph, UiPalette, sync_window_hover_state};

pub const PAGE_ZOOM_POPUP_WIDTH_PX: f32 = 252.0;
pub const PAGE_ZOOM_GAP_BELOW_BAR_PX: f32 = 6.0;
pub const PAGE_ZOOM_SLIDE_OFFSET_PX: f32 = 8.0;
const PAGE_ZOOM_CONTROLS_HEIGHT_PX: f32 = 32.0;
const PAGE_ZOOM_ANON_GAP_PX: f32 = 8.0;
const PAGE_ZOOM_ANON_HEIGHT_PX: f32 = 16.0;

pub const fn page_zoom_popup_height(is_anonymous: bool) -> f32 {
    let anon_extra = if is_anonymous {
        PAGE_ZOOM_ANON_GAP_PX + PAGE_ZOOM_ANON_HEIGHT_PX
    } else {
        0.0
    };
    // 2px outer border + 20px vertical padding + 32px controls = 54px.
    54.0 + anon_extra
}

pub const fn page_zoom_icon_glyph(zoom_percent: u16, default_zoom_percent: u16) -> IconGlyph {
    if zoom_percent > default_zoom_percent {
        IconGlyph::ZoomIn
    } else if zoom_percent < default_zoom_percent {
        IconGlyph::ZoomOut
    } else {
        IconGlyph::Search
    }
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

pub type PageZoomActionHandler = Rc<dyn Fn(&mut App)>;
pub type PageZoomShortcutHandler = Rc<dyn Fn(String, &mut App)>;

#[derive(Default)]
struct PageZoomTestBounds {
    zoom_out: Option<Bounds<Pixels>>,
    zoom_in: Option<Bounds<Pixels>>,
    reset: Option<Bounds<Pixels>>,
    last_written: String,
}

pub struct PageZoomPopupView {
    palette: UiPalette,
    language: Language,
    zoom_percent: u16,
    can_reset: bool,
    is_anonymous: bool,
    animations_enabled: bool,
    entered: bool,
    closing: bool,
    phase: f32,
    exit_from_phase: f32,
    anim_started_at: Option<Instant>,
    popup_hwnd: usize,
    target_x_px: i32,
    target_y_px: i32,
    width_logical: f32,
    height_logical: f32,
    scale_factor: f32,
    terminal_action_dispatched: bool,
    last_synced_rect_px: Option<(i32, i32, i32, i32)>,
    test_bounds: Rc<RefCell<PageZoomTestBounds>>,
    on_zoom_out: PageZoomActionHandler,
    on_zoom_in: PageZoomActionHandler,
    on_reset: PageZoomActionHandler,
    on_dismiss: PageZoomActionHandler,
    on_shortcut: PageZoomShortcutHandler,
    on_exit_complete: Option<PageZoomActionHandler>,
}

impl PageZoomPopupView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        palette: UiPalette,
        language: Language,
        zoom_percent: u16,
        default_zoom_percent: u16,
        has_custom_site_zoom: bool,
        is_anonymous: bool,
        animations_enabled: bool,
        on_zoom_out: PageZoomActionHandler,
        on_zoom_in: PageZoomActionHandler,
        on_reset: PageZoomActionHandler,
        on_dismiss: PageZoomActionHandler,
        on_shortcut: PageZoomShortcutHandler,
    ) -> Self {
        let height_logical = page_zoom_popup_height(is_anonymous);
        Self {
            palette,
            language,
            zoom_percent,
            can_reset: has_custom_site_zoom || zoom_percent != default_zoom_percent,
            is_anonymous,
            animations_enabled,
            entered: !animations_enabled,
            closing: false,
            phase: if animations_enabled { 0.0 } else { 1.0 },
            exit_from_phase: 1.0,
            anim_started_at: None,
            popup_hwnd: 0,
            target_x_px: 0,
            target_y_px: 0,
            width_logical: PAGE_ZOOM_POPUP_WIDTH_PX,
            height_logical,
            scale_factor: 1.0,
            terminal_action_dispatched: false,
            last_synced_rect_px: None,
            test_bounds: Rc::new(RefCell::new(PageZoomTestBounds::default())),
            on_zoom_out,
            on_zoom_in,
            on_reset,
            on_dismiss,
            on_shortcut,
            on_exit_complete: None,
        }
    }

    pub fn set_palette(&mut self, palette: UiPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.language = language;
        cx.notify();
    }

    pub fn set_zoom_state(
        &mut self,
        zoom_percent: u16,
        default_zoom_percent: u16,
        has_custom_site_zoom: bool,
        cx: &mut Context<Self>,
    ) {
        self.zoom_percent = zoom_percent;
        self.can_reset = has_custom_site_zoom || zoom_percent != default_zoom_percent;
        cx.notify();
    }

    pub fn begin_enter(
        &mut self,
        popup_hwnd: usize,
        target_x_px: i32,
        target_y_px: i32,
        scale_factor: f32,
        cx: &mut Context<Self>,
    ) {
        self.popup_hwnd = popup_hwnd;
        self.target_x_px = target_x_px;
        self.target_y_px = target_y_px;
        self.scale_factor = if scale_factor.is_finite() && scale_factor > 0.01 {
            scale_factor
        } else {
            1.0
        };
        self.entered = true;
        if self.animations_enabled && !self.closing {
            self.phase = 0.0;
            self.anim_started_at = Some(Instant::now());
        } else {
            self.phase = 1.0;
            self.anim_started_at = None;
        }
        cx.notify();
    }

    pub fn begin_exit(
        &mut self,
        on_complete: PageZoomActionHandler,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.closing {
            return true;
        }
        self.closing = true;
        if self.popup_hwnd != 0 {
            make_popup_hwnd_clickthrough(self.popup_hwnd);
        }
        if !self.animations_enabled || self.phase <= 0.01 {
            self.phase = 0.0;
            self.anim_started_at = None;
            on_complete(cx);
            return false;
        }
        self.exit_from_phase = self.phase.clamp(0.0, 1.0);
        self.anim_started_at = Some(Instant::now());
        self.on_exit_complete = Some(on_complete);
        cx.notify();
        true
    }

    fn dispatch_live(&self, cb: &PageZoomActionHandler, cx: &mut Context<Self>) {
        if self.closing || self.terminal_action_dispatched {
            return;
        }
        let cb = cb.clone();
        cx.defer(move |cx| cb(cx));
    }

    fn dispatch_terminal(&mut self, cb: &PageZoomActionHandler, cx: &mut Context<Self>) {
        if self.closing || self.terminal_action_dispatched {
            return;
        }
        self.terminal_action_dispatched = true;
        let cb = cb.clone();
        cx.defer(move |cx| cb(cx));
    }

    fn step_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mut needs_frame = false;
        if let Some(started) = self.anim_started_at {
            if self.closing {
                let raw = (now.saturating_duration_since(started).as_secs_f32()
                    / POPUP_EXIT_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                let eased = m3_emphasized_accelerate(raw);
                self.phase = (self.exit_from_phase * (1.0 - eased)).clamp(0.0, 1.0);
                if raw >= 1.0 || self.phase <= 0.005 {
                    self.phase = 0.0;
                    self.anim_started_at = None;
                    if let Some(done) = self.on_exit_complete.take() {
                        cx.defer(move |cx| done(cx));
                    }
                } else {
                    needs_frame = true;
                }
            } else {
                let raw = (now.saturating_duration_since(started).as_secs_f32()
                    / POPUP_ENTER_DURATION.as_secs_f32())
                .clamp(0.0, 1.0);
                self.phase = m3_standard(raw).clamp(0.0, 1.0);
                if raw >= 1.0 {
                    self.phase = 1.0;
                    self.anim_started_at = None;
                } else {
                    needs_frame = true;
                }
            }
        }

        if self.popup_hwnd != 0 && self.entered {
            let slide_px = if self.animations_enabled {
                -((1.0 - self.phase) * PAGE_ZOOM_SLIDE_OFFSET_PX * self.scale_factor).round() as i32
            } else {
                0
            };
            let rect = (
                self.target_x_px,
                self.target_y_px + slide_px,
                (self.width_logical * self.scale_factor).round().max(1.0) as i32,
                (self.height_logical * self.scale_factor).round().max(1.0) as i32,
            );
            if self.last_synced_rect_px != Some(rect) {
                self.last_synced_rect_px = Some(rect);
                let hwnd = self.popup_hwnd;
                cx.foreground_executor()
                    .spawn(async move {
                        sync_popup_hwnd_rect(hwnd, rect.0, rect.1, rect.2, rect.3, true, true);
                    })
                    .detach();
            }
        }

        if needs_frame {
            window.request_animation_frame();
        }
    }
}

impl Render for PageZoomPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sync_window_hover_state(window, cx);
        self.step_motion(window, cx);

        let palette = self.palette;
        let strings = self.language.strings();
        let opacity = if self.entered {
            self.phase.clamp(0.0, 1.0)
        } else {
            0.0
        };

        let can_out = can_step_page_zoom_out(self.zoom_percent);
        let can_in = can_step_page_zoom_in(self.zoom_percent);
        let can_reset = self.can_reset;
        let zoom_label = SharedString::from(format_zoom_percent(self.zoom_percent));

        let on_zoom_out = self.on_zoom_out.clone();
        let on_zoom_in = self.on_zoom_in.clone();
        let on_reset = self.on_reset.clone();
        let on_dismiss_key = self.on_dismiss.clone();
        let on_shortcut_key = self.on_shortcut.clone();

        let probe_out = self.test_bounds.clone();
        let probe_in = self.test_bounds.clone();
        let probe_reset = self.test_bounds.clone();

        let mut root = div()
            .id("page-zoom-popup")
            .size_full()
            .rounded(px(8.0))
            .bg(palette.popup_bg)
            .border_1()
            .border_color(palette.popup_border)
            .text_color(palette.text_primary)
            .opacity(opacity)
            .flex()
            .flex_col()
            .px(px(12.0))
            .py(px(10.0))
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _win, cx| {
                let ks = &ev.keystroke;
                let ctrl = ks.modifiers.control || ks.modifiers.platform;
                let shift = ks.modifiers.shift;
                let alt = ks.modifiers.alt;
                let canonical =
                    map_key_to_us_qwerty(&ks.key).unwrap_or_else(|| ks.key.to_ascii_lowercase());
                if !ctrl && !alt && !shift && canonical == "escape" {
                    this.dispatch_terminal(&on_dismiss_key, cx);
                    return;
                }
                if !ev.is_held
                    && !this.closing
                    && let Some(shortcut) = format_shortcut(ctrl, shift, alt, &ks.key)
                {
                    let cb = on_shortcut_key.clone();
                    cx.defer(move |cx| cb(shortcut, cx));
                }
            }))
            .child(
                div()
                    .w_full()
                    .h(px(PAGE_ZOOM_CONTROLS_HEIGHT_PX))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .h(px(PAGE_ZOOM_CONTROLS_HEIGHT_PX))
                            .p(px(2.0))
                            .rounded(px(6.0))
                            .bg(palette.control_bg)
                            .border_1()
                            .border_color(palette.control_border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(BoundsProbe::new(
                                IconButton::new("page-zoom-out", IconGlyph::Minus)
                                    .palette(palette)
                                    .box_size(26.0)
                                    .icon_size(13.5)
                                    .ghost()
                                    .disabled(!can_out)
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.dispatch_live(&on_zoom_out, cx);
                                    })),
                                move |b| probe_out.borrow_mut().zoom_out = Some(b),
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(48.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.5))
                                    .line_height(px(18.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(palette.text_strong)
                                    .whitespace_nowrap()
                                    .child(zoom_label),
                            )
                            .child(BoundsProbe::new(
                                IconButton::new("page-zoom-in", IconGlyph::Plus)
                                    .palette(palette)
                                    .box_size(26.0)
                                    .icon_size(13.5)
                                    .ghost()
                                    .disabled(!can_in)
                                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                                        this.dispatch_live(&on_zoom_in, cx);
                                    })),
                                move |b| probe_in.borrow_mut().zoom_in = Some(b),
                            )),
                    )
                    .child(BoundsProbe::new(
                        IconButton::new("page-zoom-reset", IconGlyph::RotateCw)
                            .palette(palette)
                            .box_size(PAGE_ZOOM_CONTROLS_HEIGHT_PX)
                            .icon_size(14.5)
                            .disabled(!can_reset)
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.dispatch_live(&on_reset, cx);
                            })),
                        move |b| probe_reset.borrow_mut().reset = Some(b),
                    )),
            )
            .when(self.is_anonymous, |col| {
                col.child(
                    div()
                        .mt(px(PAGE_ZOOM_ANON_GAP_PX))
                        .w_full()
                        .h(px(PAGE_ZOOM_ANON_HEIGHT_PX))
                        .flex()
                        .items_center()
                        .text_size(px(11.0))
                        .line_height(px(PAGE_ZOOM_ANON_HEIGHT_PX))
                        .text_color(palette.text_subtle)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(strings.permission_prompt_anonymous_hint),
                )
            });

        if let Some(dir) = test_popup_dir() {
            let after_bounds = self.test_bounds.clone();
            root = root.relative().child(
                canvas(
                    move |_bounds, window, _cx| {
                        let hwnd = raw_window_hwnd_usize(window);
                        if hwnd == 0 {
                            return;
                        }
                        let scale = window.scale_factor();
                        let vp = window.viewport_size();
                        let cw = (f32::from(vp.width) * scale).round() as i32;
                        let ch = (f32::from(vp.height) * scale).round() as i32;
                        let mut st = after_bounds.borrow_mut();
                        let mut out = format!("size\t{cw}\t{ch}\t{scale:.4}\t3\t0\t0\n");
                        let items = [
                            ("page-zoom-out", "-", !can_out, st.zoom_out),
                            ("page-zoom-in", "+", !can_in, st.zoom_in),
                            ("page-zoom-reset", "reset", !can_reset, st.reset),
                        ];
                        for (id, label, dis, b_opt) in items {
                            if let Some(b) = b_opt {
                                let cx_px = (f32::from(b.center().x) * scale).round() as i32;
                                let cy_px = (f32::from(b.center().y) * scale).round() as i32;
                                let w_px =
                                    (f32::from(b.size.width) * scale).round().max(1.0) as i32;
                                let h_px =
                                    (f32::from(b.size.height) * scale).round().max(1.0) as i32;
                                out.push_str(&format!(
                                    "item\t{id}\t{label}\t\t{}\t{cx_px}\t{cy_px}\t{w_px}\t{h_px}\n",
                                    u8::from(dis)
                                ));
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
            );
        }

        root
    }
}
