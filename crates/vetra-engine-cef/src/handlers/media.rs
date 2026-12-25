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
const MEDIA_TRACKER_INSTALLER_JS: &str = r#"(function(report, reportContextTarget, initiallyDeferred) {
  if (typeof window !== 'object' || !window) return null;
  const trackedMedia = new Set();
  const boundMedia = new WeakSet();
  const activeAudioNodes = new Set();
  let isDeferred = Boolean(initiallyDeferred);
  let lastContextMedia = null;
  let lastContextImage = null;
  const deferredMedia = new Map();
  const deferredAudioContexts = new Map();
  let internalPauseDepth = 0;
  let lastPlaying = false;
  let lastAudible = false;
  let pollTimer = null;

  const origPlay = (typeof HTMLMediaElement !== 'undefined' && HTMLMediaElement.prototype)
    ? HTMLMediaElement.prototype.play
    : null;
  const origPause = (typeof HTMLMediaElement !== 'undefined' && HTMLMediaElement.prototype)
    ? HTMLMediaElement.prototype.pause
    : null;
  const BaseAudioCtx = window.BaseAudioContext || window.AudioContext || window.webkitAudioContext;
  const origCtxResume = (BaseAudioCtx && BaseAudioCtx.prototype)
    ? BaseAudioCtx.prototype.resume
    : null;
  const origCtxSuspend = (BaseAudioCtx && BaseAudioCtx.prototype)
    ? BaseAudioCtx.prototype.suspend
    : null;
  const origCtxClose = (BaseAudioCtx && BaseAudioCtx.prototype)
    ? BaseAudioCtx.prototype.close
    : null;

  function makeAbortError(message) {
    return typeof DOMException === 'function'
      ? new DOMException(message, 'AbortError')
      : new Error(message);
  }

  function pauseSilently(el) {
    if (!origPause || !el) return;
    internalPauseDepth += 1;
    try {
      if (!el.paused) {
        Reflect.apply(origPause, el, []);
      }
    } catch (_) {
    } finally {
      internalPauseDepth -= 1;
    }
  }

  function isElementPlaying(el) {
    try {
      return Boolean(!isDeferred && el && !el.paused && !el.ended);
    } catch (_) {
      return false;
    }
  }

  function isElementAudible(el) {
    try {
      if (isDeferred || !el || el.paused || el.ended || el.muted) return false;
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
      return Boolean(!isDeferred && node && node.context && node.context.state === 'running');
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
      } else if (!deferredMedia.has(el)) {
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
    if (
      isDeferred &&
      e &&
      (e.type === 'play' || e.type === 'playing') &&
      target &&
      typeof HTMLMediaElement !== 'undefined' &&
      (target instanceof HTMLMediaElement) &&
      !target.paused
    ) {
      if (!deferredMedia.has(target)) {
        deferredMedia.set(target, []);
      }
      pauseSilently(target);
      sync();
      return;
    }
    sync();
  }

  for (const ev of MEDIA_EVENTS) {
    window.addEventListener(ev, onWindowMediaEvent, { capture: true, passive: true });
  }

  if (typeof HTMLMediaElement !== 'undefined' && HTMLMediaElement.prototype) {
    if (typeof origPlay === 'function') {
      HTMLMediaElement.prototype.play = function() {
        bindMediaElement(this);
        if (isDeferred) {
          pauseSilently(this);
          let list = deferredMedia.get(this);
          if (!list) {
            list = [];
            deferredMedia.set(this, list);
          }
          sync();
          if (typeof Promise === 'function') {
            return new Promise(function(resolve, reject) {
              list.push({ resolve: resolve, reject: reject });
            });
          }
          return undefined;
        }
        const res = Reflect.apply(origPlay, this, arguments);
        if (res && typeof res.then === 'function') {
          res.then(sync, sync);
        }
        sync();
        return res;
      };
    }
    if (typeof origPause === 'function') {
      HTMLMediaElement.prototype.pause = function() {
        const res = Reflect.apply(origPause, this, arguments);
        if (isDeferred && internalPauseDepth === 0) {
          const pending = deferredMedia.get(this);
          if (pending) {
            deferredMedia.delete(this);
            const err = makeAbortError('The play() request was interrupted by a call to pause().');
            for (const item of pending) {
              try { item.reject(err); } catch (_) {}
            }
          }
        }
        sync();
        return res;
      };
    }
  }

  function deferAudioContextIfNeeded(ctx) {
    if (!isDeferred || !ctx) return;
    if (!deferredAudioContexts.has(ctx)) {
      deferredAudioContexts.set(ctx, []);
    }
    if (ctx.state === 'running' && typeof origCtxSuspend === 'function') {
      try {
        const p = Reflect.apply(origCtxSuspend, ctx, []);
        if (p && typeof p.then === 'function') {
          p.then(sync, sync);
        }
      } catch (_) {}
    }
  }

  if (BaseAudioCtx && BaseAudioCtx.prototype) {
    if (typeof origCtxResume === 'function') {
      BaseAudioCtx.prototype.resume = function() {
        if (isDeferred) {
          let list = deferredAudioContexts.get(this);
          if (!list) {
            list = [];
            deferredAudioContexts.set(this, list);
          }
          if (this.state === 'running' && typeof origCtxSuspend === 'function') {
            try {
              const sp = Reflect.apply(origCtxSuspend, this, []);
              if (sp && typeof sp.then === 'function') {
                sp.then(sync, sync);
              }
            } catch (_) {}
          }
          if (typeof Promise === 'function') {
            return new Promise(function(resolve, reject) {
              list.push({ resolve: resolve, reject: reject });
            });
          }
          return undefined;
        }
        return Reflect.apply(origCtxResume, this, arguments);
      };
    }
    if (typeof origCtxSuspend === 'function') {
      BaseAudioCtx.prototype.suspend = function() {
        if (isDeferred) {
          const pending = deferredAudioContexts.get(this);
          deferredAudioContexts.delete(this);
          if (pending) {
            for (const item of pending) {
              try { item.resolve(undefined); } catch (_) {}
            }
          }
        }
        return Reflect.apply(origCtxSuspend, this, arguments);
      };
    }
    if (typeof origCtxClose === 'function') {
      BaseAudioCtx.prototype.close = function() {
        if (isDeferred) {
          const pending = deferredAudioContexts.get(this);
          deferredAudioContexts.delete(this);
          if (pending) {
            const err = makeAbortError('Cannot resume a closed AudioContext.');
            for (const item of pending) {
              try { item.reject(err); } catch (_) {}
            }
          }
        }
        return Reflect.apply(origCtxClose, this, arguments);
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
      if (node.context) {
        if (typeof node.context.addEventListener === 'function') {
          node.context.addEventListener('statechange', function() {
            if (isDeferred) {
              deferAudioContextIfNeeded(node.context);
            }
            sync();
          }, { passive: true });
        }
        if (isDeferred) {
          deferAudioContextIfNeeded(node.context);
        }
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
      if (el && !el.paused && !el.ended) {
        bindMediaElement(el);
        if (isDeferred) {
          if (!deferredMedia.has(el)) {
            deferredMedia.set(el, []);
          }
          pauseSilently(el);
        }
      }
    }
    sync();
  }
  if (document && document.readyState !== 'loading') {
    scanExisting();
  } else {
    window.addEventListener('DOMContentLoaded', scanExisting, { once: true, passive: true });
  }

  function inspectContextAncestors(start) {
    let anchorText = '';
    let mediaEl = null;
    let imageEl = null;
    let imgAlt = '';
    let cur = start;
    let hops = 0;
    while (cur && hops < 48) {
      hops += 1;
      try {
        const tag = cur.tagName ? String(cur.tagName).toUpperCase() : '';
        if (tag === 'IMG') {
          if (!imageEl) {
            imageEl = cur;
          }
          if (!imgAlt && typeof cur.alt === 'string') {
            imgAlt = cur.alt.trim();
          }
        }
        if (!mediaEl && (tag === 'VIDEO' || tag === 'AUDIO')) {
          mediaEl = cur;
        }
        if (!anchorText && tag === 'A' && cur.hasAttribute && cur.hasAttribute('href')) {
          const raw = (typeof cur.innerText === 'string' && cur.innerText.trim())
            ? cur.innerText
            : (typeof cur.textContent === 'string' ? cur.textContent : '');
          anchorText = raw.replace(/\s+/g, ' ').trim();
        }
      } catch (_) {}
      if (cur.parentElement) {
        cur = cur.parentElement;
      } else if (cur.parentNode && cur.parentNode.host) {
        cur = cur.parentNode.host;
      } else {
        break;
      }
    }
    return { anchorText: anchorText || imgAlt, mediaEl: mediaEl, imageEl: imageEl };
  }

  window.addEventListener('contextmenu', function(e) {
    const target = (e && typeof e.composedPath === 'function' && e.composedPath()[0]) || (e && e.target);
    const found = inspectContextAncestors(target);
    lastContextMedia = found.mediaEl;
    lastContextImage = found.imageEl;
    if (typeof reportContextTarget === 'function') {
      try { reportContextTarget(found.anchorText || ''); } catch (_) {}
    }
  }, { capture: true, passive: true });

  function releaseDeferred() {
    if (!isDeferred) return;
    isDeferred = false;
    const mediaEntries = Array.from(deferredMedia.entries());
    deferredMedia.clear();
    for (const pair of mediaEntries) {
      const el = pair[0];
      const resolvers = pair[1];
      if (!el || el.ended) {
        const err = makeAbortError('The media playback was aborted.');
        for (const r of resolvers) {
          try { r.reject(err); } catch (_) {}
        }
        continue;
      }
      try {
        const p = typeof origPlay === 'function' ? Reflect.apply(origPlay, el, []) : undefined;
        if (p && typeof p.then === 'function') {
          p.then(
            function(val) {
              for (const r of resolvers) {
                try { r.resolve(val); } catch (_) {}
              }
              sync();
            },
            function(err) {
              for (const r of resolvers) {
                try { r.reject(err); } catch (_) {}
              }
              sync();
            }
          );
        } else {
          for (const r of resolvers) {
            try { r.resolve(undefined); } catch (_) {}
          }
        }
      } catch (err) {
        for (const r of resolvers) {
          try { r.reject(err); } catch (_) {}
        }
      }
    }

    const audioEntries = Array.from(deferredAudioContexts.entries());
    deferredAudioContexts.clear();
    for (const pair of audioEntries) {
      const ctx = pair[0];
      const resolvers = pair[1];
      if (!ctx || ctx.state === 'closed' || typeof origCtxResume !== 'function') continue;
      try {
        const p = Reflect.apply(origCtxResume, ctx, []);
        if (p && typeof p.then === 'function') {
          p.then(
            function(val) {
              for (const r of resolvers) {
                try { r.resolve(val); } catch (_) {}
              }
              sync();
            },
            function(err) {
              for (const r of resolvers) {
                try { r.reject(err); } catch (_) {}
              }
              sync();
            }
          );
        }
      } catch (_) {}
    }
    sync();
  }

  function runContextMediaAction(action) {
    let el = lastContextMedia;
    if ((!el || !el.isConnected) && document && typeof document.querySelector === 'function') {
      el = document.querySelector('video, audio');
    }
    if (!el) return;
    try {
      if (action === 'play_pause') {
        if (el.paused) {
          el.play();
        } else {
          el.pause();
        }
      } else if (action === 'toggle_mute') {
        el.muted = !el.muted;
      } else if (action === 'toggle_loop') {
        el.loop = !el.loop;
      } else if (action === 'toggle_controls') {
        el.controls = !el.controls;
      } else if (action === 'toggle_pip') {
        if (document && document.pictureInPictureElement === el && typeof document.exitPictureInPicture === 'function') {
          document.exitPictureInPicture();
        } else if (typeof el.requestPictureInPicture === 'function') {
          el.requestPictureInPicture();
        }
      }
    } catch (_) {}
    sync();
  }

  function captureContextImageDataUrl() {
    const img = lastContextImage;
    if (!img || !document || typeof document.createElement !== 'function') return '';
    try {
      const w = img.naturalWidth || img.width || 0;
      const h = img.naturalHeight || img.height || 0;
      if (w <= 0 || h <= 0 || w > 16384 || h > 16384) return '';
      const canvas = document.createElement('canvas');
      canvas.width = w;
      canvas.height = h;
      const ctx2d = canvas.getContext('2d');
      if (!ctx2d) return '';
      ctx2d.drawImage(img, 0, 0, w, h);
      return canvas.toDataURL('image/png') || '';
    } catch (_) {
      return '';
    }
  }

  return function dispatchBrowserCommand(kind, arg) {
    if (kind === 'media') {
      runContextMediaAction(arg);
    } else if (kind === 'capture_image') {
      return captureContextImageDataUrl();
    } else {
      releaseDeferred();
    }
  };
})"#;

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
