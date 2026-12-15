pub fn graphics_js() -> &'static str {
    r#"
function mixHash(a, b, c) {
  let h = (C.seedLo ^ Math.imul(a | 0, 0x9e3779b1)) >>> 0;
  h = (h ^ C.seedHi ^ Math.imul(b | 0, 0x85ebca6b)) >>> 0;
  h = (h ^ Math.imul(c | 0, 0xc2b2ae35)) >>> 0;
  h ^= h >>> 16;
  h = Math.imul(h, 0x7feb352d) >>> 0;
  h ^= h >>> 15;
  h = Math.imul(h, 0x846ca68b) >>> 0;
  h ^= h >>> 16;
  return h >>> 0;
}

function wrapWebGl(ctor) {
  if (!ctor || !ctor.prototype || typeof ctor.prototype.getParameter !== 'function') return;
  const origGetParameter = ctor.prototype.getParameter;
  defineMethod(ctor.prototype, 'getParameter', 'getParameter', function getParameter(pname) {
    if (pname === 37445) return C.webglVendor;
    if (pname === 37446) return C.webglRenderer;
    return origGetParameter.apply(this, arguments);
  });
}

if (typeof WebGLRenderingContext !== 'undefined') wrapWebGl(WebGLRenderingContext);
if (typeof WebGL2RenderingContext !== 'undefined') wrapWebGl(WebGL2RenderingContext);

if (C.canvasNoise) {
  const ctxProto = typeof CanvasRenderingContext2D !== 'undefined' ? CanvasRenderingContext2D.prototype : null;
  const origGetImageData = ctxProto && typeof ctxProto.getImageData === 'function'
    ? ctxProto.getImageData
    : null;

  function perturbImageData(imgData, sx, sy) {
    if (!imgData || !imgData.data) return imgData;
    const d = imgData.data;
    const w = imgData.width | 0;
    const h = imgData.height | 0;
    const ox = sx | 0;
    const oy = sy | 0;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const idx = (y * w + x) * 4;
        if (d[idx + 3] === 0 && d[idx] === 0 && d[idx + 1] === 0 && d[idx + 2] === 0) {
          continue;
        }
        const hv = mixHash(ox + x, oy + y, 1);
        if ((ox + x === 0 && oy + y === 0) || (hv & 3) === 0) {
          const ch = hv % 3;
          const cur = d[idx + ch];
          d[idx + ch] = cur < 128 ? cur + 1 : cur - 1;
        }
      }
    }
    return imgData;
  }

  if (origGetImageData) {
    defineMethod(ctxProto, 'getImageData', 'getImageData', function getImageData(sx, sy, sw, sh) {
      const imgData = origGetImageData.apply(this, arguments);
      return perturbImageData(imgData, sx, sy);
    });
  }

  function cloneAndPerturbCanvas(source) {
    if (!source || !source.width || !source.height) return null;
    if (typeof document === 'undefined' || typeof document.createElement !== 'function') return null;
    const clone = document.createElement('canvas');
    clone.width = source.width;
    clone.height = source.height;
    const cloneCtx = typeof clone.getContext === 'function' ? clone.getContext('2d') : null;
    if (!cloneCtx || typeof cloneCtx.drawImage !== 'function') return null;
    cloneCtx.drawImage(source, 0, 0);
    if (origGetImageData && typeof cloneCtx.putImageData === 'function') {
      const imgData = origGetImageData.call(cloneCtx, 0, 0, clone.width, clone.height);
      perturbImageData(imgData, 0, 0);
      cloneCtx.putImageData(imgData, 0, 0);
    }
    return clone;
  }

  const canvasProto = typeof HTMLCanvasElement !== 'undefined' ? HTMLCanvasElement.prototype : null;
  if (canvasProto && typeof canvasProto.toDataURL === 'function') {
    const origToDataURL = canvasProto.toDataURL;
    defineMethod(canvasProto, 'toDataURL', 'toDataURL', function toDataURL() {
      const clone = cloneAndPerturbCanvas(this);
      return origToDataURL.apply(clone || this, arguments);
    });
  }
  if (canvasProto && typeof canvasProto.toBlob === 'function') {
    const origToBlob = canvasProto.toBlob;
    defineMethod(canvasProto, 'toBlob', 'toBlob', function toBlob() {
      const clone = cloneAndPerturbCanvas(this);
      return origToBlob.apply(clone || this, arguments);
    });
  }
}

if (C.audioNoise) {
  if (typeof AudioBuffer !== 'undefined' && AudioBuffer.prototype && typeof AudioBuffer.prototype.getChannelData === 'function') {
    const origGetChannelData = AudioBuffer.prototype.getChannelData;
    const perturbedAudio = new WeakMap();
    defineMethod(AudioBuffer.prototype, 'getChannelData', 'getChannelData', function getChannelData(channel) {
      const arr = origGetChannelData.apply(this, arguments);
      if (!arr || !arr.length) return arr;
      let seen = perturbedAudio.get(this);
      if (!seen) {
        seen = new Set();
        perturbedAudio.set(this, seen);
      }
      const ch = channel | 0;
      if (seen.has(ch)) return arr;
      seen.add(ch);
      for (let i = 0; i < arr.length; i++) {
        const h = mixHash(ch, i, 7);
        const sign = (h & 1) ? 1 : -1;
        const delta = sign * (1e-7 + ((h >>> 1) & 0xff) * 1e-9);
        arr[i] = arr[i] + delta;
      }
      return arr;
    });
  }

  if (typeof AnalyserNode !== 'undefined' && AnalyserNode.prototype && typeof AnalyserNode.prototype.getFloatFrequencyData === 'function') {
    const origGetFloatFreq = AnalyserNode.prototype.getFloatFrequencyData;
    defineMethod(AnalyserNode.prototype, 'getFloatFrequencyData', 'getFloatFrequencyData', function getFloatFrequencyData(array) {
      const res = origGetFloatFreq.apply(this, arguments);
      if (array && array.length) {
        for (let i = 0; i < array.length; i++) {
          const h = mixHash(array.length, i, 13);
          const sign = (h & 1) ? 1 : -1;
          const delta = sign * (1e-7 + ((h >>> 1) & 0xff) * 1e-9);
          array[i] = array[i] + delta;
        }
      }
      return res;
    });
  }
}
"#
}
