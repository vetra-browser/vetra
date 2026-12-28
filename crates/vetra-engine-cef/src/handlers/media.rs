use crate::state::SharedState;
use cef::rc::Rc;
use cef::{
    Browser, CefString, CefStringList, DictionaryValue, Frame, ImplBrowser, ImplDictionaryValue,
    ImplFrame, ImplListValue, ImplProcessMessage, ImplRenderProcessHandler, ImplV8Context,
    ImplV8Handler, ImplV8Value, ProcessId, ProcessMessage, RenderProcessHandler, V8Context,
    V8Exception, V8Handler, V8Value, WrapRenderProcessHandler, WrapV8Handler,
    dictionary_value_create, process_message_create, v8_context_get_current_context,
    v8_value_create_bool, v8_value_create_function, v8_value_create_string,
    wrap_render_process_handler, wrap_v8_handler,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use vetra_core::TabId;

pub(crate) const IPC_MEDIA_PLAYING: &str = "vetra.media_playing";
pub(crate) const IPC_MEDIA_RELEASE: &str = "vetra.media_release";
pub(crate) const IPC_CONTEXT_TARGET: &str = "vetra.context_target";
pub(crate) const IPC_CONTEXT_MEDIA_ACTION: &str = "vetra.context_media_action";
pub(crate) const IPC_CONTEXT_COPY_IMAGE: &str = "vetra.context_copy_image";
pub(crate) const IPC_CONTEXT_IMAGE_DATA: &str = "vetra.context_image_data";
pub(crate) const EXTRA_INFO_DEFER_MEDIA_KEY: &str = "vetra.defer_media";

/// Self-contained media playback observer and background-tab autoplay gate installed into each
/// frame's V8 context without exposing any properties on `window`.
///
/// - Reports `(playing, audible)` whenever any `<audio>` / `<video>` element (including Shadow DOM
///   and detached `new Audio()`) or an active Web Audio scheduled source starts, pauses, ends, or
///   changes mute/volume state.
/// - When `initiallyDeferred` is `true` (a tab loaded in the background that has not yet been
///   activated while `defer_background_tab_media` is enabled), holds programmatic `play()` calls
///   in a pending `Promise` (without rejecting, so players like YouTube/Twitch do not fall back to
///   muted background playback), pauses declarative `<video autoplay>` / `<audio autoplay>`
///   elements, and suspends running `AudioContext` instances until the returned `releaseDeferred`
///   closure is invoked on first tab activation (or when the user turns off the setting).
const MEDIA_TRACKER_INSTALLER_JS: &str = include_str!("media_tracker.js");

pub(crate) fn build_browser_extra_info(defer_media: bool) -> Option<DictionaryValue> {
    if !defer_media {
        return None;
    }
    let dict = dictionary_value_create()?;
    let key = CefString::from(EXTRA_INFO_DEFER_MEDIA_KEY);
    let _ = dict.set_bool(Some(&key), 1);
    Some(dict)
}

pub(crate) fn send_release_deferred_media_to_frame(frame: Option<&Frame>) {
    let Some(frame) = frame else { return };
    if frame.is_valid() == 0 {
        return;
    }
    let name = CefString::from(IPC_MEDIA_RELEASE);
    let Some(mut msg) = process_message_create(Some(&name)) else {
        return;
    };
    frame.send_process_message(ProcessId::RENDERER, Some(&mut msg));
}

pub(crate) fn send_release_deferred_media_to_browser(browser: &Browser) {
    let mut sent_ids = HashSet::new();
    if let Some(main) = browser.main_frame() {
        let id = CefString::from(&main.identifier()).to_string();
        if !id.is_empty() {
            sent_ids.insert(id);
        }
        send_release_deferred_media_to_frame(Some(&main));
    }
    let mut ids = CefStringList::new();
    browser.frame_identifiers(Some(&mut ids));
    for id in ids {
        if id.is_empty() || !sent_ids.insert(id.clone()) {
            continue;
        }
        let key = CefString::from(id.as_str());
        if let Some(frame) = browser.frame_by_identifier(Some(&key)) {
            send_release_deferred_media_to_frame(Some(&frame));
        }
    }
}

pub(crate) fn send_context_copy_image_to_frame(frame: Option<&Frame>) {
    let Some(frame) = frame else { return };
    if frame.is_valid() == 0 {
        return;
    }
    let name = CefString::from(IPC_CONTEXT_COPY_IMAGE);
    let Some(mut msg) = process_message_create(Some(&name)) else {
        return;
    };
    frame.send_process_message(ProcessId::RENDERER, Some(&mut msg));
}

fn send_context_image_data_ipc(frame: Option<&Frame>, data_url: &str) {
    let Some(frame) = frame else { return };
    if frame.is_valid() == 0 || data_url.is_empty() {
        return;
    }
    let name = CefString::from(IPC_CONTEXT_IMAGE_DATA);
    let Some(mut msg) = process_message_create(Some(&name)) else {
        return;
    };
    if let Some(args) = msg.argument_list() {
        let cef_data = CefString::from(data_url);
        let _ = args.set_string(0, Some(&cef_data));
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut msg));
}

pub(crate) fn send_context_media_action_to_frame(frame: Option<&Frame>, action: &str) {
    let Some(frame) = frame else { return };
    if frame.is_valid() == 0 {
        return;
    }
    let name = CefString::from(IPC_CONTEXT_MEDIA_ACTION);
    let Some(mut msg) = process_message_create(Some(&name)) else {
        return;
    };
    if let Some(args) = msg.argument_list() {
        let cef_act = CefString::from(action);
        let _ = args.set_string(0, Some(&cef_act));
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut msg));
}

fn send_context_target_ipc(frame: Option<&Frame>, link_text: &str) {
    let Some(frame) = frame else { return };
    if frame.is_valid() == 0 {
        return;
    }
    let name = CefString::from(IPC_CONTEXT_TARGET);
    let Some(mut msg) = process_message_create(Some(&name)) else {
        return;
    };
    if let Some(args) = msg.argument_list() {
        let cef_txt = CefString::from(link_text);
        let _ = args.set_string(0, Some(&cef_txt));
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut msg));
}

fn send_media_playing_ipc(frame: Option<&Frame>, playing: bool, audible: bool) {
    let Some(frame) = frame else { return };
    if frame.is_valid() == 0 {
        return;
    }
    let name = CefString::from(IPC_MEDIA_PLAYING);
    let Some(mut msg) = process_message_create(Some(&name)) else {
        return;
    };
    if let Some(args) = msg.argument_list() {
        let _ = args.set_bool(0, i32::from(playing));
        let _ = args.set_bool(1, i32::from(playing && audible));
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut msg));
}

wrap_v8_handler! {
    struct VetraMediaV8Handler;

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> ::std::os::raw::c_int {
            let playing = arguments
                .and_then(|args| args.first())
                .and_then(|val| val.as_ref())
                .is_some_and(|val| val.bool_value() != 0);
            let audible = arguments
                .and_then(|args| args.get(1))
                .and_then(|val| val.as_ref())
                .map_or(playing, |val| val.bool_value() != 0);
            let frame = v8_context_get_current_context().and_then(|ctx| ctx.frame());
            send_media_playing_ipc(frame.as_ref(), playing, playing && audible);
            1
        }
    }
}

wrap_v8_handler! {
    struct VetraContextTargetV8Handler;

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> ::std::os::raw::c_int {
            let link_text = arguments
                .and_then(|args| args.first())
                .and_then(|val| val.as_ref())
                .filter(|val| val.is_string() != 0)
                .map(|val| CefString::from(&val.string_value()).to_string())
                .unwrap_or_default();
            let frame = v8_context_get_current_context().and_then(|ctx| ctx.frame());
            send_context_target_ipc(frame.as_ref(), &link_text);
            1
        }
    }
}

type FrameCommandCallbackMap = HashMap<i32, Vec<(String, V8Context, V8Value)>>;

wrap_render_process_handler! {
    struct VetraRenderProcessHandler {
        deferred_browsers: Arc<Mutex<HashSet<i32>>>,
        frame_callbacks: Arc<Mutex<FrameCommandCallbackMap>>,
    }

    impl RenderProcessHandler {
        fn on_browser_created(
            &self,
            browser: Option<&mut Browser>,
            extra_info: Option<&mut DictionaryValue>,
        ) {
            let Some(browser_id) = browser.as_ref().map(|b| b.identifier()) else {
                return;
            };
            let defer = extra_info.is_some_and(|dict| {
                let key = CefString::from(EXTRA_INFO_DEFER_MEDIA_KEY);
                dict.has_key(Some(&key)) != 0 && dict.bool(Some(&key)) != 0
            });
            let mut deferred = self
                .deferred_browsers
                .lock()
                .expect("renderer deferred browsers lock");
            if defer {
                deferred.insert(browser_id);
            } else {
                deferred.remove(&browser_id);
            }
        }

        fn on_browser_destroyed(&self, browser: Option<&mut Browser>) {
            let Some(browser_id) = browser.as_ref().map(|b| b.identifier()) else {
                return;
            };
            self.deferred_browsers
                .lock()
                .expect("renderer deferred browsers lock")
                .remove(&browser_id);
            self.frame_callbacks
                .lock()
                .expect("renderer frame callbacks lock")
                .remove(&browser_id);
        }

        fn on_context_created(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            let Some(context) = context else { return };
            let browser_id = browser.as_ref().map(|b| b.identifier());
            let frame_id = frame
                .as_ref()
                .map(|f| CefString::from(&f.identifier()).to_string())
                .unwrap_or_default();
            let initially_deferred = browser_id.is_some_and(|id| {
                self.deferred_browsers
                    .lock()
                    .expect("renderer deferred browsers lock")
                    .contains(&id)
            });
            if context.enter() == 0 {
                return;
            }
            let mut handler = VetraMediaV8Handler::new();
            let mut ctx_handler = VetraContextTargetV8Handler::new();
            let fn_name = CefString::from("vetraReportMedia");
            let ctx_fn_name = CefString::from("vetraReportContextTarget");
            if let (Some(report_fn), Some(report_ctx_fn)) = (
                v8_value_create_function(Some(&fn_name), Some(&mut handler)),
                v8_value_create_function(Some(&ctx_fn_name), Some(&mut ctx_handler)),
            ) {
                let defer_val = v8_value_create_bool(i32::from(initially_deferred));
                let code = CefString::from(MEDIA_TRACKER_INSTALLER_JS);
                let mut installer: Option<V8Value> = None;
                let mut exception: Option<V8Exception> = None;
                let ok = context.eval(
                    Some(&code),
                    None,
                    1,
                    Some(&mut installer),
                    Some(&mut exception),
                );
                if ok != 0
                    && let Some(installer_fn) = installer
                {
                    let args = [Some(report_fn), Some(report_ctx_fn), defer_val];
                    let ret = installer_fn.execute_function(None, Some(&args));
                    if let (Some(bid), Some(dispatch_fn)) = (browser_id, ret)
                        && dispatch_fn.is_function() != 0
                    {
                        self.frame_callbacks
                            .lock()
                            .expect("renderer frame callbacks lock")
                            .entry(bid)
                            .or_default()
                            .push((frame_id, context.clone(), dispatch_fn));
                    }
                }
            }
            let _ = context.exit();
        }

        fn on_context_released(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            if let (Some(bid), Some(released_ctx)) =
                (browser.as_ref().map(|b| b.identifier()), context)
            {
                let mut map = self
                    .frame_callbacks
                    .lock()
                    .expect("renderer frame callbacks lock");
                if let Some(entries) = map.get_mut(&bid) {
                    entries.retain(|(_, ctx, _)| {
                        ctx.is_valid() != 0 && ctx.is_same(Some(released_ctx)) == 0
                    });
                    if entries.is_empty() {
                        map.remove(&bid);
                    }
                }
            }
            send_media_playing_ipc(frame.as_deref(), false, false);
        }

        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let Some(message) = message else {
                return 0;
            };
            let msg_name = CefString::from(&message.name()).to_string();
            if msg_name == IPC_MEDIA_RELEASE {
                let Some(browser_id) = browser.as_ref().map(|b| b.identifier()) else {
                    return 1;
                };
                self.deferred_browsers
                    .lock()
                    .expect("renderer deferred browsers lock")
                    .remove(&browser_id);
                let callbacks = self
                    .frame_callbacks
                    .lock()
                    .expect("renderer frame callbacks lock")
                    .get(&browser_id)
                    .cloned()
                    .unwrap_or_default();
                let rel_kind = CefString::from("release");
                for (_, ctx, dispatch_fn) in callbacks {
                    if ctx.is_valid() != 0 && ctx.enter() != 0 {
                        let kind_val = v8_value_create_string(Some(&rel_kind));
                        let _ = dispatch_fn.execute_function(None, Some(&[kind_val]));
                        let _ = ctx.exit();
                    }
                }
                return 1;
            }
            if msg_name == IPC_CONTEXT_MEDIA_ACTION {
                let Some(browser_id) = browser.as_ref().map(|b| b.identifier()) else {
                    return 1;
                };
                let target_fid = frame
                    .as_ref()
                    .map(|f| CefString::from(&f.identifier()).to_string())
                    .unwrap_or_default();
                let action = message
                    .argument_list()
                    .map(|args| CefString::from(&args.string(0)).to_string())
                    .unwrap_or_default();
                if action.is_empty() {
                    return 1;
                }
                let callbacks = self
                    .frame_callbacks
                    .lock()
                    .expect("renderer frame callbacks lock")
                    .get(&browser_id)
                    .cloned()
                    .unwrap_or_default();
                let media_kind = CefString::from("media");
                let act_str = CefString::from(action.as_str());
                for (fid, ctx, dispatch_fn) in callbacks {
                    if (!target_fid.is_empty() && fid != target_fid) || ctx.is_valid() == 0 {
                        continue;
                    }
                    if ctx.enter() != 0 {
                        let kind_val = v8_value_create_string(Some(&media_kind));
                        let act_val = v8_value_create_string(Some(&act_str));
                        let _ = dispatch_fn.execute_function(None, Some(&[kind_val, act_val]));
                        let _ = ctx.exit();
                    }
                }
                return 1;
            }
            if msg_name == IPC_CONTEXT_COPY_IMAGE {
                let Some(browser_id) = browser.as_ref().map(|b| b.identifier()) else {
                    return 1;
                };
                let target_fid = frame
                    .as_ref()
                    .map(|f| CefString::from(&f.identifier()).to_string())
                    .unwrap_or_default();
                let callbacks = self
                    .frame_callbacks
                    .lock()
                    .expect("renderer frame callbacks lock")
                    .get(&browser_id)
                    .cloned()
                    .unwrap_or_default();
                let cap_kind = CefString::from("capture_image");
                let mut captured = String::new();
                for (fid, ctx, dispatch_fn) in callbacks {
                    if (!target_fid.is_empty() && fid != target_fid) || ctx.is_valid() == 0 {
                        continue;
                    }
                    if ctx.enter() != 0 {
                        let kind_val = v8_value_create_string(Some(&cap_kind));
                        if let Some(ret) = dispatch_fn.execute_function(None, Some(&[kind_val]))
                            && ret.is_string() != 0
                        {
                            captured = CefString::from(&ret.string_value()).to_string();
                        }
                        let _ = ctx.exit();
                    }
                    if !captured.is_empty() {
                        break;
                    }
                }
                if captured.starts_with("data:image/png;base64,") {
                    send_context_image_data_ipc(frame.as_deref(), &captured);
                }
                return 1;
            }
            0
        }
    }
}

pub(crate) fn new_render_process_handler() -> RenderProcessHandler {
    #[allow(clippy::arc_with_non_send_sync)]
    VetraRenderProcessHandler::new(
        Arc::new(Mutex::new(HashSet::new())),
        Arc::new(Mutex::new(HashMap::new())),
    )
}

#[cfg(test)]
pub(crate) fn record_frame_media_playing(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    frame_id: &str,
    is_playing: bool,
) -> bool {
    record_frame_media_state(shared, tab_id, frame_id, is_playing, is_playing)
}

pub(crate) fn record_frame_media_state(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    frame_id: &str,
    is_playing: bool,
    is_audible: bool,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if state.shutting_down {
        return false;
    }
    let key = if frame_id.is_empty() {
        "<main>"
    } else {
        frame_id
    };
    if is_playing {
        state
            .playing_media_frames
            .entry(tab_id)
            .or_default()
            .insert(key.to_string());
    } else if let Some(frames) = state.playing_media_frames.get_mut(&tab_id) {
        frames.remove(key);
        if frames.is_empty() {
            state.playing_media_frames.remove(&tab_id);
        }
    }
    if is_playing && is_audible {
        state
            .audible_media_frames
            .entry(tab_id)
            .or_default()
            .insert(key.to_string());
    } else if let Some(frames) = state.audible_media_frames.get_mut(&tab_id) {
        frames.remove(key);
        if frames.is_empty() {
            state.audible_media_frames.remove(&tab_id);
        }
    }
    state.sync_tab_media_playing(tab_id)
}

pub(crate) fn record_media_capture_change(
    shared: &Mutex<SharedState>,
    tab_id: TabId,
    has_access: bool,
) -> bool {
    let mut state = shared.lock().expect("cef state lock");
    if state.shutting_down {
        return false;
    }
    if has_access {
        state.media_capture_tabs.insert(tab_id);
    } else {
        state.media_capture_tabs.remove(&tab_id);
    }
    state.sync_tab_media_playing(tab_id)
}
