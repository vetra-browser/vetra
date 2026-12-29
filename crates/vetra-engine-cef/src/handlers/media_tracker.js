(function(report, reportContextTarget, initiallyDeferred) {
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
      if (typeof el.webkitAudioDecodedByteCount === 'number' && el.webkitAudioDecodedByteCount === 0) {
        return false;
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
})