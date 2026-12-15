import fs from 'node:fs';
import vm from 'node:vm';
import assert from 'node:assert/strict';

const cases = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));

function makeEnv() {
  function Navigator() {}
  Navigator.prototype.userAgent = 'Real/1.0';
  Navigator.prototype.userAgentData = { brands: [] };
  Navigator.prototype.connection = { rtt: 50 };
  Navigator.prototype.deviceMemory = 4;
  Navigator.prototype.oscpu = 'RealOscpu';
  const nav = Object.create(Navigator.prototype);
  nav.mediaDevices = { enumerateDevices: async () => [{ kind: 'audioinput', deviceId: 'leak' }] };

  function Screen() {}
  const scr = Object.create(Screen.prototype);

  function WebGLRenderingContext() {}
  WebGLRenderingContext.prototype.getParameter = (p) => `orig-${p}`;
  function WebGL2RenderingContext() {}
  WebGL2RenderingContext.prototype.getParameter = (p) => `orig2-${p}`;

  function createCanvas(w = 4, h = 4) {
    const buf = new Uint8ClampedArray(w * h * 4);
    for (let i = 0; i < buf.length; i += 4) {
      buf[i] = 100; buf[i + 1] = 150; buf[i + 2] = 200; buf[i + 3] = 255;
    }
    const ctx = {
      _buf: buf, _w: w, _h: h,
      drawImage(src) { buf.set(src._ctx._buf); },
      getImageData(sx, sy, sw, sh) {
        const out = new Uint8ClampedArray(sw * sh * 4);
        for (let y = 0; y < sh; y++) {
          for (let x = 0; x < sw; x++) {
            const si = ((sy + y) * w + (sx + x)) * 4;
            const di = (y * sw + x) * 4;
            out[di] = buf[si]; out[di + 1] = buf[si + 1];
            out[di + 2] = buf[si + 2]; out[di + 3] = buf[si + 3];
          }
        }
        return { width: sw, height: sh, data: out };
      },
      putImageData(img) { buf.set(img.data); }
    };
    const canvas = { width: w, height: h, _ctx: ctx, getContext: () => ctx };
    Object.setPrototypeOf(ctx, CanvasRenderingContext2D.prototype);
    Object.setPrototypeOf(canvas, HTMLCanvasElement.prototype);
    return canvas;
  }

  function CanvasRenderingContext2D() {}
  CanvasRenderingContext2D.prototype.getImageData = function (sx, sy, sw, sh) {
    return this.getImageData(sx, sy, sw, sh);
  };
  function HTMLCanvasElement() {}
  HTMLCanvasElement.prototype.toDataURL = function () {
    return Array.from(this._ctx._buf.slice(0, 12)).join(',');
  };
  HTMLCanvasElement.prototype.toBlob = function (cb) {
    cb(Array.from(this._ctx._buf.slice(0, 12)).join(','));
  };

  function AudioBuffer(arr) { this._ch = arr; }
  AudioBuffer.prototype.getChannelData = function () { return this._ch; };
  function AnalyserNode() {}
  AnalyserNode.prototype.getFloatFrequencyData = function (arr) {
    for (let i = 0; i < arr.length; i++) arr[i] = -0.5;
  };

  class MockRtc {
    constructor() { this._listeners = {}; }
    addEventListener(type, fn) { (this._listeners[type] ||= []).push(fn); }
    removeEventListener(type, fn) {
      const list = this._listeners[type];
      if (list) this._listeners[type] = list.filter((f) => f !== fn);
    }
    emitIce(candidate) {
      for (const fn of (this._listeners.icecandidate || [])) fn({ candidate });
    }
    async createOffer() {
      return {
        type: 'offer',
        sdp: [
          'v=0',
          'a=candidate:1 1 udp 2122260223 192.168.1.10 5000 typ host',
          'a=candidate:2 1 udp 2122260223 abc.local 5001 typ host',
          'a=candidate:3 1 udp 1686052607 203.0.113.5 5002 typ srflx',
          'a=candidate:4 1 udp 41885439 198.51.100.2 5003 typ relay',
          'a=candidate:5 1 udp 2122260223 203.0.113.99 5004 typ host'
        ].join('\n')
      };
    }
    get localDescription() {
      return {
        type: 'offer',
        sdp: 'a=candidate:1 1 udp 1 10.0.0.5 5000 typ host\na=candidate:4 1 udp 1 198.51.100.2 5003 typ relay'
      };
    }
  }

  const blobStore = new Map();
  let seq = 0;
  class MockBlob {
    constructor(parts, opts = {}) { this.parts = parts; this.type = opts.type || ''; }
    textSync() {
      return this.parts.map((p) => (p instanceof MockBlob ? p.textSync() : String(p))).join('');
    }
  }
  const MockURL = {
    createObjectURL(b) { const u = `blob:https://bench.local/${++seq}`; blobStore.set(u, b); return u; },
    revokeObjectURL(u) { blobStore.delete(u); }
  };
  class MockWorker {
    constructor(u) { this.url = u; }
  }

  const ctx = {
    Navigator, navigator: nav, Screen, screen: scr,
    WebGLRenderingContext, WebGL2RenderingContext,
    CanvasRenderingContext2D, HTMLCanvasElement,
    AudioBuffer, AnalyserNode,
    RTCPeerConnection: MockRtc, webkitRTCPeerConnection: MockRtc,
    Blob: MockBlob, URL: MockURL, Worker: MockWorker,
    chrome: { runtime: {} },
    devicePixelRatio: 1,
    document: { createElement: () => createCanvas() },
    createCanvas, blobStore
  };
  ctx.window = ctx;
  ctx.globalThis = ctx;
  return vm.createContext(ctx);
}

const seenCanvasHashes = new Set();

for (const c of cases) {
  const env = makeEnv();
  const code = fs.readFileSync(c.scriptPath, 'utf8');
  vm.runInContext(code, env);

  assert.equal(env.navigator.userAgent, c.userAgent);
  assert.equal(env.navigator.platform, c.platform);
  assert.equal(env.navigator.vendor, c.vendor);
  assert.equal(env.navigator.productSub, c.productSub);
  assert.equal(env.navigator.webdriver, false);
  assert.equal(env.navigator.language, c.locale);
  assert.deepEqual(Array.from(env.navigator.languages), c.languages);

  if (c.oscpu === null) assert.equal('oscpu' in env.navigator, false);
  else assert.equal(env.navigator.oscpu, c.oscpu);

  if (c.deviceMemory === null) assert.equal('deviceMemory' in env.navigator, false);
  else assert.equal(env.navigator.deviceMemory, c.deviceMemory);

  if (c.hasConnection) assert.equal(typeof env.navigator.connection, 'object');
  else assert.equal('connection' in env.navigator, false);

  if (c.hasUaData) {
    assert.equal(env.navigator.userAgentData.platform, c.uaDataPlatform);
    const hev = await env.navigator.userAgentData.getHighEntropyValues(['platform', 'architecture']);
    assert.equal(hev.platform, c.uaDataPlatform);
  } else {
    assert.equal('userAgentData' in env.navigator, false);
  }

  assert.equal(env.screen.width, c.screen.width);
  assert.equal(env.screen.height, c.screen.height);
  assert.equal(env.screen.availWidth, c.screen.availWidth);
  assert.equal(env.screen.availHeight, c.screen.availHeight);
  assert.equal(env.screen.colorDepth, c.screen.colorDepth);
  assert.equal(env.screen.pixelDepth, c.screen.colorDepth);
  assert.equal(env.devicePixelRatio, c.screen.pixelRatio);

  assert.equal(env.WebGLRenderingContext.prototype.getParameter(37445), c.webglVendor);
  assert.equal(env.WebGL2RenderingContext.prototype.getParameter(37446), c.webglRenderer);

  assert.equal(vm.runInContext('new Intl.DateTimeFormat().resolvedOptions().timeZone', env), c.timezone);
  assert.equal(vm.runInContext('Intl.DateTimeFormat().resolvedOptions().locale', env), c.locale);
  assert.equal(vm.runInContext('new Intl.DateTimeFormat().constructor === Intl.DateTimeFormat', env), true);
  assert.equal(vm.runInContext('Intl.DateTimeFormat().constructor === Intl.DateTimeFormat', env), true);
  assert.equal(vm.runInContext("new Date('2024-01-15T12:00:00Z').getTimezoneOffset()", env), c.expectedOffsetJan);

  const canvas = env.createCanvas(4, 4);
  const before = Array.from(canvas._ctx._buf);
  const g1 = env.CanvasRenderingContext2D.prototype.getImageData.call(canvas._ctx, 0, 0, 4, 4);
  const g2 = env.CanvasRenderingContext2D.prototype.getImageData.call(canvas._ctx, 0, 0, 4, 4);
  assert.deepEqual(Array.from(g1.data), Array.from(g2.data));
  const dataUrl = canvas.toDataURL();
  let blobOut = null;
  canvas.toBlob((b) => { blobOut = b; });
  assert.equal(dataUrl, blobOut);
  assert.deepEqual(Array.from(canvas._ctx._buf), before);
  seenCanvasHashes.add(dataUrl);

  const ab = new env.AudioBuffer(new Float32Array([0.5, -0.5, 0.25, 0.0]));
  const ch1 = Array.from(ab.getChannelData(0));
  const ch2 = Array.from(ab.getChannelData(0));
  assert.deepEqual(ch1, ch2);
  assert.ok(Math.abs(ch1[0] - 0.5) <= 5e-7 && ch1[0] !== 0.5);

  const rawBlob = new env.Blob(['self.postMessage(1);'], { type: 'application/javascript' });
  const w = new env.Worker(env.URL.createObjectURL(rawBlob));
  const wCode = env.blobStore.get(w.url).textSync();
  const wEnv = makeEnv();
  vm.runInContext(wCode.replace('self.postMessage(1);', ''), wEnv);
  assert.equal(wEnv.navigator.userAgent, c.userAgent);

  if (c.webrtc === 'Disabled') {
    assert.throws(() => new env.RTCPeerConnection());
    assert.deepEqual(Array.from(await env.navigator.mediaDevices.enumerateDevices()), []);
  } else {
    const pc = new env.RTCPeerConnection();
    const seenIce = [];
    const onIce = (e) => seenIce.push(e.candidate.candidate);
    pc.addEventListener('icecandidate', onIce);
    pc.emitIce({ candidate: 'candidate:1 1 udp 1 192.168.1.5 5000 typ host' });
    pc.emitIce({ candidate: 'candidate:2 1 udp 1 203.0.113.10 5000 typ relay' });
    assert.equal(seenIce.length, 1);
    pc.removeEventListener('icecandidate', onIce);
    pc.emitIce({ candidate: 'candidate:3 1 udp 1 203.0.113.11 5000 typ relay' });
    assert.equal(seenIce.length, 1);
    const offer = await pc.createOffer();
    assert.ok(!offer.sdp.includes('192.168.1.10'));
    assert.ok(!offer.sdp.includes('abc.local'));
    assert.ok(offer.sdp.includes('typ relay'));
    assert.ok(offer.sdp.includes('typ srflx'));
    if (c.webrtc === 'PublicOnly') assert.ok(offer.sdp.includes('203.0.113.99'));
    else assert.ok(!offer.sdp.includes('203.0.113.99'));
  }
}

assert.ok(seenCanvasHashes.size >= 4, 'different profile seeds must yield distinct canvas outputs');
