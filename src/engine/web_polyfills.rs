//! Compatibility helpers for the bundled Ultralight WebKit runtime.

pub const MODERN_WEB_POLYFILL_JS: &str = r#"(function(){
  'use strict';
  var g = typeof globalThis !== 'undefined' ? globalThis : window;
  function def(obj, prop, val) {
    try {
      if (obj && typeof obj[prop] === 'undefined') {
        Object.defineProperty(obj, prop, { value: val, writable: true, configurable: true });
      }
    } catch (_) {}
  }

  // ES2022-2024 JS standard helpers
  def(Object, 'hasOwn', function(o, k) {
    return Object.prototype.hasOwnProperty.call(Object(o), k);
  });
  if (!Array.prototype.at) {
    def(Array.prototype, 'at', function(n) {
      n = Math.trunc(n) || 0;
      if (n < 0) n += this.length;
      return (n < 0 || n >= this.length) ? undefined : this[n];
    });
  }
  if (!Array.prototype.findLast) {
    def(Array.prototype, 'findLast', function(fn, thisArg) {
      for (var i = this.length - 1; i >= 0; i--) {
        if (fn.call(thisArg, this[i], i, this)) return this[i];
      }
      return undefined;
    });
  }
  if (!Array.prototype.findLastIndex) {
    def(Array.prototype, 'findLastIndex', function(fn, thisArg) {
      for (var i = this.length - 1; i >= 0; i--) {
        if (fn.call(thisArg, this[i], i, this)) return i;
      }
      return -1;
    });
  }
  if (!Array.prototype.toSorted) {
    def(Array.prototype, 'toSorted', function(cmp) {
      return this.slice().sort(cmp);
    });
  }
  if (!Array.prototype.toReversed) {
    def(Array.prototype, 'toReversed', function() {
      return this.slice().reverse();
    });
  }
  if (!String.prototype.at) {
    def(String.prototype, 'at', function(n) {
      n = Math.trunc(n) || 0;
      if (n < 0) n += this.length;
      return (n < 0 || n >= this.length) ? undefined : this.charAt(n);
    });
  }
  if (!String.prototype.replaceAll) {
    def(String.prototype, 'replaceAll', function(search, rep) {
      if (search instanceof RegExp) return this.replace(search, rep);
      return this.split(String(search)).join(String(rep));
    });
  }
  if (typeof Promise !== 'undefined' && typeof Promise.withResolvers !== 'function') {
    Promise.withResolvers = function() {
      var resolve, reject;
      var promise = new Promise(function(res, rej) { resolve = res; reject = rej; });
      return { promise: promise, resolve: resolve, reject: reject };
    };
  }
  if (typeof URL !== 'undefined' && typeof URL.canParse !== 'function') {
    URL.canParse = function(url, base) {
      try { new URL(url, base); return true; } catch (_) { return false; }
    };
  }

  // Scheduling & cloning
  if (typeof g.queueMicrotask !== 'function') {
    g.queueMicrotask = function(cb) { Promise.resolve().then(cb); };
  }
  if (typeof g.requestIdleCallback !== 'function') {
    g.requestIdleCallback = function(cb, opts) {
      var timeout = opts && opts.timeout ? Math.min(opts.timeout, 50) : 16;
      return setTimeout(function() {
        var start = Date.now();
        cb({ didTimeout: false, timeRemaining: function() { return Math.max(0, 50 - (Date.now() - start)); } });
      }, timeout);
    };
    g.cancelIdleCallback = function(id) { clearTimeout(id); };
  }
  if (typeof g.structuredClone !== 'function') {
    g.structuredClone = function cloneVal(v, seen) {
      if (v === null || typeof v !== 'object') return v;
      if (v instanceof Date) return new Date(v.getTime());
      if (v instanceof RegExp) return new RegExp(v.source, v.flags);
      seen = seen || new WeakMap();
      if (seen.has(v)) return seen.get(v);
      if (Array.isArray(v)) {
        var arr = [];
        seen.set(v, arr);
        for (var i = 0; i < v.length; i++) arr[i] = cloneVal(v[i], seen);
        return arr;
      }
      var out = {};
      seen.set(v, out);
      var keys = Object.keys(v);
      for (var j = 0; j < keys.length; j++) {
        out[keys[j]] = cloneVal(v[keys[j]], seen);
      }
      return out;
    };
  }

  // Crypto UUID
  if (g.crypto && typeof g.crypto.randomUUID !== 'function') {
    try {
      g.crypto.randomUUID = function() {
        var b = new Uint8Array(16);
        g.crypto.getRandomValues(b);
        b[6] = (b[6] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        var h = [];
        for (var i = 0; i < 16; i++) h.push((b[i] + 0x100).toString(16).slice(1));
        return h.slice(0,4).join('')+'-'+h.slice(4,6).join('')+'-'+h.slice(6,8).join('')+'-'+h.slice(8,10).join('')+'-'+h.slice(10,16).join('');
      };
    } catch (_) {}
  }

  // AbortController / AbortSignal helpers
  if (typeof g.AbortController === 'undefined') {
    g.AbortSignal = function() { this.aborted = false; this.reason = undefined; this.onabort = null; };
    g.AbortController = function() {
      var sig = new g.AbortSignal();
      this.signal = sig;
      this.abort = function(r) {
        if (!sig.aborted) {
          sig.aborted = true;
          sig.reason = r !== undefined ? r : new Error('Aborted');
          if (typeof sig.onabort === 'function') sig.onabort();
        }
      };
    };
  }
  if (typeof g.AbortSignal !== 'undefined') {
    if (typeof g.AbortSignal.timeout !== 'function') {
      g.AbortSignal.timeout = function(ms) {
        var c = new AbortController();
        setTimeout(function() { c.abort(new Error('TimeoutError')); }, ms);
        return c.signal;
      };
    }
    if (typeof g.AbortSignal.any !== 'function') {
      g.AbortSignal.any = function(signals) {
        var c = new AbortController();
        for (var i = 0; i < signals.length; i++) {
          if (signals[i] && signals[i].aborted) { c.abort(signals[i].reason); break; }
        }
        return c.signal;
      };
    }
  }

  // IntersectionObserver (immediately marks observed targets visible so lazy-loaded content renders)
  if (typeof g.IntersectionObserver === 'undefined') {
    g.IntersectionObserver = function(cb, opts) {
      this._cb = cb;
      this.root = (opts && opts.root) || null;
      this.rootMargin = (opts && opts.rootMargin) || '0px';
      this.thresholds = [0];
      this._targets = [];
    };
    g.IntersectionObserver.prototype.observe = function(el) {
      if (!el) return;
      this._targets.push(el);
      var self = this;
      setTimeout(function() {
        if (self._targets.indexOf(el) === -1) return;
        var rect = el.getBoundingClientRect ? el.getBoundingClientRect() : { top: 0, left: 0, bottom: 100, right: 100, width: 100, height: 100 };
        try {
          self._cb([{
            target: el,
            isIntersecting: true,
            intersectionRatio: 1,
            boundingClientRect: rect,
            intersectionRect: rect,
            rootBounds: { top: 0, left: 0, bottom: g.innerHeight || 800, right: g.innerWidth || 1280, width: g.innerWidth || 1280, height: g.innerHeight || 800 },
            time: Date.now()
          }], self);
        } catch (_) {}
      }, 16);
    };
    g.IntersectionObserver.prototype.unobserve = function(el) {
      var idx = this._targets.indexOf(el);
      if (idx !== -1) this._targets.splice(idx, 1);
    };
    g.IntersectionObserver.prototype.disconnect = function() { this._targets = []; };
    g.IntersectionObserver.prototype.takeRecords = function() { return []; };
  }

  // ResizeObserver
  if (typeof g.ResizeObserver === 'undefined') {
    g.ResizeObserver = function(cb) { this._cb = cb; this._targets = []; };
    g.ResizeObserver.prototype.observe = function(el) {
      if (!el) return;
      this._targets.push(el);
      var self = this;
      setTimeout(function() {
        if (self._targets.indexOf(el) === -1) return;
        var r = el.getBoundingClientRect ? el.getBoundingClientRect() : { top: 0, left: 0, bottom: 0, right: 0, width: 0, height: 0 };
        try {
          self._cb([{
            target: el,
            contentRect: r,
            borderBoxSize: [{ inlineSize: r.width, blockSize: r.height }],
            contentBoxSize: [{ inlineSize: r.width, blockSize: r.height }]
          }], self);
        } catch (_) {}
      }, 16);
    };
    g.ResizeObserver.prototype.unobserve = function(el) {
      var idx = this._targets.indexOf(el);
      if (idx !== -1) this._targets.splice(idx, 1);
    };
    g.ResizeObserver.prototype.disconnect = function() { this._targets = []; };
  }

  // PerformanceObserver & BroadcastChannel
  if (typeof g.PerformanceObserver === 'undefined') {
    g.PerformanceObserver = function() {};
    g.PerformanceObserver.supportedEntryTypes = [];
    g.PerformanceObserver.prototype.observe = function() {};
    g.PerformanceObserver.prototype.disconnect = function() {};
    g.PerformanceObserver.prototype.takeRecords = function() { return []; };
  }
  if (typeof g.BroadcastChannel === 'undefined') {
    g.BroadcastChannel = function(name) { this.name = name; this.onmessage = null; };
    g.BroadcastChannel.prototype.postMessage = function() {};
    g.BroadcastChannel.prototype.close = function() {};
    g.BroadcastChannel.prototype.addEventListener = function() {};
    g.BroadcastChannel.prototype.removeEventListener = function() {};
  }

  // Document fonts, adoptedStyleSheets, Element/HTMLElement helpers
  if (typeof document !== 'undefined') {
    if (!document.fonts) {
      try {
        Object.defineProperty(document, 'fonts', {
          value: {
            ready: Promise.resolve(),
            load: function() { return Promise.resolve([]); },
            check: function() { return true; },
            add: function() {},
            delete: function() {},
            clear: function() {},
            addEventListener: function() {},
            removeEventListener: function() {}
          },
          configurable: true
        });
      } catch (_) {}
    } else if (typeof document.fonts.load !== 'function') {
      try { document.fonts.load = function() { return Promise.resolve([]); }; } catch (_) {}
    }
    if (typeof Document !== 'undefined' && !('adoptedStyleSheets' in Document.prototype)) {
      try {
        Object.defineProperty(Document.prototype, 'adoptedStyleSheets', {
          get: function() { return this.__nexoraAdoptedSS || (this.__nexoraAdoptedSS = []); },
          set: function(v) { this.__nexoraAdoptedSS = Array.isArray(v) ? v : []; },
          configurable: true
        });
      } catch (_) {}
    }
    if (typeof ShadowRoot !== 'undefined' && !('adoptedStyleSheets' in ShadowRoot.prototype)) {
      try {
        Object.defineProperty(ShadowRoot.prototype, 'adoptedStyleSheets', {
          get: function() { return this.__nexoraAdoptedSS || (this.__nexoraAdoptedSS = []); },
          set: function(v) { this.__nexoraAdoptedSS = Array.isArray(v) ? v : []; },
          configurable: true
        });
      } catch (_) {}
    }
    if (typeof g.CSSStyleSheet === 'undefined') {
      g.CSSStyleSheet = function() { this.cssRules = []; };
    }
    if (g.CSSStyleSheet && !g.CSSStyleSheet.prototype.replaceSync) {
      g.CSSStyleSheet.prototype.replaceSync = function() {};
      g.CSSStyleSheet.prototype.replace = function() { return Promise.resolve(this); };
    }
  }

  if (typeof Element !== 'undefined') {
    if (!Element.prototype.attachInternals) {
      Element.prototype.attachInternals = function() {
        return {
          shadowRoot: this.shadowRoot || null,
          setFormValue: function() {},
          setValidity: function() {},
          checkValidity: function() { return true; },
          reportValidity: function() { return true; },
          states: typeof Set !== 'undefined' ? new Set() : {}
        };
      };
    }
    if (!Element.prototype.checkVisibility) {
      Element.prototype.checkVisibility = function() { return !!this.isConnected; };
    }
    if (!Element.prototype.scrollIntoViewIfNeeded) {
      Element.prototype.scrollIntoViewIfNeeded = function() {
        if (this.scrollIntoView) this.scrollIntoView({ block: 'nearest' });
      };
    }
  }
  if (typeof HTMLElement !== 'undefined') {
    if (!HTMLElement.prototype.showPopover) {
      HTMLElement.prototype.showPopover = function() {};
      HTMLElement.prototype.hidePopover = function() {};
      HTMLElement.prototype.togglePopover = function() { return false; };
    }
  }

  // HTMLMediaElement / HTMLVideoElement / HTMLAudioElement / MediaSource shims
  // (Critical for Ultralight WebKit builds compiled with VIDEO=OFF so sites like YouTube do not throw ReferenceError)
  var hadNativeVideoEl = typeof g.HTMLVideoElement !== 'undefined';
  var emptyTimeRanges = { length: 0, start: function() { return 0; }, end: function() { return 0; } };
  var mediaMethods = {
    canPlayType: function() { return ''; },
    load: function() {},
    play: function() { return Promise.reject(new Error('Playback not supported in lightweight mode')); },
    pause: function() {},
    addTextTrack: function() { return { mode: 'hidden', cues: [], addCue: function(){}, removeCue: function(){} }; },
    captureStream: function() { return null; }
  };
  var videoMethods = {
    getVideoPlaybackQuality: function() { return { totalVideoFrames: 0, droppedVideoFrames: 0, corruptedVideoFrames: 0 }; },
    requestVideoFrameCallback: function(cb) { return setTimeout(function() { cb(Date.now(), {}); }, 16); },
    cancelVideoFrameCallback: function(id) { clearTimeout(id); }
  };

  if (typeof g.HTMLMediaElement === 'undefined') {
    g.HTMLMediaElement = function() {};
    if (typeof HTMLElement !== 'undefined') {
      g.HTMLMediaElement.prototype = Object.create(HTMLElement.prototype);
      g.HTMLMediaElement.prototype.constructor = g.HTMLMediaElement;
    }
    Object.keys(mediaMethods).forEach(function(k) { g.HTMLMediaElement.prototype[k] = mediaMethods[k]; });
  }
  if (typeof g.HTMLVideoElement === 'undefined') {
    g.HTMLVideoElement = function() {};
    g.HTMLVideoElement.prototype = Object.create(g.HTMLMediaElement.prototype);
    g.HTMLVideoElement.prototype.constructor = g.HTMLVideoElement;
    Object.keys(videoMethods).forEach(function(k) { g.HTMLVideoElement.prototype[k] = videoMethods[k]; });
  }
  if (typeof g.HTMLAudioElement === 'undefined') {
    g.HTMLAudioElement = function() {};
    g.HTMLAudioElement.prototype = Object.create(g.HTMLMediaElement.prototype);
    g.HTMLAudioElement.prototype.constructor = g.HTMLAudioElement;
  }
  if (typeof g.Audio === 'undefined') {
    g.Audio = function(src) {
      var el = document.createElement('audio');
      if (src) el.src = src;
      return el;
    };
  }
  if (!hadNativeVideoEl && typeof Document !== 'undefined' && Document.prototype.createElement) {
    var origCreate = Document.prototype.createElement;
    Document.prototype.createElement = function(tagName, options) {
      var el = origCreate.call(this, tagName, options);
      var tag = String(tagName || '').toLowerCase();
      if (tag === 'video' || tag === 'audio') {
        try {
          if (!el.canPlayType) {
            Object.keys(mediaMethods).forEach(function(k) { el[k] = mediaMethods[k]; });
          }
          if (tag === 'video' && !el.getVideoPlaybackQuality) {
            Object.keys(videoMethods).forEach(function(k) { el[k] = videoMethods[k]; });
          }
          if (!('paused' in el)) el.paused = true;
          if (!('ended' in el)) el.ended = false;
          if (!('readyState' in el)) el.readyState = 0;
          if (!('networkState' in el)) el.networkState = 0;
          if (!('duration' in el)) el.duration = NaN;
          if (!('currentTime' in el)) el.currentTime = 0;
          if (!('volume' in el)) el.volume = 1;
          if (!('muted' in el)) el.muted = false;
          if (!('playbackRate' in el)) el.playbackRate = 1;
          if (!('buffered' in el)) el.buffered = emptyTimeRanges;
          if (!('seekable' in el)) el.seekable = emptyTimeRanges;
          if (!('played' in el)) el.played = emptyTimeRanges;
          if (!('textTracks' in el)) el.textTracks = [];
          if (tag === 'video') {
            if (!('videoWidth' in el)) el.videoWidth = 0;
            if (!('videoHeight' in el)) el.videoHeight = 0;
          }
        } catch (_) {}
      }
      return el;
    };
  }
  if (typeof g.MediaSource === 'undefined') {
    g.MediaSource = function() { this.readyState = 'closed'; this.sourceBuffers = []; this.activeSourceBuffers = []; };
    g.MediaSource.isTypeSupported = function() { return false; };
  }
  if (typeof g.SourceBuffer === 'undefined') { g.SourceBuffer = function() {}; }
  if (typeof g.SourceBufferList === 'undefined') { g.SourceBufferList = function() {}; }
  if (typeof g.MediaEncryptedEvent === 'undefined') { g.MediaEncryptedEvent = function(t) { this.type = t; }; }

  // Navigator capabilities stubs
  if (typeof navigator !== 'undefined') {
    if (!navigator.mediaCapabilities) {
      try {
        Object.defineProperty(navigator, 'mediaCapabilities', {
          value: { decodingInfo: function() { return Promise.resolve({ supported: false, smooth: false, powerEfficient: false }); } },
          configurable: true
        });
      } catch (_) {}
    }
    if (!navigator.mediaSession) {
      try {
        Object.defineProperty(navigator, 'mediaSession', {
          value: { metadata: null, playbackState: 'none', setActionHandler: function(){}, setPositionState: function(){} },
          configurable: true
        });
      } catch (_) {}
    }
    if (typeof navigator.requestMediaKeySystemAccess !== 'function') {
      try {
        navigator.requestMediaKeySystemAccess = function() { return Promise.reject(new Error('NotSupportedError')); };
      } catch (_) {}
    }
    if (!navigator.permissions) {
      try {
        Object.defineProperty(navigator, 'permissions', {
          value: { query: function() { return Promise.resolve({ state: 'prompt', onchange: null, addEventListener: function(){}, removeEventListener: function(){} }); } },
          configurable: true
        });
      } catch (_) {}
    }
    if (!navigator.clipboard) {
      try {
        Object.defineProperty(navigator, 'clipboard', {
          value: { readText: function() { return Promise.resolve(''); }, writeText: function() { return Promise.resolve(); } },
          configurable: true
        });
      } catch (_) {}
    }
  }
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_polyfill_js_guards_and_balance() {
        assert!(MODERN_WEB_POLYFILL_JS.contains("HTMLVideoElement"));
        assert!(MODERN_WEB_POLYFILL_JS.contains("IntersectionObserver"));
        assert!(MODERN_WEB_POLYFILL_JS.contains("ResizeObserver"));
        assert!(MODERN_WEB_POLYFILL_JS.contains("adoptedStyleSheets"));
        assert!(MODERN_WEB_POLYFILL_JS.contains("document.fonts"));
        let opens = MODERN_WEB_POLYFILL_JS.matches('{').count();
        let closes = MODERN_WEB_POLYFILL_JS.matches('}').count();
        assert_eq!(opens, closes, "Polyfill braces must be balanced");
    }

}
