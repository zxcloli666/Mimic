(() => {
  const USERNAME_TTL_MS = 5 * 60 * 1000;
  const PENDING_TTL_MS = 45 * 1000;
  const KEY_USERS = "mimic_vault_users";
  const KEY_PENDING = "mimic_vault_pending";

  const memUsers = new Map();
  const memPending = new Map();

  function hasSessionStorage() {
    return Boolean(typeof chrome !== "undefined" && chrome.storage && chrome.storage.session);
  }

  async function loadMap(storageKey, memMap) {
    if (hasSessionStorage()) {
      try {
        const raw = await chrome.storage.session.get(storageKey);
        const obj = raw && raw[storageKey];
        if (obj && typeof obj === "object") {
          memMap.clear();
          for (const [k, v] of Object.entries(obj)) {
            memMap.set(k, v);
          }
        }
      } catch (_) {}
    }
    return memMap;
  }

  async function saveMap(storageKey, memMap) {
    if (!hasSessionStorage()) return;
    try {
      const obj = {};
      for (const [k, v] of memMap.entries()) {
        obj[k] = v;
      }
      await chrome.storage.session.set({ [storageKey]: obj });
    } catch (_) {}
  }

  async function rememberUsername(origin, username) {
    if (!origin || !username) return;
    await loadMap(KEY_USERS, memUsers);
    const now = Date.now();
    for (const [k, v] of memUsers.entries()) {
      if (!v || now - v.ts > USERNAME_TTL_MS) memUsers.delete(k);
    }
    memUsers.set(origin, { username, ts: now });
    await saveMap(KEY_USERS, memUsers);
  }

  async function getRememberedUsername(origin) {
    if (!origin) return "";
    await loadMap(KEY_USERS, memUsers);
    const rec = memUsers.get(origin);
    if (!rec || Date.now() - rec.ts > USERNAME_TTL_MS) {
      memUsers.delete(origin);
      await saveMap(KEY_USERS, memUsers);
      return "";
    }
    return rec.username || "";
  }

  async function setPending(tabId, pending) {
    if (!Number.isInteger(tabId)) return;
    await loadMap(KEY_PENDING, memPending);
    const now = Date.now();
    for (const [k, v] of memPending.entries()) {
      if (!v || now - v.createdAt > PENDING_TTL_MS) memPending.delete(k);
    }
    memPending.set(String(tabId), pending);
    await saveMap(KEY_PENDING, memPending);
  }

  async function getPending(tabId) {
    if (!Number.isInteger(tabId)) return null;
    await loadMap(KEY_PENDING, memPending);
    const key = String(tabId);
    const rec = memPending.get(key);
    if (!rec || Date.now() - rec.createdAt > PENDING_TTL_MS) {
      if (rec) {
        memPending.delete(key);
        await saveMap(KEY_PENDING, memPending);
      }
      return null;
    }
    return rec;
  }

  async function clearPending(tabId) {
    if (!Number.isInteger(tabId)) return;
    await loadMap(KEY_PENDING, memPending);
    if (memPending.delete(String(tabId))) {
      await saveMap(KEY_PENDING, memPending);
    }
  }

  async function loadBridgeConfigFile() {
    if (
      typeof chrome === "undefined" ||
      !chrome.runtime ||
      typeof chrome.runtime.getURL !== "function"
    ) {
      return { baseUrl: "", token: "" };
    }
    try {
      const url = `${chrome.runtime.getURL("vault_bridge.json")}?t=${Date.now()}`;
      const res = await fetch(url, { cache: "no-store" });
      if (!res.ok) return { baseUrl: "", token: "" };
      const data = await res.json();
      return {
        baseUrl: typeof data.base_url === "string" ? data.base_url.trim().replace(/\/+$/, "") : "",
        token: typeof data.token === "string" ? data.token.trim() : "",
      };
    } catch (_) {
      return { baseUrl: "", token: "" };
    }
  }

  function createBridgeClient(initCfg) {
    let bridgeUrl = typeof initCfg.baseUrl === "string" ? initCfg.baseUrl.replace(/\/+$/, "") : "";
    let bridgeToken = typeof initCfg.token === "string" ? initCfg.token : "";
    let configLoaded = false;
    let reloadPromise = null;

    async function reloadConfig(force = false) {
      if (!force && configLoaded && bridgeUrl && bridgeToken) return true;
      if (reloadPromise) return reloadPromise;
      reloadPromise = (async () => {
        const next = await loadBridgeConfigFile();
        if (next.baseUrl || next.token) {
          bridgeUrl = next.baseUrl;
          bridgeToken = next.token;
        } else if (force) {
          bridgeUrl = "";
          bridgeToken = "";
        }
        configLoaded = true;
        return Boolean(bridgeUrl && bridgeToken);
      })().finally(() => {
        reloadPromise = null;
      });
      return reloadPromise;
    }

    function extractBridgeHost(rawUrl) {
      try {
        return new URL(rawUrl).host || "";
      } catch (_) {
        return "";
      }
    }

    async function doFetch(path, method, body) {
      if (!bridgeUrl || !bridgeToken) {
        return {
          ok: false,
          networkError: true,
          error: "bridge_unreachable",
          reason: "missing_config",
          bridgeHost: "",
        };
      }
      const bridgeHost = extractBridgeHost(bridgeUrl);
      const headers = { "X-Mimic-Vault-Token": bridgeToken };
      const controller = typeof AbortController === "function" ? new AbortController() : null;
      const timer = controller ? setTimeout(() => controller.abort(), 5000) : null;
      const init = { method, headers, cache: "no-store" };
      if (controller) init.signal = controller.signal;
      if (body !== undefined) {
        headers["Content-Type"] = "application/json";
        init.body = JSON.stringify(body);
      }
      let res;
      try {
        res = await fetch(`${bridgeUrl}${path}`, init);
      } catch (_) {
        return {
          ok: false,
          networkError: true,
          error: "bridge_unreachable",
          reason: "network_error",
          bridgeHost,
        };
      } finally {
        if (timer) clearTimeout(timer);
      }
      let data = {};
      try {
        data = await res.json();
      } catch (_) {
        data = {};
      }
      if (!res.ok) {
        return {
          ok: false,
          status: res.status,
          error: data.error || "bridge_error",
          bridgeHost,
          ...data,
        };
      }
      return { ok: true, ...data };
    }

    async function request(path, method, body, allowRetry = true) {
      if (!configLoaded || !bridgeUrl || !bridgeToken) {
        await reloadConfig(true);
      }
      let res = await doFetch(path, method, body);
      if (allowRetry && !res.ok && (res.networkError || res.status === 401)) {
        if (await reloadConfig(true)) {
          res = await doFetch(path, method, body);
        }
      }
      if (!res.ok && (res.networkError || res.status === 401)) {
        return {
          ok: false,
          status: res.status || 0,
          error: "bridge_unreachable",
          unreachable: true,
          reason: res.status === 401 ? "unauthorized" : res.reason || "network_error",
          bridgeHost: res.bridgeHost || extractBridgeHost(bridgeUrl),
        };
      }
      return res;
    }

    return { reloadConfig, request };
  }

  globalThis.__mimicVaultStore = {
    rememberUsername,
    getRememberedUsername,
    setPending,
    getPending,
    clearPending,
    loadBridgeConfigFile,
    createBridgeClient,
  };
})();
