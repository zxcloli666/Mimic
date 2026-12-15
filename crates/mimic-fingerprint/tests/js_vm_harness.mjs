import fs from 'node:fs';
import vm from 'node:vm';
import assert from 'node:assert/strict';

const [chromePath, safariPath, ffPath, altChromePath] = process.argv.slice(2);

function makeEnv() {
  function Navigator() {}
  Navigator.prototype.userAgent = 'RealChrome/999';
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
      _buf: buf,
      _w: w,
      _h: h,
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
  CanvasRenderingContext2D.prototype.getImageData = function(sx, sy, sw, sh) {
    return this.getImageData(sx, sy, sw, sh);
  };
  function HTMLCanvasElement() {}
  HTMLCanvasElement.prototype.toDataURL = function() {
    return Array.from(this._ctx._buf.slice(0, 12)).join(',');
  };
  HTMLCanvasElement.prototype.toBlob = function(cb) {
    cb(Array.from(this._ctx._buf.slice(0, 12)).join(','));
  };

  function AudioBuffer(arr) { this._ch = arr; }
  AudioBuffer.prototype.getChannelData = function() { return this._ch; };
  function AnalyserNode() {}
  AnalyserNode.prototype.getFloatFrequencyData = function(arr) {
    for (let i = 0; i < arr.length; i++) arr[i] = -0.5;
  };

  class MockRtc {
    constructor() { this._listeners = {}; }
    addEventListener(type, fn) { (this._listeners[type] ||= []).push(fn); }
    removeEventListener(type, fn) {
      const list = this._listeners[type];
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx !== -1) list.splice(idx, 1);
    }
    emitIce(candidate) {
      for (const fn of (this._listeners.icecandidate || []).slice()) fn({ candidate });
    }
    async createOffer() {
      return {
        type: 'offer',
        sdp: [
          'v=0',
          'a=candidate:1 1 udp 2122260223 192.168.1.10 5000 typ host',
          'a=candidate:2 1 udp 2122260223 abc.local 5001 typ host',
          'a=candidate:3 1 udp 1686052607 203.0.113.5 5002 typ srflx',
          'a=candidate:4 1 udp 41885439 198.51.100.2 5003 typ relay'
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
    createObjectURL(b) { const u = `blob:https://example.test/${++seq}`; blobStore.set(u, b); return u; },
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

const cEnv = makeEnv();
vm.runInContext(fs.readFileSync(chromePath, 'utf8'), cEnv);
assert.equal(cEnv.navigator.productSub, '20030107');
assert.equal(cEnv.navigator.webdriver, false);
assert.equal(typeof cEnv.chrome, 'object');
assert.equal(typeof cEnv.chrome.csi, 'function');
assert.equal(typeof cEnv.chrome.loadTimes, 'function');
assert.equal(typeof cEnv.chrome.app, 'object');
assert.equal(vm.runInContext('window.chrome.csi.toString()', cEnv), 'function csi() { [native code] }');

const noChromeEnv = makeEnv();
delete noChromeEnv.chrome;
vm.runInContext(fs.readFileSync(chromePath, 'utf8'), noChromeEnv);
assert.equal(typeof noChromeEnv.chrome, 'object');
assert.equal(typeof noChromeEnv.chrome.csi, 'function');
assert.equal(cEnv.navigator.language, 'ru-RU');
assert.deepEqual(Array.from(cEnv.navigator.languages), ['ru-RU', 'ru', 'en-US']);
assert.equal(cEnv.navigator.deviceMemory, 8);
assert.equal('oscpu' in cEnv.navigator, false);
assert.equal(cEnv.navigator.userAgentData.platform, 'Windows');
assert.equal(cEnv.screen.colorDepth, 24);
assert.equal(cEnv.screen.pixelDepth, 24);
assert.equal(cEnv.devicePixelRatio, 1);
assert.ok(cEnv.WebGLRenderingContext.prototype.getParameter(37445).includes('Google Inc.'));
assert.ok(cEnv.WebGL2RenderingContext.prototype.getParameter(37446).includes('ANGLE'));

const hev = await cEnv.navigator.userAgentData.getHighEntropyValues(['architecture', 'platformVersion']);
assert.equal(hev.architecture, 'x86');
assert.equal(hev.platformVersion, '15.0.0');
assert.equal(vm.runInContext('Function.prototype.toString.toString()', cEnv), 'function toString() { [native code] }');
assert.equal(
  vm.runInContext("Function.prototype.toString.call(Object.getOwnPropertyDescriptor(Navigator.prototype, 'userAgent').get)", cEnv),
  'function get userAgent() { [native code] }'
);

assert.equal(vm.runInContext('new Intl.DateTimeFormat().resolvedOptions().timeZone', cEnv), 'America/New_York');
assert.equal(vm.runInContext('Intl.DateTimeFormat().resolvedOptions().locale', cEnv), 'ru-RU');
assert.equal(vm.runInContext('new Intl.DateTimeFormat().constructor === Intl.DateTimeFormat', cEnv), true);
assert.equal(vm.runInContext('new Intl.DateTimeFormat() instanceof Intl.DateTimeFormat', cEnv), true);
assert.equal(vm.runInContext('Intl.DateTimeFormat().constructor === Intl.DateTimeFormat', cEnv), true);
assert.ok(vm.runInContext("new Intl.DateTimeFormat('en-US').format(new Date('2024-01-15T12:00:00Z')).length > 0", cEnv));
assert.equal(vm.runInContext("new Date('2024-01-15T12:00:00Z').getTimezoneOffset()", cEnv), 300);
assert.equal(vm.runInContext("new Date('2024-07-15T12:00:00Z').getTimezoneOffset()", cEnv), 240);
assert.ok(vm.runInContext('Number.isNaN(new Date(NaN).getTimezoneOffset())', cEnv));
assert.ok(vm.runInContext("new Date('2024-01-15T12:00:00Z').toString()", cEnv).includes('GMT-0500'));
assert.ok(vm.runInContext("new Date('2024-01-15T12:00:00Z').toTimeString()", cEnv).startsWith('07:00:00 GMT-0500'));
assert.ok(vm.runInContext("new Date('2024-01-15T12:00:00Z').toLocaleString()", cEnv).includes('2024'));
assert.ok(vm.runInContext("new Date('2024-01-15T12:00:00Z').toLocaleTimeString()", cEnv).includes('7:00:00'));

const liveCanvas = cEnv.createCanvas(4, 4);
const beforeLive = Array.from(liveCanvas._ctx._buf);
const g1 = cEnv.CanvasRenderingContext2D.prototype.getImageData.call(liveCanvas._ctx, 0, 0, 4, 4);
const g2 = cEnv.CanvasRenderingContext2D.prototype.getImageData.call(liveCanvas._ctx, 0, 0, 4, 4);
assert.deepEqual(Array.from(g1.data), Array.from(g2.data));
assert.notDeepEqual(Array.from(g1.data), beforeLive);
const urlOut = liveCanvas.toDataURL();
let blobOut = null;
liveCanvas.toBlob((b) => { blobOut = b; });
assert.equal(urlOut, blobOut);
assert.deepEqual(Array.from(liveCanvas._ctx._buf), beforeLive);

const altEnv = makeEnv();
vm.runInContext(fs.readFileSync(altChromePath, 'utf8'), altEnv);
assert.notEqual(altEnv.createCanvas(4, 4).toDataURL(), urlOut);

const ab = new cEnv.AudioBuffer(new Float32Array([0.5, -0.5, 0.25, 0.0]));
const ch1 = Array.from(ab.getChannelData(0));
const ch2 = Array.from(ab.getChannelData(0));
assert.deepEqual(ch1, ch2);
assert.ok(Math.abs(ch1[0] - 0.5) <= 5e-7 && ch1[0] !== 0.5);

const analyser = new cEnv.AnalyserNode();
const freq = new Float32Array(4);
analyser.getFloatFrequencyData(freq);
assert.ok(Math.abs(freq[0] - (-0.5)) <= 5e-7 && freq[0] !== -0.5);

const pc = new cEnv.RTCPeerConnection();
const seenIce = [];
const iceListener = (e) => seenIce.push(e.candidate.candidate);
pc.addEventListener('icecandidate', iceListener);
pc.emitIce({ candidate: 'candidate:1 1 udp 1 192.168.1.5 5000 typ host' });
pc.emitIce({ candidate: 'candidate:2 1 udp 1 203.0.113.10 5000 typ relay' });
assert.equal(seenIce.length, 1);
assert.ok(seenIce[0].includes('typ relay'));
pc.removeEventListener('icecandidate', iceListener);
pc.emitIce({ candidate: 'candidate:3 1 udp 1 203.0.113.11 5000 typ relay' });
assert.equal(seenIce.length, 1);
const offer = await pc.createOffer();
assert.ok(!offer.sdp.includes('192.168.1.10'));
assert.ok(!offer.sdp.includes('abc.local'));
assert.ok(offer.sdp.includes('typ relay'));

const rawBlob = new cEnv.Blob(['self.postMessage(navigator.userAgent);'], { type: 'application/javascript' });
const w = new cEnv.Worker(cEnv.URL.createObjectURL(rawBlob));
const wCode = cEnv.blobStore.get(w.url).textSync();
assert.ok(wCode.includes('__mimicApply'));
assert.ok(wCode.includes('self.postMessage(navigator.userAgent)'));
const wEnv = makeEnv();
vm.runInContext(wCode.replace('self.postMessage(navigator.userAgent);', ''), wEnv);
assert.equal(wEnv.navigator.userAgent, cEnv.navigator.userAgent);

const dataW = new cEnv.Worker('data:text/javascript,const%20x%20%3D%201%3B');
assert.ok(cEnv.blobStore.get(dataW.url).textSync().includes('const x = 1;'));

const sEnv = makeEnv();
vm.runInContext(fs.readFileSync(safariPath, 'utf8'), sEnv);
assert.equal('chrome' in sEnv, false);
assert.equal(sEnv.chrome, undefined);
assert.equal(sEnv.navigator.webdriver, false);
assert.equal('userAgentData' in sEnv.navigator, false);
assert.equal('connection' in sEnv.navigator, false);
assert.equal('deviceMemory' in sEnv.navigator, false);
assert.equal('oscpu' in sEnv.navigator, false);
assert.equal(sEnv.navigator.productSub, '20030107');
assert.equal(sEnv.devicePixelRatio, 2);
assert.equal(vm.runInContext("new Date('2024-01-15T12:00:00Z').getTimezoneOffset()", sEnv), -180);
assert.throws(() => new sEnv.RTCPeerConnection());
assert.deepEqual(Array.from(await sEnv.navigator.mediaDevices.enumerateDevices()), []);

const fEnv = makeEnv();
vm.runInContext(fs.readFileSync(ffPath, 'utf8'), fEnv);
assert.equal(fEnv.navigator.productSub, '20100101');
assert.equal(fEnv.navigator.oscpu, 'Linux x86_64');
assert.equal('chrome' in fEnv, false);
assert.equal(fEnv.chrome, undefined);
assert.equal(fEnv.navigator.webdriver, false);
assert.equal('userAgentData' in fEnv.navigator, false);
assert.equal(vm.runInContext("new Date('2024-01-15T12:00:00Z').getTimezoneOffset()", fEnv), -330);
const fOffer = await new fEnv.RTCPeerConnection().createOffer();
assert.ok(!fOffer.sdp.includes('192.168.1.10'));
assert.ok(!fOffer.sdp.includes('abc.local'));
assert.ok(fOffer.sdp.includes('typ srflx'));
assert.ok(fOffer.sdp.includes('typ relay'));
