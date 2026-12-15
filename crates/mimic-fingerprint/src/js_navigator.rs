pub fn navigator_js() -> &'static str {
    r#"
const nav = typeof navigator !== 'undefined' ? navigator : null;
const navProto = typeof Navigator !== 'undefined' && Navigator.prototype
  ? Navigator.prototype
  : (typeof WorkerNavigator !== 'undefined' && WorkerNavigator.prototype ? WorkerNavigator.prototype : null);

function setNavProp(prop, getter) {
  const fn = markNative(getter, 'get ' + prop);
  if (navProto) {
    try {
      Object.defineProperty(navProto, prop, { get: fn, set: undefined, enumerable: true, configurable: true });
    } catch (_) {}
    if (nav && Object.prototype.hasOwnProperty.call(nav, prop)) {
      try { delete nav[prop]; } catch (_) {
        try {
          Object.defineProperty(nav, prop, { get: fn, set: undefined, enumerable: true, configurable: true });
        } catch (_) {}
      }
    }
  } else if (nav) {
    try {
      Object.defineProperty(nav, prop, { get: fn, set: undefined, enumerable: true, configurable: true });
    } catch (_) {}
  }
}

function removeNavProp(prop) {
  if (navProto && (prop in navProto)) {
    try { delete navProto[prop]; } catch (_) {}
  }
  if (nav && Object.prototype.hasOwnProperty.call(nav, prop)) {
    try { delete nav[prop]; } catch (_) {}
  }
  if (nav && (prop in nav)) {
    setNavProp(prop, function() { return undefined; });
  }
}

if (nav) {
  const langs = Object.freeze(C.languages.slice());
  setNavProp('userAgent', function userAgent() { return C.userAgent; });
  setNavProp('appVersion', function appVersion() { return C.appVersion; });
  setNavProp('platform', function platform() { return C.platform; });
  setNavProp('vendor', function vendor() { return C.vendor; });
  setNavProp('productSub', function productSub() { return C.productSub; });
  setNavProp('language', function language() { return C.locale; });
  setNavProp('languages', function languages() { return langs; });
  setNavProp('hardwareConcurrency', function hardwareConcurrency() { return C.hardwareConcurrency; });
  setNavProp('maxTouchPoints', function maxTouchPoints() { return C.maxTouchPoints; });
  setNavProp('webdriver', function webdriver() { return false; });

  if (C.oscpu !== null) {
    setNavProp('oscpu', function oscpu() { return C.oscpu; });
  } else {
    removeNavProp('oscpu');
  }

  if (C.deviceMemory !== null) {
    setNavProp('deviceMemory', function deviceMemory() { return C.deviceMemory; });
  } else {
    removeNavProp('deviceMemory');
  }

  if (C.uaData) {
    const brands = Object.freeze(C.uaData.brands.map(function(b) {
      return Object.freeze({ brand: b.brand, version: b.version });
    }));
    const fullVersionList = Object.freeze(C.uaData.fullVersionList.map(function(b) {
      return Object.freeze({ brand: b.brand, version: b.version });
    }));
    const uaDataObj = {
      get brands() { return brands; },
      get mobile() { return false; },
      get platform() { return C.uaData.platform; },
      getHighEntropyValues: markNative(function getHighEntropyValues(hints) {
        const out = { brands: brands, mobile: false, platform: C.uaData.platform };
        if (Array.isArray(hints)) {
          for (let i = 0; i < hints.length; i++) {
            const k = hints[i];
            if (k === 'architecture') out.architecture = C.uaData.architecture;
            else if (k === 'bitness') out.bitness = '64';
            else if (k === 'fullVersionList') out.fullVersionList = fullVersionList;
            else if (k === 'model') out.model = '';
            else if (k === 'platformVersion') out.platformVersion = C.uaData.platformVersion;
            else if (k === 'uaFullVersion') out.uaFullVersion = C.uaData.uaFullVersion;
            else if (k === 'wow64') out.wow64 = false;
          }
        }
        return Promise.resolve(out);
      }, 'getHighEntropyValues'),
      toJSON: markNative(function toJSON() {
        return { brands: brands, mobile: false, platform: C.uaData.platform };
      }, 'toJSON')
    };
    setNavProp('userAgentData', function userAgentData() { return uaDataObj; });
  } else {
    removeNavProp('userAgentData');
  }

  if (!C.hasConnection) {
    removeNavProp('connection');
  }
}

if (C.hasWindowChrome && typeof window !== 'undefined') {
  if (typeof window.chrome !== 'object' || window.chrome === null) {
    try {
      Object.defineProperty(window, 'chrome', {
        value: {},
        writable: true,
        enumerable: true,
        configurable: true
      });
    } catch (_) {}
  }
  if (typeof window.chrome === 'object' && window.chrome !== null) {
    if (typeof window.chrome.app !== 'object' || window.chrome.app === null) {
      try {
        window.chrome.app = {
          isInstalled: false,
          InstallState: { DISABLED: 'disabled', INSTALLED: 'installed', NOT_INSTALLED: 'not_installed' },
          RunningState: { CANNOT_RUN: 'cannot_run', READY_TO_RUN: 'ready_to_run', RUNNING: 'running' }
        };
      } catch (_) {}
    }
    if (typeof window.chrome.csi !== 'function') {
      defineMethod(window.chrome, 'csi', 'csi', function csi() { return {}; });
    }
    if (typeof window.chrome.loadTimes !== 'function') {
      defineMethod(window.chrome, 'loadTimes', 'loadTimes', function loadTimes() { return {}; });
    }
  }
} else if (!C.hasWindowChrome && typeof globalThis !== 'undefined') {
  if ('chrome' in globalThis) {
    try { delete globalThis.chrome; } catch (_) {}
  }
  if ('chrome' in globalThis) {
    try {
      Object.defineProperty(globalThis, 'chrome', {
        get: markNative(function chrome() { return undefined; }, 'get chrome'),
        set: undefined,
        enumerable: false,
        configurable: true
      });
    } catch (_) {}
  }
}

const scr = typeof screen !== 'undefined' ? screen : null;
const scrProto = typeof Screen !== 'undefined' && Screen.prototype ? Screen.prototype : null;

function setScreenProp(prop, getter) {
  const fn = markNative(getter, 'get ' + prop);
  if (scrProto) {
    try {
      Object.defineProperty(scrProto, prop, { get: fn, set: undefined, enumerable: true, configurable: true });
    } catch (_) {}
    if (scr && Object.prototype.hasOwnProperty.call(scr, prop)) {
      try { delete scr[prop]; } catch (_) {
        try {
          Object.defineProperty(scr, prop, { get: fn, set: undefined, enumerable: true, configurable: true });
        } catch (_) {}
      }
    }
  } else if (scr) {
    try {
      Object.defineProperty(scr, prop, { get: fn, set: undefined, enumerable: true, configurable: true });
    } catch (_) {}
  }
}

if (scr) {
  setScreenProp('width', function width() { return C.screen.width; });
  setScreenProp('height', function height() { return C.screen.height; });
  setScreenProp('availWidth', function availWidth() { return C.screen.availWidth; });
  setScreenProp('availHeight', function availHeight() { return C.screen.availHeight; });
  setScreenProp('colorDepth', function colorDepth() { return C.screen.colorDepth; });
  setScreenProp('pixelDepth', function pixelDepth() { return C.screen.colorDepth; });
}

if (typeof globalThis !== 'undefined' && (typeof window !== 'undefined' || typeof globalThis.devicePixelRatio !== 'undefined')) {
  try {
    Object.defineProperty(globalThis, 'devicePixelRatio', {
      get: markNative(function devicePixelRatio() { return C.screen.pixelRatio; }, 'get devicePixelRatio'),
      set: undefined,
      enumerable: true,
      configurable: true
    });
  } catch (_) {}
}
"#
}
