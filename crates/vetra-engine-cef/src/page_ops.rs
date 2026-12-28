use crate::app::{PumpWakeSlot, notify_pump_wake_ui};
use crate::handlers::context_menu::command_ids;
use crate::handlers::media::{
    send_context_copy_image_to_frame, send_context_media_action_to_frame,
};
use crate::state::{ActiveCefContextMenu, SharedState};
use cef::rc::Rc;
use cef::{
    AlphaType, Browser, BrowserSettings, CefString, CefStringVisitor, ColorType,
    DevToolsMessageObserver, DownloadImageCallback, EventFlags, Frame, Image, ImplBinaryValue,
    ImplBrowser, ImplBrowserHost, ImplCefStringVisitor, ImplDevToolsMessageObserver,
    ImplDictionaryValue, ImplDownloadImageCallback, ImplFrame, ImplImage, ImplPdfPrintCallback,
    ImplRunContextMenuCallback, PdfPrintCallback, PdfPrintSettings, Point, WindowInfo,
    WrapCefStringVisitor, WrapDevToolsMessageObserver, WrapDownloadImageCallback,
    WrapPdfPrintCallback, dictionary_value_create, wrap_dev_tools_message_observer,
    wrap_download_image_callback, wrap_pdf_print_callback, wrap_string_visitor,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use tracing::{debug, warn};
use vetra_core::{PageSaveFormat, TabId, extract_cdp_snapshot_data};
use vetra_engine::{EngineContextCommand, EngineEvent};

fn resolve_target_frame(browser: &Browser, frame_id: &str) -> Option<Frame> {
    if !frame_id.is_empty() {
        let key = CefString::from(frame_id);
        if let Some(frame) = browser.frame_by_identifier(Some(&key))
            && frame.is_valid() != 0
        {
            return Some(frame);
        }
    }
    browser
        .focused_frame()
        .filter(|f| f.is_valid() != 0)
        .or_else(|| browser.main_frame().filter(|f| f.is_valid() != 0))
}

fn try_run_via_menu_callback(
    active: &ActiveCefContextMenu,
    command: &EngineContextCommand,
) -> Option<i32> {
    let ids = command_ids();
    let candidate = match command {
        EngineContextCommand::CopyImage { .. } => ids.copy_image,
        EngineContextCommand::SaveImageAs { .. } => ids.save_image_as,
        EngineContextCommand::SaveLinkAs { .. } => ids.save_link_as,
        EngineContextCommand::SaveMediaAs { .. } => ids.save_av_as,
        EngineContextCommand::CopyVideoFrame => ids.copy_video_frame,
        EngineContextCommand::SaveVideoFrameAs => ids.save_video_frame_as,
        EngineContextCommand::CopyLinkToText => ids.copy_link_to_text,
        EngineContextCommand::ReloadFrame => ids.reload_frame,
        EngineContextCommand::MediaTogglePictureInPicture => ids.picture_in_picture,
        EngineContextCommand::MediaToggleLoop => ids.media_loop,
        EngineContextCommand::MediaToggleControls => ids.media_controls,
        _ => 0,
    };
    (candidate > 0 && active.enabled_commands.contains(&candidate)).then_some(candidate)
}

pub(crate) fn dismiss_context_menu_now(shared: &Mutex<SharedState>, tab_id: TabId, menu_id: u64) {
    let popped = {
        let mut state = shared.lock().expect("cef state lock");
        if state
            .active_context_menus
            .get(&tab_id)
            .is_some_and(|m| m.menu_id == menu_id)
        {
            state.active_context_menus.remove(&tab_id)
        } else {
            None
        }
    };
    if let Some(menu) = popped {
        menu.callback.cancel();
    }
}

fn extract_clipboard_image_from_cef_image(
    image: &mut Image,
) -> Option<(Vec<u8>, u32, u32, Vec<u8>)> {
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let mut png_w = 0;
    let mut png_h = 0;
    let png_bin = image.as_png(1.0, 1, Some(&mut png_w), Some(&mut png_h))?;
    let png_len = png_bin.size();
    if png_len == 0 {
        return None;
    }
    let mut png_bytes = vec![0u8; png_len];
    let png_copied = png_bin.data(Some(&mut png_bytes), 0);
    if png_copied == 0 {
        return None;
    }
    png_bytes.truncate(png_copied);

    let mut bmp_w = 0;
    let mut bmp_h = 0;
    let bmp_bin = image.as_bitmap(
        1.0,
        ColorType::BGRA_8888,
        AlphaType::POSTMULTIPLIED,
        Some(&mut bmp_w),
        Some(&mut bmp_h),
    )?;
    if bmp_w <= 0 || bmp_h <= 0 {
        return None;
    }
    let expected_bmp_len = (bmp_w as usize)
        .checked_mul(bmp_h as usize)?
        .checked_mul(4)?;
    if bmp_bin.size() < expected_bmp_len {
        return None;
    }
    let mut bgra_bytes = vec![0u8; expected_bmp_len];
    let bmp_copied = bmp_bin.data(Some(&mut bgra_bytes), 0);
    if bmp_copied != expected_bmp_len {
        return None;
    }
    Some((png_bytes, bmp_w as u32, bmp_h as u32, bgra_bytes))
}

wrap_download_image_callback! {
    struct VetraCopyImageDownloadCallback {
        tab_id: TabId,
        frame_id: String,
        allow_canvas_fallback: bool,
        shared: Weak<Mutex<SharedState>>,
        pump_wake: PumpWakeSlot,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            http_status_code: ::std::os::raw::c_int,
            image: Option<&mut Image>,
        ) {
            let Some(shared) = self.shared.upgrade() else {
                return;
            };
            if let Some((png_bytes, width, height, bgra_bytes)) =
                image.and_then(extract_clipboard_image_from_cef_image)
            {
                let pushed = {
                    let mut state = shared.lock().expect("cef state lock");
                    if state.shutting_down || !state.browsers.contains_key(&self.tab_id) {
                        false
                    } else {
                        state.push_event_for_tab(
                            self.tab_id,
                            EngineEvent::ClipboardImageReady {
                                tab_id: self.tab_id,
                                png_bytes,
                                width,
                                height,
                                bgra_bytes,
                            },
                        );
                        true
                    }
                };
                if pushed {
                    debug!(
                        tab_id = ?self.tab_id,
                        width,
                        height,
                        "Decoded image for Copy Image clipboard action"
                    );
                    notify_pump_wake_ui(&self.pump_wake);
                }
                return;
            }

            if self.allow_canvas_fallback {
                let browser = {
                    let state = shared.lock().expect("cef state lock");
                    if state.shutting_down {
                        None
                    } else {
                        state.browsers.get(&self.tab_id).cloned()
                    }
                };
                if let Some(browser) = browser {
                    debug!(
                        tab_id = ?self.tab_id,
                        http_status_code,
                        "BrowserHost::download_image returned empty image; falling back to renderer canvas capture"
                    );
                    let target = resolve_target_frame(&browser, &self.frame_id);
                    send_context_copy_image_to_frame(target.as_ref());
                    return;
                }
            }

            warn!(
                tab_id = ?self.tab_id,
                http_status_code,
                "Failed to decode image for Copy Image clipboard action"
            );
        }
    }
}

pub(crate) fn start_copy_image_download(
    browser: Option<&Browser>,
    tab_id: TabId,
    image_url: &str,
    frame_id: &str,
    allow_canvas_fallback: bool,
    shared: Weak<Mutex<SharedState>>,
    pump_wake: PumpWakeSlot,
) {
    let Some(host) = browser.and_then(cef::ImplBrowser::host) else {
        return;
    };
    let cef_url = CefString::from(image_url);
    let mut callback = VetraCopyImageDownloadCallback::new(
        tab_id,
        frame_id.to_string(),
        allow_canvas_fallback,
        shared,
        pump_wake,
    );
    host.download_image(Some(&cef_url), 0, 0, 0, Some(&mut callback));
}

pub(crate) fn execute_context_menu_command_now(
    shared: &Arc<Mutex<SharedState>>,
    pump_wake: &PumpWakeSlot,
    tab_id: TabId,
    menu_id: u64,
    command: EngineContextCommand,
) {
    let (browser, active_menu) = {
        let mut state = shared.lock().expect("cef state lock");
        if state.shutting_down {
            return;
        }
        let browser = state.browsers.get(&tab_id).cloned();
        let menu = if state
            .active_context_menus
            .get(&tab_id)
            .is_some_and(|m| m.menu_id == menu_id)
        {
            state.active_context_menus.remove(&tab_id)
        } else {
            None
        };
        (browser, menu)
    };

    if let Some(ref active) = active_menu
        && let Some(cef_cmd_id) = try_run_via_menu_callback(active, &command)
    {
        debug!(
            ?tab_id,
            menu_id,
            cef_cmd_id,
            ?command,
            "Executing CEF native context menu command"
        );
        active.callback.cont(cef_cmd_id, EventFlags::default());
        return;
    }

    let frame_id = active_menu
        .as_ref()
        .map(|m| m.frame_id.clone())
        .unwrap_or_default();
    if let Some(menu) = active_menu {
        menu.callback.cancel();
    }

    let Some(browser) = browser else {
        return;
    };
    let host = browser.host();
    let target_frame = resolve_target_frame(&browser, &frame_id);

    debug!(
        ?tab_id,
        menu_id,
        ?command,
        "Executing page context menu command"
    );
    match command {
        EngineContextCommand::Print => {
            if let Some(host) = host {
                host.print();
            }
        }
        EngineContextCommand::InspectElement { x_dip, y_dip } => {
            if let Some(host) = host {
                let win_info = WindowInfo {
                    window_name: CefString::from("DevTools • Vetra"),
                    ..Default::default()
                };
                let settings = BrowserSettings::default();
                let pt = Point { x: x_dip, y: y_dip };
                host.show_dev_tools(Some(&win_info), None, Some(&settings), Some(&pt));
            }
        }
        EngineContextCommand::Undo => {
            if let Some(frame) = target_frame {
                frame.undo();
            }
        }
        EngineContextCommand::Redo => {
            if let Some(frame) = target_frame {
                frame.redo();
            }
        }
        EngineContextCommand::Cut => {
            if let Some(frame) = target_frame {
                frame.cut();
            }
        }
        EngineContextCommand::Copy => {
            if let Some(frame) = target_frame {
                frame.copy();
            }
        }
        EngineContextCommand::Paste => {
            if let Some(frame) = target_frame {
                frame.paste();
            }
        }
        EngineContextCommand::PastePlain => {
            if let Some(frame) = target_frame {
                frame.paste_and_match_style();
            }
        }
        EngineContextCommand::Delete => {
            if let Some(frame) = target_frame {
                frame.del();
            }
        }
        EngineContextCommand::SelectAll => {
            if let Some(frame) = target_frame {
                frame.select_all();
            }
        }
        EngineContextCommand::ReplaceMisspelling { word } => {
            if let Some(host) = host {
                let cef_word = CefString::from(word.as_str());
                host.replace_misspelling(Some(&cef_word));
            }
        }
        EngineContextCommand::AddToDictionary { word } => {
            if let Some(host) = host {
                let cef_word = CefString::from(word.as_str());
                host.add_word_to_dictionary(Some(&cef_word));
            }
        }
        EngineContextCommand::SaveLinkAs { url }
        | EngineContextCommand::SaveImageAs { url }
        | EngineContextCommand::SaveMediaAs { url } => {
            if !url.trim().is_empty()
                && let Some(host) = host
            {
                let cef_url = CefString::from(url.as_str());
                host.start_download(Some(&cef_url));
            }
        }
        EngineContextCommand::MediaTogglePlay => {
            send_context_media_action_to_frame(target_frame.as_ref(), "play_pause");
        }
        EngineContextCommand::MediaToggleMute => {
            send_context_media_action_to_frame(target_frame.as_ref(), "toggle_mute");
        }
        EngineContextCommand::MediaToggleLoop => {
            send_context_media_action_to_frame(target_frame.as_ref(), "toggle_loop");
        }
        EngineContextCommand::MediaToggleControls => {
            send_context_media_action_to_frame(target_frame.as_ref(), "toggle_controls");
        }
        EngineContextCommand::MediaTogglePictureInPicture => {
            send_context_media_action_to_frame(target_frame.as_ref(), "toggle_pip");
        }
        EngineContextCommand::ReloadFrame => {
            if let Some(frame) = target_frame {
                let code = CefString::from("window.location.reload();");
                frame.execute_java_script(Some(&code), None, 0);
            }
        }
        EngineContextCommand::CopyImage { url } => {
            let trimmed = url.trim();
            if !trimmed.is_empty() {
                start_copy_image_download(
                    Some(&browser),
                    tab_id,
                    trimmed,
                    &frame_id,
                    true,
                    Arc::downgrade(shared),
                    pump_wake.clone(),
                );
            } else {
                send_context_copy_image_to_frame(target_frame.as_ref());
            }
        }
        EngineContextCommand::CopyVideoFrame
        | EngineContextCommand::SaveVideoFrameAs
        | EngineContextCommand::CopyLinkToText => {}
    }
}

wrap_dev_tools_message_observer! {
    struct VetraMhtmlSnapshotObserver {
        tab_id: TabId,
        expected_msg_id: i32,
        target_path: PathBuf,
        shared: Weak<Mutex<SharedState>>,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            message_id: ::std::os::raw::c_int,
            success: ::std::os::raw::c_int,
            result: Option<&[u8]>,
        ) {
            if message_id != self.expected_msg_id {
                return;
            }
            let registration = if let Some(shared) = self.shared.upgrade() {
                let mut state = shared.lock().expect("cef state lock");
                if state.shutting_down {
                    state.pending_devtools_registrations.remove(&(self.tab_id, message_id));
                    return;
                }
                state
                    .pending_devtools_registrations
                    .remove(&(self.tab_id, message_id))
            } else {
                return;
            };
            drop(registration);

            if success == 0 {
                let msg = result
                    .and_then(|b| std::str::from_utf8(b).ok())
                    .unwrap_or("<empty>");
                warn!(
                    tab_id = ?self.tab_id,
                    path = %self.target_path.display(),
                    error = %msg,
                    "CEF Page.captureSnapshot MHTML method failed"
                );
                return;
            }
            let Some(raw_bytes) = result else {
                warn!(tab_id = ?self.tab_id, "CEF Page.captureSnapshot returned empty result");
                return;
            };
            let Some(mhtml) = extract_cdp_snapshot_data(raw_bytes) else {
                warn!(
                    tab_id = ?self.tab_id,
                    raw_len = raw_bytes.len(),
                    "Failed to decode Page.captureSnapshot MHTML JSON"
                );
                return;
            };
            if let Some(parent) = self.target_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(&self.target_path, mhtml.as_bytes()) {
                Ok(()) => {
                    debug!(
                        tab_id = ?self.tab_id,
                        path = %self.target_path.display(),
                        bytes = mhtml.len(),
                        "Saved page snapshot as MHTML"
                    );
                }
                Err(err) => {
                    warn!(
                        %err,
                        tab_id = ?self.tab_id,
                        path = %self.target_path.display(),
                        "Failed to write MHTML snapshot file"
                    );
                }
            }
        }
    }
}

wrap_string_visitor! {
    struct VetraSaveHtmlVisitor {
        tab_id: TabId,
        target_path: PathBuf,
    }

    impl CefStringVisitor {
        fn visit(&self, string: Option<&CefString>) {
            let html = string.map(ToString::to_string).unwrap_or_default();
            if let Some(parent) = self.target_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(&self.target_path, html.as_bytes()) {
                Ok(()) => {
                    debug!(
                        tab_id = ?self.tab_id,
                        path = %self.target_path.display(),
                        bytes = html.len(),
                        "Saved page HTML source"
                    );
                }
                Err(err) => {
                    warn!(
                        %err,
                        tab_id = ?self.tab_id,
                        path = %self.target_path.display(),
                        "Failed to write saved HTML file"
                    );
                }
            }
        }
    }
}

wrap_pdf_print_callback! {
    struct VetraSavePdfCallback {
        tab_id: TabId,
    }

    impl PdfPrintCallback {
        fn on_pdf_print_finished(&self, path: Option<&CefString>, ok: ::std::os::raw::c_int) {
            let p = path.map(ToString::to_string).unwrap_or_default();
            if ok != 0 {
                debug!(tab_id = ?self.tab_id, path = %p, "Saved page as PDF");
            } else {
                warn!(tab_id = ?self.tab_id, path = %p, "Failed to save page as PDF");
            }
        }
    }
}

pub(crate) fn save_page_now(
    shared: &Arc<Mutex<SharedState>>,
    tab_id: TabId,
    path: &std::path::Path,
    format: PageSaveFormat,
) {
    let final_path = format.ensure_path_extension(path);
    if let Some(parent) = final_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let (browser, msg_id) = {
        let mut state = shared.lock().expect("cef state lock");
        if state.shutting_down {
            return;
        }
        let b = state.browsers.get(&tab_id).cloned();
        let id = if format == PageSaveFormat::Mhtml {
            state.alloc_devtools_message_id()
        } else {
            0
        };
        (b, id)
    };
    let Some(browser) = browser else {
        return;
    };

    match format {
        PageSaveFormat::Mhtml => {
            let Some(host) = browser.host() else {
                return;
            };
            let mut observer = VetraMhtmlSnapshotObserver::new(
                tab_id,
                msg_id,
                final_path.clone(),
                Arc::downgrade(shared),
            );
            let Some(reg) = host.add_dev_tools_message_observer(Some(&mut observer)) else {
                warn!(?tab_id, "add_dev_tools_message_observer returned None");
                return;
            };
            {
                let mut state = shared.lock().expect("cef state lock");
                if state.shutting_down {
                    return;
                }
                state
                    .pending_devtools_registrations
                    .insert((tab_id, msg_id), reg);
            }
            let mut params = dictionary_value_create();
            if let Some(ref dict) = params {
                let k = CefString::from("format");
                let v = CefString::from("mhtml");
                let _ = dict.set_string(Some(&k), Some(&v));
            }
            let method = CefString::from("Page.captureSnapshot");
            let sent = host.execute_dev_tools_method(msg_id, Some(&method), params.as_mut());
            if sent == 0 {
                let removed = shared
                    .lock()
                    .expect("cef state lock")
                    .pending_devtools_registrations
                    .remove(&(tab_id, msg_id));
                drop(removed);
                warn!(
                    ?tab_id,
                    path = %final_path.display(),
                    "execute_dev_tools_method(Page.captureSnapshot) returned 0"
                );
            }
        }
        PageSaveFormat::HtmlOnly => {
            if let Some(frame) = browser.main_frame() {
                let mut visitor = VetraSaveHtmlVisitor::new(tab_id, final_path);
                frame.source(Some(&mut visitor));
            }
        }
        PageSaveFormat::Pdf => {
            if let Some(host) = browser.host() {
                let settings = PdfPrintSettings {
                    print_background: 1,
                    ..Default::default()
                };
                let path_str = final_path.to_string_lossy();
                let cef_path = CefString::from(path_str.as_ref());
                let mut cb = VetraSavePdfCallback::new(tab_id);
                host.print_to_pdf(Some(&cef_path), Some(&settings), Some(&mut cb));
            }
        }
    }
}
