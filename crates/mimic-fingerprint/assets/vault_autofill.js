(() => {
  if (window.__mimicVaultAutofillLoaded) return;
  window.__mimicVaultAutofillLoaded = true;

  const dom = window.__mimicVaultDom;
  const ui = window.__mimicVaultUi;
  if (!dom || !ui) return;

  const dismissedKeys = new Set();
  const knownFilled = new Set();
  const dirtyPasswords = new WeakMap();
  const offeredPasswords = new WeakMap();
  let activeAnchor = null;
  let syncTimer = null;
  let userRememberTimer = null;
  let openSaveKey = "";

  function sendMessage(payload) {
    return new Promise((resolve) => {
      try {
        chrome.runtime.sendMessage(payload, (r) => resolve(chrome.runtime.lastError || !r ? null : r));
      } catch (_) {
        resolve(null);
      }
    });
  }

  function credKey(host, username, password) {
    return `${host}\u0000${username}\u0000${password}`;
  }

  function fillEntryInto(anchor, entry) {
    const pwInput = dom.findPasswordFor(anchor);
    const userInput = pwInput ? dom.findUsernameFor(pwInput) : dom.isUsernameCandidate(anchor) ? anchor : null;
    if (userInput && entry.username) {
      dom.setNativeValue(userInput, entry.username);
      if (location.origin) {
        void sendMessage({ type: "remember_username", origin: location.origin, username: entry.username });
      }
    }
    if (pwInput && entry.password) {
      dom.setNativeValue(pwInput, entry.password);
      dirtyPasswords.delete(pwInput);
      offeredPasswords.set(pwInput, entry.password);
    }
    knownFilled.add(credKey(location.hostname, entry.username || "", entry.password || ""));
  }

  async function openDropdown(anchor, forceReopen = false) {
    if (!forceReopen && activeAnchor === anchor && ui.isDropdownOpen()) return;
    activeAnchor = anchor;
    const res = await sendMessage({ type: "vault_match", url: location.href });
    if (!res || !res.ok || activeAnchor !== anchor) return;

    const rect = anchor.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;

    const isPw = dom.isPasswordInput(anchor);
    const pwInput = dom.findPasswordFor(anchor);

    ui.renderDropdown(
      rect,
      {
        exists: Boolean(res.exists),
        unlocked: Boolean(res.unlocked),
        entries: Array.isArray(res.entries) ? res.entries : [],
        host: location.hostname,
        isPasswordField: isPw,
      },
      {
        onUnlock: async (masterPassword, shouldCreate) => {
          const authRes = await sendMessage({
            type: shouldCreate ? "vault_create" : "vault_unlock",
            master_password: masterPassword,
          });
          if (authRes && authRes.ok) await openDropdown(anchor, true);
          return authRes;
        },
        onSelect: (entry) => {
          fillEntryInto(anchor, entry);
          ui.closeDropdown();
        },
        onSearchAll: async (query) => {
          const all = await sendMessage({ type: "vault_entries", query });
          return all && all.ok && Array.isArray(all.entries) ? all.entries : [];
        },
        onGenerate:
          isPw && pwInput
            ? async () => {
                const gen = await sendMessage({ type: "vault_generate", length: 20, symbols: true });
                if (!gen || !gen.ok || !gen.password) return;
                dom.setNativeValue(pwInput, gen.password);
                for (const other of dom.queryAllDeep(dom.getScope(pwInput), 'input[type="password"]')) {
                  if (other !== pwInput && !other.value && dom.isVisible(other)) {
                    dom.setNativeValue(other, gen.password);
                  }
                }
                dirtyPasswords.set(pwInput, true);
                ui.closeDropdown();
                void capturePassword(pwInput, true);
              }
            : null,
      }
    );
  }

  function showSavePrompt(pending) {
    if (!pending || !pending.password || typeof ui.renderSaveBar !== "function") return;
    const key = credKey(pending.host || location.hostname, pending.username || "", pending.password);
    if (dismissedKeys.has(key) || knownFilled.has(key)) return;
    const renderKey = `${key}\u0000${pending.mode || ""}\u0000${pending.vaultState || ""}`;
    if (openSaveKey === renderKey && document.querySelector('[data-mimic-vault-ui="save-bar"]')) {
      return;
    }
    openSaveKey = renderKey;

    ui.renderSaveBar(pending, {
      onDismiss: () => {
        openSaveKey = "";
        dismissedKeys.add(key);
        void sendMessage({ type: "dismiss_pending_save" });
      },
      onSave: async ({ username, password, scope, masterPassword, createVault }) => {
        if (masterPassword) {
          const auth = await sendMessage({
            type: createVault ? "vault_create" : "vault_unlock",
            master_password: masterPassword,
          });
          if (!auth || !auth.ok) return auth || { ok: false, error: "unlock_failed" };
        }
        const saved = await sendMessage({
          type: "vault_save",
          id: pending.mode === "update" ? pending.existingId || "" : "",
          title: pending.title || document.title.trim() || pending.host || location.hostname,
          url: pending.url || location.href,
          username,
          password,
          scope,
        });
        if (saved && saved.ok) {
          knownFilled.add(credKey(pending.host || location.hostname, username, password));
          return { ok: true };
        }
        return saved || { ok: false, error: "save_failed" };
      },
    });
  }

  async function capturePassword(pwInput, force = false) {
    if (!pwInput || !pwInput.value) return;
    const password = pwInput.value;
    if (!force && offeredPasswords.get(pwInput) === password) return;
    const host = location.hostname;
    if (!host) return;

    const userInput = dom.findUsernameFor(pwInput);
    const username = userInput ? userInput.value.trim() : "";
    const key = credKey(host, username, password);
    if (dismissedKeys.has(key) || knownFilled.has(key)) return;

    offeredPasswords.set(pwInput, password);
    const res = await sendMessage({
      type: "capture_credentials",
      url: location.href,
      origin: location.origin,
      title: document.title.trim() || host,
      username,
      password,
    });
    if (res && res.ok && res.action === "prompt" && res.pending) {
      showSavePrompt(res.pending);
    }
  }

  function scheduleKeySync() {
    if (syncTimer) clearTimeout(syncTimer);
    syncTimer = setTimeout(() => {
      ui.syncKeyButtons(dom.findAllAuthInputs(), (input) => {
        input.focus();
        void openDropdown(input, true);
      });
    }, 90);
  }

  function handleInputChange(event) {
    const target = dom.getEventTarget(event);
    if (dom.isPasswordInput(target)) {
      dirtyPasswords.set(target, Boolean(target.value));
      if (!target.value) offeredPasswords.delete(target);
      return;
    }
    if (dom.isLoginUsernameInput(target) && target.value.trim()) {
      const val = target.value.trim();
      if (userRememberTimer) clearTimeout(userRememberTimer);
      userRememberTimer = setTimeout(() => {
        if (location.origin) {
          void sendMessage({ type: "remember_username", origin: location.origin, username: val });
        }
      }, 150);
    }
  }

  function rememberVisibleUsername() {
    if (!location.origin) return;
    const u = dom.findAllAuthInputs().find((el) => !dom.isPasswordInput(el) && el.value.trim());
    if (u) void sendMessage({ type: "remember_username", origin: location.origin, username: u.value.trim() });
  }

  document.addEventListener("focusin", (event) => {
    const target = dom.getEventTarget(event);
    if (dom.isAuthInput(target)) void openDropdown(target);
  }, true);
  document.addEventListener("click", (event) => {
    const target = dom.getEventTarget(event);
    if (dom.isAuthInput(target)) return void openDropdown(target);
    const submitBtn = dom.findSubmitControl(target);
    if (!submitBtn) return;
    rememberVisibleUsername();
    const pw = dom.findFilledPasswordNear(submitBtn);
    if (pw) void capturePassword(pw);
  }, true);
  document.addEventListener("input", handleInputChange, true);
  document.addEventListener("change", handleInputChange, true);

  document.addEventListener("submit", (event) => {
    const target = dom.getEventTarget(event);
    if (!(target instanceof HTMLFormElement)) return;
    rememberVisibleUsername();
    const pw = dom.queryAllDeep(target, 'input[type="password"]').find((el) => el.value);
    if (pw) void capturePassword(pw);
  }, true);

  document.addEventListener("keydown", (event) => {
    const target = dom.getEventTarget(event);
    if (event.key === "Escape") {
      activeAnchor = null;
      ui.closeDropdown();
    } else if (event.key === "Enter") {
      rememberVisibleUsername();
      if (dom.isPasswordInput(target) && target.value) void capturePassword(target);
    }
  }, true);

  document.addEventListener("mousedown", (event) => {
    const target = dom.getEventTarget(event);
    if (target === activeAnchor || ui.containsTarget(target)) return;
    activeAnchor = null;
    ui.closeDropdown();
  });

  function flushBeforeUnload() {
    rememberVisibleUsername();
    for (const pw of dom.findAllFilledPasswords()) {
      if (dirtyPasswords.get(pw) && offeredPasswords.get(pw) !== pw.value) void capturePassword(pw);
    }
  }

  window.addEventListener("pagehide", flushBeforeUnload);
  window.addEventListener("beforeunload", flushBeforeUnload);
  window.addEventListener("scroll", scheduleKeySync, { passive: true, capture: true });
  window.addEventListener("resize", () => { ui.closeDropdown(); scheduleKeySync(); }, { passive: true });
  const observer = new MutationObserver(() => scheduleKeySync());
  if (document.documentElement) observer.observe(document.documentElement, { childList: true, subtree: true });

  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg.type !== "string") return false;
    if (msg.type === "show_pending_save" && msg.pending) {
      showSavePrompt(msg.pending);
      sendResponse({ ok: true });
      return false;
    }
    if (msg.type === "fill_credentials") {
      const inputs = dom.findAllAuthInputs();
    const target =
      (activeAnchor && dom.isVisible(activeAnchor) && activeAnchor) ||
      inputs.find((el) => dom.isPasswordInput(el)) ||
      inputs[0] ||
      null;
    if (!target) {
      sendResponse({ ok: false, error: "no_login_fields" });
      return false;
    }
    fillEntryInto(target, {
      username: typeof msg.username === "string" ? msg.username : "",
      password: typeof msg.password === "string" ? msg.password : "",
    });
    ui.closeDropdown();
    sendResponse({ ok: true });
    return false;
    }
    return false;
  });

  scheduleKeySync();
  if (window === window.top) {
    sendMessage({ type: "check_pending_save" }).then((res) => {
      if (res && res.ok && res.pending) showSavePrompt(res.pending);
    });
  }
})();
