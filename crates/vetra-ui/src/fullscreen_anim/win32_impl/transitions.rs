use super::super::{
    DWM_ENTER_SETTLE_HOLD, DWM_EXIT_SETTLE_HOLD, DWM_MORPH_DURATION, DWM_SETTLE_FADE_OUT_DURATION,
    DwmTransitionRequest, DwmTransitionStyle, PhysicalRect, SCRIM_ENTER_SETTLE_HOLD,
    SCRIM_EXIT_SETTLE_HOLD, SCRIM_FADE_OUT_DURATION, SCRIM_MORPH_DURATION, rgb_to_colorref,
    sample_dwm_morph_rect, sample_scrim_alpha, sample_scrim_morph_rect,
};
use super::blur::CachedScrimBlur;
use super::dxgi_capture::DxgiMonitorDuplicator;
use super::query_window_visual_geometry;
use super::windows::{
    CachedFreezeBuffer, SCRIM_BG_COLORREF, SCRIM_BLUR_HEIGHT, SCRIM_BLUR_WIDTH,
    drain_overlay_messages, hide_freeze_overlay, is_hwnd_above, place_scrim_rect, update_thumbnail,
    wait_vsync_hold,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{DwmFlush, DwmRegisterThumbnail, DwmUnregisterThumbnail};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, IsWindow, LWA_ALPHA, SW_HIDE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
};

fn animate_scrim_alpha(
    overlay_hwnd: HWND,
    scrim_hwnd: HWND,
    duration: Duration,
    fade_in: bool,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let start = Instant::now();
    let mut frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = start.elapsed();
        let alpha = sample_scrim_alpha(elapsed, duration, fade_in);
        unsafe {
            let _ = SetLayeredWindowAttributes(scrim_hwnd, 0, alpha, LWA_ALPHA);
        }
        frames += 1;
        if elapsed >= duration {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    if is_current() {
        let final_alpha = if fade_in { 255 } else { 0 };
        unsafe {
            let _ = SetLayeredWindowAttributes(scrim_hwnd, 0, final_alpha, LWA_ALPHA);
            let _ = DwmFlush();
        }
    }
    frames
}

fn animate_scrim_morph(
    overlay_hwnd: HWND,
    scrim_hwnd: HWND,
    monitor_rect: PhysicalRect,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let start = Instant::now();
    let mut frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = start.elapsed();
        let cur = sample_scrim_morph_rect(from_rect, to_rect, elapsed);
        place_scrim_rect(scrim_hwnd, monitor_rect, cur, false);
        frames += 1;
        if elapsed >= SCRIM_MORPH_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    if is_current() {
        place_scrim_rect(scrim_hwnd, monitor_rect, to_rect, false);
        unsafe {
            let _ = DwmFlush();
        }
    }
    frames
}

fn animate_blur_thumb_morph(
    overlay_hwnd: HWND,
    thumb: isize,
    src_rect: Option<PhysicalRect>,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let start = Instant::now();
    let mut frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = start.elapsed();
        let cur = sample_scrim_morph_rect(from_rect, to_rect, elapsed);
        update_thumbnail(thumb, cur, src_rect, 255);
        frames += 1;
        if elapsed >= SCRIM_MORPH_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    if is_current() {
        update_thumbnail(thumb, to_rect, src_rect, 255);
        unsafe {
            let _ = DwmFlush();
        }
    }
    frames
}

fn animate_blur_thumb_fade_out(
    overlay_hwnd: HWND,
    thumb: isize,
    src_rect: Option<PhysicalRect>,
    target_rect: PhysicalRect,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let start = Instant::now();
    let mut frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = start.elapsed();
        let alpha = sample_scrim_alpha(elapsed, SCRIM_FADE_OUT_DURATION, false);
        update_thumbnail(thumb, target_rect, src_rect, alpha);
        frames += 1;
        if elapsed >= SCRIM_FADE_OUT_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    if is_current() {
        update_thumbnail(thumb, target_rect, src_rect, 0);
        unsafe {
            let _ = DwmFlush();
        }
    }
    frames
}

struct ScrimZoomContext<'a, F: Fn() -> bool> {
    overlay_hwnd: HWND,
    scrim_hwnd: HWND,
    blur_src_hwnd: HWND,
    main_hwnd: HWND,
    monitor_rect: PhysicalRect,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    entering: bool,
    on_scrim_opaque: &'a mut Option<Box<dyn FnOnce() + Send + 'static>>,
    on_apply: &'a mut Option<Box<dyn FnOnce() + Send + 'static>>,
    t0: Instant,
    is_current: &'a F,
}

impl<F: Fn() -> bool> ScrimZoomContext<'_, F> {
    fn notify_scrim_opaque(&mut self, mode: &'static str) {
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            entering = self.entering,
            mode,
            "fs_anim scrim opaque"
        );
        if (self.is_current)()
            && let Some(f) = self.on_scrim_opaque.take()
        {
            f();
        }
    }

    fn apply_and_hold(&mut self, hold_hwnd: HWND, duration: Duration) {
        if !(self.is_current)() {
            return;
        }
        if let Some(f) = self.on_apply.take() {
            f();
        }
        wait_vsync_hold(
            self.overlay_hwnd,
            duration,
            Some(hold_hwnd),
            self.is_current,
        );
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            entering = self.entering,
            main_above_scrim = is_hwnd_above(self.main_hwnd, hold_hwnd),
            "fs_anim scrim hold_done"
        );
    }

    fn resolve_exit_target_rect(&self) -> PhysicalRect {
        match query_window_visual_geometry(self.main_hwnd as usize) {
            Some(geom) if geom.monitor == self.monitor_rect => {
                geom.visible.relative_to(self.monitor_rect)
            }
            _ => self.to_rect,
        }
    }

    fn run_dwm_blur(&mut self, blur_thumb: isize) {
        let blur_src_rect = Some(PhysicalRect {
            left: 0,
            top: 0,
            width: SCRIM_BLUR_WIDTH,
            height: SCRIM_BLUR_HEIGHT,
        });
        // 1. Show the blurred thumbnail over `from_rect` immediately opaque so Chromium's
        //    async HTML5 fullscreen layout change cannot flash through.
        update_thumbnail(blur_thumb, self.from_rect, blur_src_rect, 255);
        unsafe {
            let _ = SetWindowPos(
                self.overlay_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top,
                self.monitor_rect.width,
                self.monitor_rect.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            let _ = DwmFlush();
        }
        self.notify_scrim_opaque("dwm_blur");

        let final_rect = if self.entering {
            // 2a. ENTER: smoothly expand the blurred glass from windowed bounds to full
            //     monitor on the GPU at native refresh rate.
            let morph_frames = animate_blur_thumb_morph(
                self.overlay_hwnd,
                blur_thumb,
                blur_src_rect,
                self.from_rect,
                self.to_rect,
                self.is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
                entering = true,
                morph_frames,
                "fs_anim scrim morph_done"
            );
            // 3a. Resize the real browser + CEF behind the full-monitor blurred glass.
            self.apply_and_hold(self.overlay_hwnd, SCRIM_ENTER_SETTLE_HOLD);
            self.to_rect
        } else {
            // 2b. EXIT: restore the real browser + CEF behind the full-monitor blurred glass.
            self.apply_and_hold(self.overlay_hwnd, SCRIM_EXIT_SETTLE_HOLD);
            // 3b. Query actual restored window bounds and smoothly shrink the blurred glass
            //     to land 1:1 on the restored frame.
            let target_rect = self.resolve_exit_target_rect();
            let morph_frames = animate_blur_thumb_morph(
                self.overlay_hwnd,
                blur_thumb,
                blur_src_rect,
                self.from_rect,
                target_rect,
                self.is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
                entering = false,
                morph_frames,
                ?target_rect,
                "fs_anim scrim morph_done"
            );
            target_rect
        };

        // 4. Symmetrically fade out the blurred glass on the GPU over the settled target.
        let fade_out_frames = animate_blur_thumb_fade_out(
            self.overlay_hwnd,
            blur_thumb,
            blur_src_rect,
            final_rect,
            self.is_current,
        );
        unsafe {
            let _ = DwmUnregisterThumbnail(blur_thumb);
            let _ = ShowWindow(self.overlay_hwnd, SW_HIDE);
            let _ = ShowWindow(self.blur_src_hwnd, SW_HIDE);
        }
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            entering = self.entering,
            fade_out_frames,
            "fs_anim scrim reveal_done"
        );
    }

    fn run_solid_fallback(&mut self) {
        if !self.blur_src_hwnd.is_null() {
            unsafe {
                let _ = ShowWindow(self.blur_src_hwnd, SW_HIDE);
            }
        }
        if self.scrim_hwnd.is_null() {
            if let Some(f) = self.on_apply.take() {
                f();
            }
            return;
        }

        unsafe {
            let _ = SetLayeredWindowAttributes(self.scrim_hwnd, 0, 255, LWA_ALPHA);
            let _ = InvalidateRect(self.scrim_hwnd, std::ptr::null(), 0);
        }
        place_scrim_rect(self.scrim_hwnd, self.monitor_rect, self.from_rect, true);
        self.notify_scrim_opaque("solid_fallback");

        if self.entering {
            let morph_frames = animate_scrim_morph(
                self.overlay_hwnd,
                self.scrim_hwnd,
                self.monitor_rect,
                self.from_rect,
                self.to_rect,
                self.is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
                entering = true,
                morph_frames,
                "fs_anim scrim morph_done"
            );
            self.apply_and_hold(self.scrim_hwnd, SCRIM_ENTER_SETTLE_HOLD);
        } else {
            self.apply_and_hold(self.scrim_hwnd, SCRIM_EXIT_SETTLE_HOLD);
            let target_rect = self.resolve_exit_target_rect();
            let morph_frames = animate_scrim_morph(
                self.overlay_hwnd,
                self.scrim_hwnd,
                self.monitor_rect,
                self.from_rect,
                target_rect,
                self.is_current,
            );
            tracing::debug!(
                t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
                entering = false,
                morph_frames,
                ?target_rect,
                "fs_anim scrim morph_done"
            );
        }

        let fade_out_frames = animate_scrim_alpha(
            self.overlay_hwnd,
            self.scrim_hwnd,
            SCRIM_FADE_OUT_DURATION,
            false,
            self.is_current,
        );
        unsafe {
            let _ = ShowWindow(self.scrim_hwnd, SW_HIDE);
        }
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            entering = self.entering,
            fade_out_frames,
            "fs_anim scrim reveal_done"
        );
    }
}

fn execute_scrim_zoom_transition<F: Fn() -> bool>(
    ctx: &mut ScrimZoomContext<'_, F>,
    scrim_blur: &mut CachedScrimBlur,
    dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
    scrim_color_rgb: (u8, u8, u8),
) {
    // Capture and intentionally blur the current source frame into a compact 128×72 layered
    // off-screen window, then scale and fade it on the GPU via `DwmRegisterThumbnail` on
    // `overlay_hwnd` (0.05 ms/frame, native refresh rate, smooth hardware filtering).
    SCRIM_BG_COLORREF.store(rgb_to_colorref(scrim_color_rgb), Ordering::Relaxed);
    let blur_ready = scrim_blur.capture_blur_and_upload(
        ctx.blur_src_hwnd,
        ctx.monitor_rect,
        ctx.from_rect,
        dxgi_dupl,
    );
    let mut blur_thumb: isize = 0;
    if blur_ready && (ctx.is_current)() {
        let hr = unsafe {
            DwmRegisterThumbnail(ctx.overlay_hwnd, ctx.blur_src_hwnd, &raw mut blur_thumb)
        };
        if hr < 0 {
            blur_thumb = 0;
        }
    }

    if blur_thumb != 0 {
        ctx.run_dwm_blur(blur_thumb);
    } else {
        ctx.run_solid_fallback();
    }
}

fn run_dwm_thumb_morph(
    overlay_hwnd: HWND,
    thumb: isize,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    source_rect: Option<PhysicalRect>,
    is_current: &impl Fn() -> bool,
) -> u32 {
    let morph_start = Instant::now();
    let mut morph_frames = 0u32;
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = morph_start.elapsed();
        let cur = sample_dwm_morph_rect(from_rect, to_rect, elapsed);
        update_thumbnail(thumb, cur, source_rect, 255);
        morph_frames += 1;
        if elapsed >= DWM_MORPH_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
    morph_frames
}

fn run_dwm_thumb_fade_out(
    overlay_hwnd: HWND,
    thumb: isize,
    target_rect: PhysicalRect,
    source_rect: Option<PhysicalRect>,
    is_current: &impl Fn() -> bool,
) {
    let fade_start = Instant::now();
    while is_current() && drain_overlay_messages(overlay_hwnd) {
        let elapsed = fade_start.elapsed();
        let t =
            (elapsed.as_secs_f32() / DWM_SETTLE_FADE_OUT_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        let opacity = vetra_core::num::f32_to_u8(((1.0 - t) * 255.0).round().clamp(0.0, 255.0));
        update_thumbnail(thumb, target_rect, source_rect, opacity);
        if elapsed >= DWM_SETTLE_FADE_OUT_DURATION {
            break;
        }
        unsafe {
            let _ = DwmFlush();
        }
    }
}

struct DwmTransitionRunner<'a, F: Fn() -> bool> {
    overlay_hwnd: HWND,
    freeze_hwnd: HWND,
    main_hwnd: HWND,
    monitor_rect: PhysicalRect,
    from_rect: PhysicalRect,
    to_rect: PhysicalRect,
    source_rect: Option<PhysicalRect>,
    on_apply: &'a mut Option<Box<dyn FnOnce() + Send + 'static>>,
    t0: Instant,
    is_current: &'a F,
}

impl<F: Fn() -> bool> DwmTransitionRunner<'_, F> {
    fn apply_behind_freeze(
        &mut self,
        freeze_active: bool,
        hold_duration: Duration,
        phase_label: &'static str,
    ) {
        if !(self.is_current)() {
            return;
        }
        if let Some(f) = self.on_apply.take() {
            f();
        }
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            freeze_active,
            phase = phase_label,
            "fs_anim apply_sent"
        );
        wait_vsync_hold(
            self.overlay_hwnd,
            hold_duration,
            freeze_active.then_some(self.freeze_hwnd),
            self.is_current,
        );
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            main_above_freeze = freeze_active && is_hwnd_above(self.main_hwnd, self.freeze_hwnd),
            phase = phase_label,
            "fs_anim hold_done"
        );
    }

    fn execute_enter(&mut self, freeze_buf: &mut CachedFreezeBuffer) {
        // 1. Freeze the current full-monitor frame (desktop + taskbar + windowed Vetra) onto
        //    `freeze_hwnd` atomically via `UpdateLayeredWindow` BEFORE resizing `main_hwnd`.
        let freeze_active = freeze_buf.capture_and_show(self.freeze_hwnd, self.monitor_rect);

        // 2. Apply the real Win32 fullscreen toggle + CEF viewport resize behind `freeze_hwnd`
        //    and wait briefly so Blink renders at full monitor resolution before the morph starts.
        self.apply_behind_freeze(freeze_active, DWM_ENTER_SETTLE_HOLD, "enter");

        // 3. Place `overlay_hwnd` ABOVE `freeze_hwnd` and morph the live fullscreen DWM thumbnail.
        let mut thumb: isize = 0;
        let hr = if (self.is_current)() {
            unsafe { DwmRegisterThumbnail(self.overlay_hwnd, self.main_hwnd, &raw mut thumb) }
        } else {
            -1
        };
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            hr,
            thumb,
            "fs_anim enter thumb_register"
        );

        if hr < 0 || thumb == 0 {
            if freeze_active {
                hide_freeze_overlay(self.freeze_hwnd);
            }
            return;
        }

        // Start fully opaque right over `from_rect` so the expanding surface never
        // double-exposes over the frozen windowed frame underneath.
        update_thumbnail(thumb, self.from_rect, None, 255);
        unsafe {
            let _ = SetWindowPos(
                self.overlay_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top,
                self.monitor_rect.width,
                self.monitor_rect.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            if freeze_active {
                // Anchor `freeze_hwnd` immediately underneath `overlay_hwnd` so both sit
                // strictly above `main_hwnd` for the entire morph.
                let _ = SetWindowPos(
                    self.freeze_hwnd,
                    self.overlay_hwnd,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            let _ = DwmFlush();
        }

        let morph_frames = run_dwm_thumb_morph(
            self.overlay_hwnd,
            thumb,
            self.from_rect,
            self.to_rect,
            None,
            self.is_current,
        );
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            morph_frames,
            main_above_freeze = freeze_active && is_hwnd_above(self.main_hwnd, self.freeze_hwnd),
            "fs_anim enter morph_done"
        );

        // 4. Ensure DWM composites the final full-monitor opaque frame before hiding
        //    `freeze_hwnd` underneath, then briefly blend `overlay_hwnd` onto `main_hwnd`.
        if (self.is_current)() {
            update_thumbnail(thumb, self.to_rect, None, 255);
            unsafe {
                let _ = DwmFlush();
            }
        }
        if freeze_active {
            hide_freeze_overlay(self.freeze_hwnd);
        }

        run_dwm_thumb_fade_out(
            self.overlay_hwnd,
            thumb,
            self.to_rect,
            None,
            self.is_current,
        );
        unsafe {
            let _ = DwmUnregisterThumbnail(thumb);
            let _ = ShowWindow(self.overlay_hwnd, SW_HIDE);
        }
    }

    fn execute_exit(&mut self, freeze_buf: &mut CachedFreezeBuffer, main_hwnd_raw: usize) {
        // 1. Freeze the current full-monitor frame atomically via `UpdateLayeredWindow`.
        let freeze_active = freeze_buf.capture_and_show(self.freeze_hwnd, self.monitor_rect);

        // 2. Restore `main_hwnd` (with full chrome already rendered) + CEF behind `freeze_hwnd`.
        self.apply_behind_freeze(freeze_active, DWM_EXIT_SETTLE_HOLD, "exit");

        // 3. Query the actual restored window geometry (including title bar, excluding invisible
        //    7px DWM borders) so the shrink morph lands 1:1 on the real restored frame.
        let (target_rect, exit_source_rect) = match query_window_visual_geometry(main_hwnd_raw) {
            Some(geom) if geom.monitor == self.monitor_rect => {
                (geom.visible.relative_to(self.monitor_rect), geom.source)
            }
            _ => (self.to_rect, self.source_rect),
        };

        // 4. Show `overlay_hwnd`'s live DWM thumbnail of the already-restored `main_hwnd`,
        //    drop `freeze_hwnd`, and smoothly shrink `full -> target_rect`.
        let mut thumb: isize = 0;
        let hr = if (self.is_current)() {
            unsafe { DwmRegisterThumbnail(self.overlay_hwnd, self.main_hwnd, &raw mut thumb) }
        } else {
            -1
        };
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            hr,
            thumb,
            ?target_rect,
            "fs_anim exit thumb_register"
        );

        if hr < 0 || thumb == 0 {
            if freeze_active {
                hide_freeze_overlay(self.freeze_hwnd);
            }
            return;
        }

        update_thumbnail(thumb, self.from_rect, exit_source_rect, 255);
        unsafe {
            let _ = SetWindowPos(
                self.overlay_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top,
                self.monitor_rect.width,
                self.monitor_rect.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
            );
            let _ = DwmFlush();
        }
        // Drop `freeze_hwnd` cleanly once the opaque `overlay_hwnd` frame is composited so
        // the shrink morph never double-exposes over the frozen fullscreen frame.
        if freeze_active {
            hide_freeze_overlay(self.freeze_hwnd);
        }

        let morph_frames = run_dwm_thumb_morph(
            self.overlay_hwnd,
            thumb,
            self.from_rect,
            target_rect,
            exit_source_rect,
            self.is_current,
        );
        tracing::debug!(
            t_ms = format_args!("{:.1}", self.t0.elapsed().as_secs_f32() * 1000.0),
            morph_frames,
            "fs_anim exit morph_done"
        );

        run_dwm_thumb_fade_out(
            self.overlay_hwnd,
            thumb,
            target_rect,
            exit_source_rect,
            self.is_current,
        );
        unsafe {
            let _ = DwmUnregisterThumbnail(thumb);
            let _ = ShowWindow(self.overlay_hwnd, SW_HIDE);
        }
    }
}

fn update_dxgi_duplicator_after_scrim_zoom(
    dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
    monitor_rect: PhysicalRect,
    entering: bool,
    is_current: &impl Fn() -> bool,
) {
    if entering {
        // Prepare DXGI desktop duplication only while in HTML5 fullscreen so exiting
        // fullscreen captures the live frame in ~1–3 ms instead of 30–43 ms GDI readback.
        unsafe {
            let _ = DwmFlush();
        }
        if is_current() {
            let needs_open = dxgi_dupl
                .as_ref()
                .is_none_or(|d| d.monitor_rect != monitor_rect);
            if needs_open {
                *dxgi_dupl = DxgiMonitorDuplicator::open(monitor_rect);
            }
            if let Some(dupl) = dxgi_dupl.as_mut() {
                let primed = dupl.prime(SCRIM_BLUR_WIDTH as usize, SCRIM_BLUR_HEIGHT as usize);
                tracing::debug!(primed, "fs_anim dxgi duplicator ready for exit");
            }
        }
    } else {
        // Release DXGI duplication once back in windowed mode so normal browsing
        // holds zero background capture sessions.
        *dxgi_dupl = None;
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Win32 D3D11/DWM transition pipeline passes explicit surface geometry and handles"
)]
pub(super) fn execute_transition(
    overlay_hwnd: HWND,
    freeze_hwnd: HWND,
    scrim_hwnd: HWND,
    blur_src_hwnd: HWND,
    freeze_buf: &mut CachedFreezeBuffer,
    scrim_blur: &mut CachedScrimBlur,
    dxgi_dupl: &mut Option<DxgiMonitorDuplicator>,
    req: DwmTransitionRequest,
    generation: &AtomicU64,
) {
    let mut on_scrim_opaque = req.on_scrim_opaque;
    let mut on_apply = Some(req.on_apply_fullscreen);
    let mut on_complete = Some(req.on_complete);

    let main_hwnd = req.main_hwnd_raw as HWND;
    if main_hwnd.is_null() || unsafe { IsWindow(main_hwnd) } == 0 {
        if let Some(f) = on_apply.take() {
            f();
        }
        if let Some(f) = on_complete.take() {
            f();
        }
        return;
    }

    let is_current = || generation.load(Ordering::SeqCst) == req.generation;
    if !is_current() {
        return;
    }

    let t0 = Instant::now();
    tracing::debug!(
        gen = req.generation,
        entering = req.entering,
        style = ?req.style,
        from = ?req.from_rect,
        to = ?req.to_rect,
        mon = ?req.monitor_rect,
        "fs_anim start"
    );

    if req.style == DwmTransitionStyle::ScrimZoom {
        let mut scrim_ctx = ScrimZoomContext {
            overlay_hwnd,
            scrim_hwnd,
            blur_src_hwnd,
            main_hwnd,
            monitor_rect: req.monitor_rect,
            from_rect: req.from_rect,
            to_rect: req.to_rect,
            entering: req.entering,
            on_scrim_opaque: &mut on_scrim_opaque,
            on_apply: &mut on_apply,
            t0,
            is_current: &is_current,
        };
        execute_scrim_zoom_transition(&mut scrim_ctx, scrim_blur, dxgi_dupl, req.scrim_color_rgb);
        tracing::debug!(
            t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
            gen = req.generation,
            entering = req.entering,
            style = ?req.style,
            still_current = is_current(),
            "fs_anim complete"
        );
        if is_current() {
            if let Some(f) = on_apply.take() {
                f();
            }
            if let Some(f) = on_complete.take() {
                f();
            }
            update_dxgi_duplicator_after_scrim_zoom(
                dxgi_dupl,
                req.monitor_rect,
                req.entering,
                &is_current,
            );
        }
        return;
    }

    let mut runner = DwmTransitionRunner {
        overlay_hwnd,
        freeze_hwnd,
        main_hwnd,
        monitor_rect: req.monitor_rect,
        from_rect: req.from_rect,
        to_rect: req.to_rect,
        source_rect: req.source_rect,
        on_apply: &mut on_apply,
        t0,
        is_current: &is_current,
    };
    if req.entering {
        runner.execute_enter(freeze_buf);
    } else {
        runner.execute_exit(freeze_buf, req.main_hwnd_raw);
    }

    tracing::debug!(
        t_ms = format_args!("{:.1}", t0.elapsed().as_secs_f32() * 1000.0),
        gen = req.generation,
        entering = req.entering,
        still_current = is_current(),
        "fs_anim complete"
    );

    if is_current() {
        if let Some(f) = on_apply.take() {
            f();
        }
        if let Some(f) = on_complete.take() {
            f();
        }
    }
}
