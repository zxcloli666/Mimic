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

  globalThis.__mimicVaultStore = {
    rememberUsername,
    getRememberedUsername,
    setPending,
    getPending,
    clearPending,
  };
})();
