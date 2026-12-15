if (typeof importScripts === "function") {
  importScripts("vault_bg_store.js");
}

if (typeof self !== "undefined" && typeof self.addEventListener === "function") {
  self.addEventListener("install", () => {
    if (typeof self.skipWaiting === "function") self.skipWaiting();
  });
  self.addEventListener("activate", (event) => {
    if (self.clients && typeof self.clients.claim === "function") {
      event.waitUntil(self.clients.claim());
    }
  });
}

(() => {
  const cfg = globalThis.__MIMIC_VAULT_CFG || { profileId: "" };
  const store = globalThis.__mimicVaultStore;
  const PROFILE_ID = cfg.profileId || "";
  const bridge = store.createBridgeClient(cfg);
  const inFlightCaptures = new Map();

  function reloadBridgeConfig(force = false) {
    return bridge.reloadConfig(force);
  }

  function bridgeRequest(path, method, body, allowRetry = true) {
    return bridge.request(path, method, body, allowRetry);
  }

  function extractHost(rawUrl) {
    try {
      return new URL(rawUrl).hostname || "";
    } catch (_) {
      return "";
    }
  }

  function buildMatchQuery(url) {
    const params = new URLSearchParams();
    params.set("url", url);
    if (PROFILE_ID) params.set("profile_id", PROFILE_ID);
    return `/v1/match?${params.toString()}`;
  }

  async function handleCapture(msg, tabId) {
    const url = typeof msg.url === "string" ? msg.url : "";
    const origin = typeof msg.origin === "string" ? msg.origin : "";
    const title = typeof msg.title === "string" ? msg.title.trim() : "";
    const password = typeof msg.password === "string" ? msg.password : "";
    let username = typeof msg.username === "string" ? msg.username.trim() : "";

    if (!password) return { ok: true, action: "skip" };
    if (!username && origin) {
      username = await store.getRememberedUsername(origin);
    }
    if (username && origin) {
      await store.rememberUsername(origin, username);
    }

    const host = extractHost(url);
    if (!host) return { ok: true, action: "skip" };

    const matched = await bridgeRequest(buildMatchQuery(url), "GET");
    let mode = "save";
    let existingId = "";
    let vaultState = "unlocked";

    if (!matched || !matched.ok) {
      vaultState = "offline";
    } else if (matched.unlocked) {
      const entries = Array.isArray(matched.entries) ? matched.entries : [];
      const exact = entries.find(
        (e) => (e.username || "") === username && (e.password || "") === password
      );
      if (exact) return { ok: true, action: "skip" };
      const sameUser = entries.find((e) => (e.username || "") === username && username.length > 0);
      if (sameUser) {
        mode = "update";
        existingId = sameUser.id || "";
      }
    } else {
      vaultState = matched.exists ? "locked" : "missing";
    }

    const pending = {
      host,
      url,
      origin,
      title: title || host,
      username,
      password,
      mode,
      existingId,
      vaultState,
      profileId: PROFILE_ID,
      createdAt: Date.now(),
    };
    if (Number.isInteger(tabId)) {
      await store.setPending(tabId, pending);
    }
    return { ok: true, action: "prompt", pending };
  }

  async function refreshPending(tabId) {
    if (Number.isInteger(tabId) && inFlightCaptures.has(tabId)) {
      try {
        await inFlightCaptures.get(tabId);
      } catch (_) {}
    }
    const pending = await store.getPending(tabId);
    if (!pending) return null;

    const matched = await bridgeRequest(buildMatchQuery(pending.url), "GET");
    if (!matched || !matched.ok) {
      pending.vaultState = "offline";
      await store.setPending(tabId, pending);
      return pending;
    }

    if (matched.unlocked) {
      const entries = Array.isArray(matched.entries) ? matched.entries : [];
      const exact = entries.find(
        (e) => (e.username || "") === pending.username && (e.password || "") === pending.password
      );
      if (exact) {
        await store.clearPending(tabId);
        return null;
      }
      const sameUser = entries.find(
        (e) => (e.username || "") === pending.username && pending.username.length > 0
      );
      pending.vaultState = "unlocked";
      pending.mode = sameUser ? "update" : "save";
      pending.existingId = sameUser ? sameUser.id || "" : "";
    } else {
      pending.vaultState = matched.exists ? "locked" : "missing";
    }
    await store.setPending(tabId, pending);
    return pending;
  }

  async function dispatchMessage(msg, senderTabId) {
    switch (msg.type) {
      case "vault_reconnect":
      case "reconnect": {
        await reloadBridgeConfig(true);
        const res = await bridgeRequest("/v1/status", "GET", undefined, false);
        return { ...res, profileId: PROFILE_ID };
      }
      case "vault_status": {
        const res = await bridgeRequest("/v1/status", "GET");
        return { ...res, profileId: PROFILE_ID };
      }
      case "vault_create":
        return bridgeRequest("/v1/create", "POST", {
          master_password: typeof msg.master_password === "string" ? msg.master_password : "",
        });
      case "vault_unlock":
        return bridgeRequest("/v1/unlock", "POST", {
          master_password: typeof msg.master_password === "string" ? msg.master_password : "",
        });
      case "vault_lock":
        return bridgeRequest("/v1/lock", "POST");
      case "vault_match":
        return bridgeRequest(buildMatchQuery(typeof msg.url === "string" ? msg.url : ""), "GET");
      case "vault_entries": {
        const params = new URLSearchParams();
        if (typeof msg.query === "string" && msg.query.trim()) {
          params.set("query", msg.query.trim());
        }
        if (PROFILE_ID && msg.allProfiles !== true) {
          params.set("profile_id", PROFILE_ID);
        }
        return bridgeRequest(`/v1/entries?${params.toString()}`, "GET");
      }
      case "vault_save": {
        const scope = msg.scope === "global" || msg.scope === "all" ? "global" : "profile";
        const res = await bridgeRequest("/v1/save", "POST", {
          id: typeof msg.id === "string" ? msg.id : "",
          title: typeof msg.title === "string" ? msg.title : "",
          url: typeof msg.url === "string" ? msg.url : "",
          username: typeof msg.username === "string" ? msg.username : "",
          password: typeof msg.password === "string" ? msg.password : "",
          profile_id: scope === "global" ? null : PROFILE_ID || null,
          scope,
        });
        if (res.ok) {
          const targetTab = Number.isInteger(msg.tabId) ? msg.tabId : senderTabId;
          if (Number.isInteger(targetTab)) await store.clearPending(targetTab);
        }
        return res;
      }
      case "vault_generate": {
        const len = Number.isFinite(msg.length)
          ? Math.max(8, Math.min(128, Math.trunc(msg.length)))
          : 20;
        const symbols = msg.symbols !== false ? "true" : "false";
        return bridgeRequest(`/v1/generate?length=${len}&symbols=${symbols}`, "GET");
      }
      case "remember_username":
        await store.rememberUsername(
          msg.origin,
          typeof msg.username === "string" ? msg.username.trim() : ""
        );
        return { ok: true };
      case "get_remembered_username":
        return { ok: true, username: await store.getRememberedUsername(msg.origin) };
      case "capture_credentials": {
        const task = handleCapture(msg, senderTabId);
        if (Number.isInteger(senderTabId)) {
          inFlightCaptures.set(senderTabId, task);
          task.finally(() => {
            if (inFlightCaptures.get(senderTabId) === task) {
              inFlightCaptures.delete(senderTabId);
            }
          });
        }
        return task;
      }
      case "check_pending_save":
        return { ok: true, pending: await refreshPending(senderTabId) };
      case "dismiss_pending_save":
        await store.clearPending(senderTabId);
        return { ok: true };
      default:
        return { ok: false, error: "unknown_message" };
    }
  }

  chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
    if (!msg || typeof msg.type !== "string") return false;
    const senderTabId =
      sender && sender.tab && Number.isInteger(sender.tab.id) ? sender.tab.id : null;
    dispatchMessage(msg, senderTabId)
      .then((res) => sendResponse(res))
      .catch(() => sendResponse({ ok: false, error: "bridge_unreachable" }));
    return true;
  });

  if (chrome.tabs && chrome.tabs.onUpdated) {
    chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
      if (changeInfo.status !== "complete") return;
      refreshPending(tabId).then((pending) => {
        if (!pending) return;
        try {
          chrome.tabs.sendMessage(tabId, { type: "show_pending_save", pending }, () => {
            void chrome.runtime.lastError;
          });
        } catch (_) {}
      });
    });
  }

  if (chrome.tabs && chrome.tabs.onRemoved) {
    chrome.tabs.onRemoved.addListener((tabId) => {
      void store.clearPending(tabId);
    });
  }

  void reloadBridgeConfig(true);
})();
