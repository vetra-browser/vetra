use crate::state::SharedState;
use cef::rc::Rc;
use cef::{
    Browser, CefString, Frame, ImplFrame, ImplListValue, ImplProcessMessage,
    ImplRenderProcessHandler, ImplV8Context, ImplV8Handler, ImplV8Value, ProcessId,
    RenderProcessHandler, V8Context, V8Exception, V8Handler, V8Value, WrapRenderProcessHandler,
    WrapV8Handler, process_message_create, v8_context_get_current_context,
    v8_value_create_function, wrap_render_process_handler, wrap_v8_handler,
};
use std::sync::Mutex;
use vetra_core::TabId;

pub(crate) const IPC_MEDIA_PLAYING: &str = "vetra.media_playing";

/// Self-contained media playback observer installed into each frame's V8 context without
/// exposing any properties on `window`. Reports `(playing, audible)` whenever any `<audio>` /
/// `<video>` element in the frame (including Shadow DOM and detached `new Audio()`) or an
/// active Web Audio scheduled source starts, pauses, ends, or changes mute/volume state.
const MEDIA_TRACKER_INSTALLER_JS: &str = r#"(function(report) {
  if (typeof window !== 'object' || !window) return;
  const trackedMedia = new Set();
  const boundMedia = new WeakSet();
  const activeAudioNodes = new Set();
  let lastPlaying = false;
  let lastAudible = false;
  let pollTimer = null;

  function isElementPlaying(el) {
    try {
      return Boolean(el && !el.paused && !el.ended);
    } catch (_) {
      return false;
    }
  }

  function isElementAudible(el) {
    try {
      if (!el || el.paused || el.ended || el.muted) return false;
      if (typeof el.volume === 'number' && el.volume <= 0) return false;
      const srcObj = el.srcObject;
      if (srcObj && typeof srcObj.getAudioTracks === 'function') {
        const tracks = srcObj.getAudioTracks();
        return Array.isArray(tracks) && tracks.some(function(t) {
          return Boolean(t && t.enabled !== false && t.readyState !== 'ended');
        });
      }
      return true;
    } catch (_) {
      return false;
    }
  }

  function isAudioNodeRunning(node) {
    try {
      return Boolean(node && node.context && node.context.state === 'running');
    } catch (_) {
      return false;
    }
  }

  function sync() {
    let playing = false;
    let audible = false;
    for (const el of Array.from(trackedMedia)) {
      if (isElementPlaying(el)) {
        playing = true;
        if (isElementAudible(el)) {
          audible = true;
        }
      } else {
        trackedMedia.delete(el);
      }
    }
    for (const node of Array.from(activeAudioNodes)) {
      if (isAudioNodeRunning(node)) {
        playing = true;
        audible = true;
      } else if (!node || !node.context || node.context.state === 'closed') {
        activeAudioNodes.delete(node);
      }
    }
    if (playing !== lastPlaying || audible !== lastAudible) {
      lastPlaying = playing;
      lastAudible = audible;
      try { report(playing, audible); } catch (_) {}
    }
    if (playing && pollTimer === null) {
      pollTimer = setInterval(sync, 1000);
    } else if (!playing && pollTimer !== null) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
  }

  const MEDIA_EVENTS = ['play', 'playing', 'pause', 'ended', 'emptied', 'abort', 'error', 'volumechange'];

  function bindMediaElement(el) {
    if (!el || typeof HTMLMediaElement === 'undefined' || !(el instanceof HTMLMediaElement)) return;
    trackedMedia.add(el);
    if (!boundMedia.has(el)) {
      boundMedia.add(el);
      for (const ev of MEDIA_EVENTS) {
        el.addEventListener(ev, sync, { passive: true });
      }
    }
  }

  function onWindowMediaEvent(e) {
    const target = (e && typeof e.composedPath === 'function' && e.composedPath()[0]) || (e && e.target);
    bindMediaElement(target);
    sync();
  }

  for (const ev of MEDIA_EVENTS) {
    window.addEventListener(ev, onWindowMediaEvent, { capture: true, passive: true });
  }

  if (typeof HTMLMediaElement !== 'undefined' && HTMLMediaElement.prototype) {
    const origPlay = HTMLMediaElement.prototype.play;
    if (typeof origPlay === 'function') {
      HTMLMediaElement.prototype.play = function() {
        bindMediaElement(this);
        const res = Reflect.apply(origPlay, this, arguments);
        if (res && typeof res.then === 'function') {
          res.then(sync, sync);
        }
        sync();
        return res;
      };
    }
    const origPause = HTMLMediaElement.prototype.pause;
    if (typeof origPause === 'function') {
      HTMLMediaElement.prototype.pause = function() {
        const res = Reflect.apply(origPause, this, arguments);
        sync();
        return res;
      };
    }
  }

  const ScheduledNode = window.AudioScheduledSourceNode;
  if (ScheduledNode && ScheduledNode.prototype && typeof ScheduledNode.prototype.start === 'function') {
    const origStart = ScheduledNode.prototype.start;
    ScheduledNode.prototype.start = function() {
      const node = this;
      const res = Reflect.apply(origStart, node, arguments);
      activeAudioNodes.add(node);
      if (node.context && typeof node.context.addEventListener === 'function') {
        node.context.addEventListener('statechange', sync, { passive: true });
      }
      if (typeof node.addEventListener === 'function') {
        node.addEventListener('ended', function() {
          activeAudioNodes.delete(node);
          sync();
        }, { once: true, passive: true });
      }
      sync();
      return res;
    };
  }

  function scanExisting() {
    if (!document || typeof document.querySelectorAll !== 'function') return;
    for (const el of document.querySelectorAll('audio, video')) {
      if (isElementPlaying(el)) bindMediaElement(el);
    }
    sync();
  }
  if (document && document.readyState !== 'loading') {
    scanExisting();
  } else {
    window.addEventListener('DOMContentLoaded', scanExisting, { once: true, passive: true });
  }
})"#;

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

wrap_render_process_handler! {
    struct VetraRenderProcessHandler;

    impl RenderProcessHandler {
        fn on_context_created(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            let Some(context) = context else { return };
            if context.enter() == 0 {
                return;
            }
            let mut handler = VetraMediaV8Handler::new();
            let fn_name = CefString::from("vetraReportMedia");
            if let Some(report_fn) = v8_value_create_function(Some(&fn_name), Some(&mut handler)) {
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
                    let args = [Some(report_fn)];
                    let _ = installer_fn.execute_function(None, Some(&args));
                }
            }
            let _ = context.exit();
        }

        fn on_context_released(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _context: Option<&mut V8Context>,
        ) {
            send_media_playing_ipc(frame.as_deref(), false, false);
        }
    }
}

pub(crate) fn new_render_process_handler() -> RenderProcessHandler {
    VetraRenderProcessHandler::new()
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
