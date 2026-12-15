pub fn rtc_worker_js() -> &'static str {
    r#"
if (C.webrtcMode === 'disabled') {
  const blockRtc = markNative(function RTCPeerConnection() {
    if (typeof DOMException === 'function') {
      throw new DOMException('WebRTC is disabled', 'NotAllowedError');
    }
    throw new Error('WebRTC is disabled');
  }, 'RTCPeerConnection');
  if ('RTCPeerConnection' in globalThis) {
    Object.defineProperty(globalThis, 'RTCPeerConnection', {
      value: blockRtc, writable: true, enumerable: false, configurable: true
    });
  }
  if ('webkitRTCPeerConnection' in globalThis) {
    Object.defineProperty(globalThis, 'webkitRTCPeerConnection', {
      value: blockRtc, writable: true, enumerable: false, configurable: true
    });
  }
  if (typeof navigator !== 'undefined' && navigator.mediaDevices) {
    defineMethod(navigator.mediaDevices, 'enumerateDevices', 'enumerateDevices', function enumerateDevices() {
      return Promise.resolve([]);
    });
  }
} else {
  function isPrivateOrLocalAddr(addr) {
    if (!addr) return false;
    const low = addr.toLowerCase();
    if (low.endsWith('.local') || low === 'localhost') return true;
    const m4 = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(low);
    if (m4) {
      const a = +m4[1], b = +m4[2];
      if (a === 10 || a === 127 || a === 0) return true;
      if (a === 192 && b === 168) return true;
      if (a === 169 && b === 254) return true;
      if (a === 172 && b >= 16 && b <= 31) return true;
      if (a === 100 && b >= 64 && b <= 127) return true;
      return false;
    }
    const clean6 = low.replace(/^\[|\]$/g, '');
    return clean6 === '::1' || clean6 === '::' || clean6.startsWith('fe80:') ||
      clean6.startsWith('fc') || clean6.startsWith('fd');
  }

  function isAllowedCandidate(candStr) {
    if (!candStr || typeof candStr !== 'string') return true;
    const trimmed = candStr.trim().replace(/^a=/, '');
    if (!trimmed.startsWith('candidate:')) return true;
    const parts = trimmed.split(/\s+/);
    const addr = parts[4] || '';
    const typIdx = parts.indexOf('typ');
    const typ = typIdx !== -1 ? (parts[typIdx + 1] || '') : '';
    const priv = isPrivateOrLocalAddr(addr);
    if (C.webrtcMode === 'proxy_only') {
      return typ !== 'host' && !priv;
    }
    return !(typ === 'host' && priv);
  }

  function filterSdp(sdp) {
    if (!sdp || typeof sdp !== 'string') return sdp;
    return sdp.split('\n').filter(function(line) {
      const t = line.trim();
      return !t.startsWith('a=candidate:') || isAllowedCandidate(t);
    }).join('\n');
  }

  function wrapDesc(desc) {
    if (!desc || !desc.sdp) return desc;
    return { type: desc.type, sdp: filterSdp(desc.sdp) };
  }

  function wrapRtc(name) {
    const OrigRtc = globalThis[name];
    if (typeof OrigRtc !== 'function') return;
    const proto = OrigRtc.prototype;
    if (proto) {
      const origAddEv = proto.addEventListener;
      const origRemoveEv = proto.removeEventListener;
      const iceListeners = new WeakMap();
      function listenerBucket(pc, opts) {
        let perPc = iceListeners.get(pc);
        if (!perPc) {
          perPc = { bubble: new Map(), capture: new Map() };
          iceListeners.set(pc, perPc);
        }
        const capture = typeof opts === 'boolean' ? opts : Boolean(opts && opts.capture);
        return capture ? perPc.capture : perPc.bubble;
      }
      if (typeof origAddEv === 'function') {
        defineMethod(proto, 'addEventListener', 'addEventListener', function addEventListener(type, listener, opts) {
          if (type === 'icecandidate' && typeof listener === 'function') {
            const bucket = listenerBucket(this, opts);
            let wrappedListener = bucket.get(listener);
            if (!wrappedListener) {
              wrappedListener = function(ev) {
                if (ev && ev.candidate && ev.candidate.candidate && !isAllowedCandidate(ev.candidate.candidate)) {
                  return;
                }
                return listener.call(this, ev);
              };
              bucket.set(listener, wrappedListener);
            }
            return origAddEv.call(this, type, wrappedListener, opts);
          }
          return origAddEv.apply(this, arguments);
        });
      }
      if (typeof origRemoveEv === 'function') {
        defineMethod(proto, 'removeEventListener', 'removeEventListener', function removeEventListener(type, listener, opts) {
          if (type === 'icecandidate' && typeof listener === 'function') {
            const perPc = iceListeners.get(this);
            if (perPc) {
              const capture = typeof opts === 'boolean' ? opts : Boolean(opts && opts.capture);
              const bucket = capture ? perPc.capture : perPc.bubble;
              const wrappedListener = bucket.get(listener);
              if (wrappedListener) {
                bucket.delete(listener);
                return origRemoveEv.call(this, type, wrappedListener, opts);
              }
            }
          }
          return origRemoveEv.apply(this, arguments);
        });
      }
      ['createOffer', 'createAnswer'].forEach(function(m) {
        if (typeof proto[m] === 'function') {
          const origM = proto[m];
          defineMethod(proto, m, m, function() {
            return origM.apply(this, arguments).then(wrapDesc);
          });
        }
      });
      ['localDescription', 'currentLocalDescription', 'pendingLocalDescription'].forEach(function(prop) {
        const desc = Object.getOwnPropertyDescriptor(proto, prop);
        if (desc && typeof desc.get === 'function') {
          Object.defineProperty(proto, prop, {
            get: markNative(function() { return wrapDesc(desc.get.call(this)); }, 'get ' + prop),
            enumerable: desc.enumerable,
            configurable: true
          });
        }
      });
    }
    const WrappedRtc = markNative(function() {
      const pc = arguments.length ? new OrigRtc(arguments[0], arguments[1]) : new OrigRtc();
      let userHandler = null;
      try {
        Object.defineProperty(pc, 'onicecandidate', {
          get: function() { return userHandler; },
          set: function(fn) { userHandler = typeof fn === 'function' ? fn : null; },
          configurable: true
        });
        pc.addEventListener('icecandidate', function(ev) {
          if (userHandler) userHandler.call(pc, ev);
        });
      } catch (_) {}
      return pc;
    }, name);
    WrappedRtc.prototype = OrigRtc.prototype;
    Object.defineProperty(globalThis, name, {
      value: WrappedRtc, writable: true, enumerable: false, configurable: true
    });
  }

  wrapRtc('RTCPeerConnection');
  wrapRtc('webkitRTCPeerConnection');
}

if (typeof Worker === 'function') {
  const OrigWorker = Worker;
  const blobMap = new Map();
  const MAX_BLOBS = 256;
  const origCreateObjectURL = typeof URL !== 'undefined' && typeof URL.createObjectURL === 'function'
    ? URL.createObjectURL
    : null;
  const origRevokeObjectURL = typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function'
    ? URL.revokeObjectURL
    : null;

  if (origCreateObjectURL) {
    defineMethod(URL, 'createObjectURL', 'createObjectURL', function createObjectURL(obj) {
      const url = origCreateObjectURL.apply(this, arguments);
      if (typeof Blob !== 'undefined' && obj instanceof Blob) {
        if (blobMap.size >= MAX_BLOBS) {
          const oldest = blobMap.keys().next().value;
          blobMap.delete(oldest);
        }
        blobMap.set(url, obj);
      }
      return url;
    });
  }
  if (origRevokeObjectURL) {
    defineMethod(URL, 'revokeObjectURL', 'revokeObjectURL', function revokeObjectURL(url) {
      blobMap.delete(url);
      return origRevokeObjectURL.apply(this, arguments);
    });
  }

  const preamble = '(' + rawFnToString.call(__mimicApply) + ')(' + JSON.stringify(C) + ');\n';

  function rewriteWorkerUrl(urlStr, options) {
    if (typeof Blob === 'undefined' || !origCreateObjectURL) return urlStr;
    if (urlStr.startsWith('blob:')) {
      const origBlob = blobMap.get(urlStr);
      if (origBlob) {
        return origCreateObjectURL.call(URL, new Blob([preamble, '\n', origBlob], {
          type: origBlob.type || 'application/javascript'
        }));
      }
      if (!options || options.type !== 'module') {
        const shim = preamble + '\nimportScripts(' + JSON.stringify(urlStr) + ');\n';
        return origCreateObjectURL.call(URL, new Blob([shim], { type: 'application/javascript' }));
      }
    } else if (urlStr.startsWith('data:')) {
      const comma = urlStr.indexOf(',');
      if (comma !== -1) {
        const meta = urlStr.slice(5, comma);
        const body = urlStr.slice(comma + 1);
        const code = /;base64/i.test(meta) ? atob(body) : decodeURIComponent(body);
        return origCreateObjectURL.call(URL, new Blob([preamble, '\n', code], {
          type: 'application/javascript'
        }));
      }
    }
    return urlStr;
  }

  const WrappedWorker = markNative(function Worker(scriptURL, options) {
    if (!(this instanceof WrappedWorker)) {
      throw new TypeError("Failed to construct 'Worker': Please use the 'new' operator");
    }
    const urlStr = scriptURL && typeof scriptURL === 'object' && typeof scriptURL.href === 'string'
      ? scriptURL.href
      : String(scriptURL);
    const nextUrl = rewriteWorkerUrl(urlStr, options);
    return arguments.length > 1 ? new OrigWorker(nextUrl, options) : new OrigWorker(nextUrl);
  }, 'Worker');
  WrappedWorker.prototype = OrigWorker.prototype;
  Object.defineProperty(globalThis, 'Worker', {
    value: WrappedWorker, writable: true, enumerable: false, configurable: true
  });
}
"#
}
