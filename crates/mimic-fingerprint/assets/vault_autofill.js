(() => {
  if (window.__mimicVaultAutofillLoaded) return;
  window.__mimicVaultAutofillLoaded = true;

  const ui = window.__mimicVaultUi;
  if (!ui) return;

  const USER_HINT = /user|login|email|mail|account|phone|id/i;
  const dismissedKeys = new Set();
  const knownFilled = new Set();
  const dirtyPasswords = new WeakMap();
  let activeAnchor = null;
  let blurTimer = null;

  function sendMessage(payload) {
    return new Promise((resolve) => {
      try {
        chrome.runtime.sendMessage(payload, (resp) => {
          if (chrome.runtime.lastError || !resp) {
            resolve(null);
            return;
          }
          resolve(resp);
        });
      } catch (_) {
        resolve(null);
      }
    });
  }

  function isVisible(el) {
    if (!el || el.disabled || el.readOnly) return false;
    const rect = el.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0;
  }

  function isPasswordInput(el) {
    return el instanceof HTMLInputElement && el.type === "password";
  }

  function isUsernameCandidate(el) {
    if (!(el instanceof HTMLInputElement)) return false;
    const type = (el.type || "text").toLowerCase();
    return type === "text" || type === "email" || type === "tel";
  }

  function getScope(input) {
    if (input.form) return input.form;
    let node = input.parentElement;
    for (let i = 0; i < 4 && node && node !== document.body; i += 1) {
      if (node.querySelectorAll("input").length >= 2) return node;
      node = node.parentElement;
    }
    return document;
  }

  function findPasswordFor(input) {
    if (isPasswordInput(input)) return input;
    const scope = getScope(input);
    const pw = scope.querySelector('input[type="password"]');
    return pw && isVisible(pw) ? pw : null;
  }

  function findUsernameFor(pwInput) {
    const scope = getScope(pwInput);
    const inputs = Array.from(scope.querySelectorAll("input")).filter(
      (el) => el !== pwInput && isUsernameCandidate(el) && isVisible(el)
    );
    if (inputs.length === 0) return null;

    const scored = inputs.map((el, idx) => {
      const meta = `${el.autocomplete} ${el.name} ${el.id} ${el.placeholder}`;
      let score = idx;
      if (el.type === "email") score += 20;
      if (USER_HINT.test(meta)) score += 10;
      if (el.compareDocumentPosition(pwInput) & Node.DOCUMENT_POSITION_FOLLOWING) {
        score += 5;
      }
      return { el, score };
    });
    scored.sort((a, b) => b.score - a.score);
    return scored[0].el;
  }

  function setNativeValue(input, value) {
    const proto = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
    if (proto && proto.set) {
      proto.set.call(input, value);
    } else {
      input.value = value;
    }
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }

  function credKey(host, username, password) {
    return `${host}\u0000${username}\u0000${password}`;
  }

  async function openDropdown(anchor, pwInput) {
    if (activeAnchor === anchor && ui.isDropdownOpen()) return;
    activeAnchor = anchor;
    const res = await sendMessage({ type: "vault_match", url: location.href });
    if (!res || !res.ok || activeAnchor !== anchor) return;

    const rect = anchor.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;

    ui.renderDropdown(
      rect,
      {
        unlocked: Boolean(res.unlocked),
        entries: Array.isArray(res.entries) ? res.entries : [],
        host: location.hostname,
      },
      {
        onSelect: (entry) => {
          const userInput = findUsernameFor(pwInput);
          if (userInput && entry.username) {
            setNativeValue(userInput, entry.username);
          }
          setNativeValue(pwInput, entry.password || "");
          knownFilled.add(credKey(location.hostname, entry.username || "", entry.password || ""));
          dirtyPasswords.delete(pwInput);
          ui.closeDropdown();
        },
        onGenerate: async () => {
          const gen = await sendMessage({
            type: "vault_generate",
            length: 20,
            symbols: true,
          });
          if (!gen || !gen.ok || !gen.password) return;
          setNativeValue(pwInput, gen.password);
          const scope = getScope(pwInput);
          const allPw = Array.from(scope.querySelectorAll('input[type="password"]'));
          for (const other of allPw) {
            if (other !== pwInput && !other.value && isVisible(other)) {
              setNativeValue(other, gen.password);
            }
          }
          dirtyPasswords.set(pwInput, true);
          ui.closeDropdown();
          scheduleSavePrompt(pwInput);
        },
      }
    );
  }

  async function maybePromptSave(pwInput) {
    if (!pwInput || !pwInput.value) return;
    const host = location.hostname;
    if (!host) return;
    const userInput = findUsernameFor(pwInput);
    const username = userInput ? userInput.value.trim() : "";
    const password = pwInput.value;
    const key = credKey(host, username, password);
    if (dismissedKeys.has(key) || knownFilled.has(key)) return;

    const res = await sendMessage({ type: "vault_match", url: location.href });
    if (!res || !res.ok || !res.unlocked) return;
    const exists = (res.entries || []).some(
      (e) => (e.username || "") === username && (e.password || "") === password
    );
    if (exists) {
      knownFilled.add(key);
      return;
    }

    ui.renderSaveBar(
      { host, username },
      {
        onDismiss: () => dismissedKeys.add(key),
        onSave: async () => {
          const saved = await sendMessage({
            type: "vault_save",
            title: document.title.trim() || host,
            url: location.href,
            username,
            password,
          });
          if (saved && saved.ok) {
            knownFilled.add(key);
            dirtyPasswords.delete(pwInput);
            return true;
          }
          return false;
        },
      }
    );
  }

  function scheduleSavePrompt(pwInput) {
    if (blurTimer) clearTimeout(blurTimer);
    blurTimer = setTimeout(() => {
      if (dirtyPasswords.get(pwInput)) {
        maybePromptSave(pwInput);
      }
    }, 550);
  }

  function handleActivation(event) {
    const target = event.target;
    if (!(target instanceof HTMLInputElement)) return;
    if (!isVisible(target)) return;
    const pwInput = findPasswordFor(target);
    if (!pwInput) return;
    openDropdown(target, pwInput);
  }

  document.addEventListener("focusin", handleActivation, true);
  document.addEventListener("click", handleActivation, true);

  document.addEventListener(
    "input",
    (event) => {
      if (isPasswordInput(event.target)) {
        dirtyPasswords.set(event.target, Boolean(event.target.value));
      }
    },
    true
  );

  document.addEventListener(
    "focusout",
    (event) => {
      if (isPasswordInput(event.target) && dirtyPasswords.get(event.target)) {
        scheduleSavePrompt(event.target);
      }
    },
    true
  );

  document.addEventListener(
    "submit",
    (event) => {
      const form = event.target;
      if (!(form instanceof HTMLFormElement)) return;
      const pwInput = form.querySelector('input[type="password"]');
      if (pwInput && pwInput.value) {
        maybePromptSave(pwInput);
      }
    },
    true
  );

  document.addEventListener("mousedown", (event) => {
    if (event.target === activeAnchor) return;
    if (ui.containsTarget(event.target)) return;
    activeAnchor = null;
    ui.closeDropdown();
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      activeAnchor = null;
      ui.closeDropdown();
    }
  });

  window.addEventListener("resize", () => ui.closeDropdown(), { passive: true });
})();
