(() => {
  const UI_HOST_ATTR = "data-mimic-vault-ui";
  const USER_HINT =
    /user|login|email|mail|account|phone|signin|sign-in|log-in|ident|логин|почт|телефон/i;
  const NON_LOGIN_HINT =
    /search|query|filter|coupon|promo|zip|postal|city|street|address|captcha|otp|totp|2fa|code|поиск/i;
  const SUBMIT_HINT =
    /log\s*in|sign\s*in|sign\s*up|register|submit|continue|next|enter|confirm|save|войти|вход|далее|продолжить|создать|сохранить/i;

  function getEventTarget(event) {
    if (event && typeof event.composedPath === "function") {
      const path = event.composedPath();
      if (path && path.length > 0 && path[0] instanceof Element) {
        return path[0];
      }
    }
    return event ? event.target : null;
  }

  function queryAllDeep(root, selector, out = []) {
    if (!root || typeof root.querySelectorAll !== "function") return out;
    const matches = root.querySelectorAll(selector);
    for (const el of matches) {
      out.push(el);
    }
    const all = root.querySelectorAll("*");
    for (const node of all) {
      if (node.hasAttribute && node.hasAttribute(UI_HOST_ATTR)) continue;
      if (node.shadowRoot) {
        queryAllDeep(node.shadowRoot, selector, out);
      }
    }
    return out;
  }

  function isVisible(el) {
    if (!el || el.disabled || el.readOnly) return false;
    const rect = el.getBoundingClientRect();
    if (rect.width < 12 || rect.height < 12) return false;
    const style = window.getComputedStyle(el);
    if (!style || style.display === "none" || style.visibility === "hidden") return false;
    return true;
  }

  function isPasswordInput(el) {
    return el instanceof HTMLInputElement && el.type === "password";
  }

  function isUsernameCandidate(el) {
    if (!(el instanceof HTMLInputElement)) return false;
    const type = (el.type || "text").toLowerCase();
    if (type !== "text" && type !== "email" && type !== "tel") return false;
    const meta = `${el.autocomplete} ${el.name} ${el.id} ${el.placeholder} ${el.getAttribute("aria-label") || ""}`;
    if (NON_LOGIN_HINT.test(meta) && type !== "email") return false;
    return true;
  }

  function getScope(el) {
    if (!el) return document;
    if (el.form) return el.form;
    let node = el.parentElement;
    for (let i = 0; i < 5 && node && node !== document.body; i += 1) {
      if (node.querySelectorAll("input").length >= 2) return node;
      node = node.parentElement;
    }
    const root = typeof el.getRootNode === "function" ? el.getRootNode() : document;
    return root instanceof ShadowRoot ? root : document;
  }

  function findPasswordFor(input) {
    if (isPasswordInput(input)) return isVisible(input) ? input : null;
    const scope = getScope(input);
    const local = queryAllDeep(scope, 'input[type="password"]').find(isVisible);
    if (local) return local;
    const allPw = queryAllDeep(document, 'input[type="password"]').filter(isVisible);
    return allPw.length === 1 ? allPw[0] : null;
  }

  function findUsernameFor(anchor) {
    if (anchor && isUsernameCandidate(anchor) && !isPasswordInput(anchor)) {
      return isVisible(anchor) ? anchor : null;
    }
    const scope = getScope(anchor);
    let inputs = queryAllDeep(scope, "input").filter(
      (el) => el !== anchor && isUsernameCandidate(el) && isVisible(el)
    );
    if (inputs.length === 0) {
      inputs = queryAllDeep(document, "input").filter(
        (el) => el !== anchor && isUsernameCandidate(el) && isVisible(el)
      );
    }
    if (inputs.length === 0) return null;

    const scored = inputs.map((el, idx) => {
      const meta = `${el.autocomplete} ${el.name} ${el.id} ${el.placeholder} ${el.getAttribute("aria-label") || ""}`;
      let score = idx;
      if (el.type === "email") score += 25;
      if (/username|email/i.test(el.autocomplete || "")) score += 25;
      if (USER_HINT.test(meta)) score += 12;
      if (anchor && el.compareDocumentPosition(anchor) & Node.DOCUMENT_POSITION_FOLLOWING) {
        score += 6;
      }
      return { el, score };
    });
    scored.sort((a, b) => b.score - a.score);
    return scored[0].el;
  }

  function isLoginUsernameInput(el) {
    if (!isUsernameCandidate(el) || !isVisible(el)) return false;
    if (findPasswordFor(el)) return true;
    if (el.type === "email") return true;
    const ac = (el.autocomplete || "").toLowerCase();
    if (ac.includes("username") || ac.includes("email")) return true;
    const meta = `${el.name} ${el.id} ${el.placeholder} ${el.getAttribute("aria-label") || ""}`;
    return USER_HINT.test(meta);
  }

  function isAuthInput(el) {
    return (isPasswordInput(el) && isVisible(el)) || isLoginUsernameInput(el);
  }

  function findAllAuthInputs() {
    const inputs = queryAllDeep(document, "input");
    const out = [];
    for (const el of inputs) {
      if (isAuthInput(el)) out.push(el);
      if (out.length >= 8) break;
    }
    return out;
  }

  function findAllFilledPasswords() {
    return queryAllDeep(document, 'input[type="password"]').filter(
      (el) => el instanceof HTMLInputElement && el.value && el.value.length > 0
    );
  }

  function findSubmitControl(target) {
    if (!(target instanceof Element)) return null;
    const btn = target.closest(
      'button, input[type="submit"], input[type="button"], a[role="button"], [role="button"]'
    );
    if (!btn) return null;
    if (btn instanceof HTMLButtonElement && (!btn.type || btn.type === "submit")) return btn;
    if (btn instanceof HTMLInputElement && btn.type === "submit") return btn;
    const label = `${btn.textContent || ""} ${btn.getAttribute("aria-label") || ""} ${btn.value || ""}`;
    return SUBMIT_HINT.test(label) ? btn : null;
  }

  function findFilledPasswordNear(el) {
    const scope = getScope(el);
    const local = queryAllDeep(scope, 'input[type="password"]').find(
      (pw) => pw instanceof HTMLInputElement && pw.value.length > 0
    );
    if (local) return local;
    const all = findAllFilledPasswords();
    return all.length > 0 ? all[0] : null;
  }

  function setNativeValue(input, value) {
    if (!(input instanceof HTMLInputElement)) return;
    const proto = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
    if (proto && proto.set) {
      proto.set.call(input, value);
    } else {
      input.value = value;
    }
    input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    input.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
  }

  window.__mimicVaultDom = {
    getEventTarget,
    queryAllDeep,
    isVisible,
    isPasswordInput,
    isUsernameCandidate,
    isLoginUsernameInput,
    isAuthInput,
    getScope,
    findPasswordFor,
    findUsernameFor,
    findAllAuthInputs,
    findAllFilledPasswords,
    findSubmitControl,
    findFilledPasswordNear,
    setNativeValue,
  };
})();
