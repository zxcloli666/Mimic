(function () {
  const { state, el, esc, askConfirmation } = window.MimicState;
  const { iconHtml } = window.MimicIcons;
  const { invoke, showToast, protoLabel, formatProxyUri, parseProxyLocal } = window.MimicBridge;

  let onChanged = null;

  function init(callbacks) {
    onChanged = callbacks.onChanged;

    el("btn-focus-quick-proxy").addEventListener("click", () => el("quick-proxy-input").focus());
    el("btn-bulk-import").addEventListener("click", openImportModal);
    el("btn-empty-import").addEventListener("click", openImportModal);
    el("btn-close-import").addEventListener("click", closeImportModal);
    el("btn-cancel-import").addEventListener("click", closeImportModal);
    el("import-backdrop").addEventListener("click", (ev) => {
      if (ev.target === el("import-backdrop")) closeImportModal();
    });

    el("quick-proxy-form").addEventListener("submit", handleQuickAdd);
    el("import-textarea").addEventListener("input", updateImportCount);
    el("import-form").addEventListener("submit", handleBulkImport);
  }

  function render() {
    el("proxies-count").textContent = String(state.proxies.length);
    const tbody = el("proxies-tbody");
    const empty = el("proxies-empty");

    if (!state.proxies.length) {
      tbody.innerHTML = "";
      empty.classList.remove("hidden");
      return;
    }

    empty.classList.add("hidden");
    const frag = document.createDocumentFragment();
    for (const preset of state.proxies) {
      frag.appendChild(buildRow(preset));
    }
    tbody.innerHTML = "";
    tbody.appendChild(frag);
  }

  function buildRow(preset) {
    const tr = document.createElement("tr");
    const cfg = preset.config || {};
    const check = state.proxyChecks[preset.id];

    const tdAddr = document.createElement("td");
    const label = preset.name && preset.name !== cfg.host + ":" + cfg.port
      ? '<span class="profile-sub">' + esc(preset.name) + "</span>"
      : "";
    tdAddr.innerHTML =
      '<div class="profile-text">' +
        '<div class="env-cell">' +
          '<span class="proxy-proto">' + esc(protoLabel(cfg.protocol)) + "</span>" +
          '<span class="mono">' + esc(cfg.host || "") + ":" + esc(cfg.port || "") + "</span>" +
        "</div>" +
        label +
      "</div>";
    tr.appendChild(tdAddr);

    const tdAuth = document.createElement("td");
    tdAuth.innerHTML = cfg.username
      ? '<span class="status-pill">' + iconHtml("lock", 12) + esc(cfg.username) + "</span>"
      : '<span class="profile-sub">Без логина</span>';
    tr.appendChild(tdAuth);

    const tdCheck = document.createElement("td");
    tdCheck.innerHTML = renderCheckStatus(check);
    tr.appendChild(tdCheck);

    const tdAct = document.createElement("td");
    tdAct.className = "col-actions";
    const row = document.createElement("div");
    row.className = "row-actions";

    const btnCheck = document.createElement("button");
    btnCheck.type = "button";
    btnCheck.className = "btn btn-secondary btn-sm";
    btnCheck.disabled = Boolean(check && check.pending);
    btnCheck.innerHTML = iconHtml("check", 13) + "<span>" + (check && check.pending ? "Проверка..." : "Проверить") + "</span>";
    btnCheck.addEventListener("click", () => checkPreset(preset));
    row.appendChild(btnCheck);

    const btnCopy = document.createElement("button");
    btnCopy.type = "button";
    btnCopy.className = "icon-btn";
    btnCopy.title = "Копировать строку";
    btnCopy.setAttribute("aria-label", "Копировать строку");
    btnCopy.innerHTML = iconHtml("copy", 14);
    btnCopy.addEventListener("click", () => copyProxy(cfg));
    row.appendChild(btnCopy);

    const btnDel = document.createElement("button");
    btnDel.type = "button";
    btnDel.className = "icon-btn danger";
    btnDel.title = "Удалить прокси";
    btnDel.setAttribute("aria-label", "Удалить прокси");
    btnDel.innerHTML = iconHtml("trash", 14);
    btnDel.addEventListener("click", () => deletePreset(preset));
    row.appendChild(btnDel);

    tdAct.appendChild(row);
    tr.appendChild(tdAct);
    return tr;
  }

  function renderCheckStatus(check) {
    if (!check) return '<span class="profile-sub">Не проверен</span>';
    if (check.pending) return '<span class="status-pill">Проверка...</span>';
    if (check.ok) {
      const ip = check.external_ip ? esc(check.external_ip) + " · " : "";
      return '<span class="status-pill ok mono">' + ip + esc(check.latency_ms) + " мс</span>";
    }
    return '<span class="status-pill err">' + esc(check.message || "Недоступен") + "</span>";
  }

  async function handleQuickAdd(ev) {
    ev.preventDefault();
    const input = el("quick-proxy-input");
    const raw = input.value.trim();
    if (!raw) return;
    const defaultProtocol = el("quick-proxy-proto").value;

    try {
      let config = null;
      try {
        const parsed = await invoke("parse_proxy", { input: raw, default_protocol: defaultProtocol });
        if (parsed && parsed.ok && parsed.config) {
          config = parsed.config;
        } else if (parsed && parsed.error) {
          showToast(parsed.error, "error");
          return;
        }
      } catch {
        config = parseProxyLocal(raw, defaultProtocol);
      }

      if (!config) {
        showToast("Не удалось разобрать адрес прокси", "error");
        return;
      }

      await invoke("save_proxy", { config });
      input.value = "";
      showToast("Прокси добавлен", "ok");
      if (onChanged) await onChanged();
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  async function checkPreset(preset) {
    state.proxyChecks[preset.id] = { pending: true };
    render();
    try {
      const res = await invoke("check_proxy", { config: preset.config });
      state.proxyChecks[preset.id] = res;
      if (res.ok) {
        const ip = res.external_ip ? res.external_ip + " · " : "";
        showToast("Прокси работает: " + ip + res.latency_ms + " мс", "ok");
      } else {
        showToast(res.message || "Проверка не пройдена", "error");
      }
    } catch (err) {
      state.proxyChecks[preset.id] = { ok: false, message: err.message };
      showToast(err.message, "error");
    }
    render();
  }

  function copyViaExecCommand(text) {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.cssText = "position:fixed;opacity:0;pointer-events:none";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    return ok;
  }

  function copyProxy(cfg) {
    const uri = formatProxyUri(cfg);
    if (!uri) return;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(uri).then(
        () => showToast("Строка прокси скопирована", "ok"),
        () => {
          const ok = copyViaExecCommand(uri);
          showToast(ok ? "Строка прокси скопирована" : "Не удалось скопировать", ok ? "ok" : "error");
        }
      );
    } else if (copyViaExecCommand(uri)) {
      showToast("Строка прокси скопирована", "ok");
    } else {
      showToast(uri);
    }
  }

  async function deletePreset(preset) {
    const label = preset.name || (preset.config ? preset.config.host + ":" + preset.config.port : "прокси");
    const ok = await askConfirmation("Удалить прокси?", "Удалить «" + label + "» из сохранённого списка?", "Удалить");
    if (!ok) return;
    try {
      await invoke("delete_proxy", { id: preset.id });
      delete state.proxyChecks[preset.id];
      showToast("Прокси удалён");
      if (onChanged) await onChanged();
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  function openImportModal() {
    el("import-textarea").value = "";
    el("import-error").classList.add("hidden");
    updateImportCount();
    const bd = el("import-backdrop");
    bd.classList.remove("hidden");
    bd.setAttribute("aria-hidden", "false");
    el("import-textarea").focus();
  }

  function closeImportModal() {
    const bd = el("import-backdrop");
    bd.classList.add("hidden");
    bd.setAttribute("aria-hidden", "true");
  }

  function updateImportCount() {
    const lines = el("import-textarea").value
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s && !s.startsWith("#"));
    el("import-line-count").textContent = "Строк: " + lines.length;
  }

  async function handleBulkImport(ev) {
    ev.preventDefault();
    const text = el("import-textarea").value.trim();
    const errBox = el("import-error");
    if (!text) {
      errBox.textContent = "Вставьте хотя бы один адрес прокси";
      errBox.classList.remove("hidden");
      return;
    }
    errBox.classList.add("hidden");
    try {
      const res = await invoke("import_proxies", {
        text,
        default_protocol: el("import-default-proto").value,
      });
      const added = (res.imported || []).length;
      const errs = (res.errors || []).length;
      if (added === 0 && errs > 0) {
        errBox.textContent = "Ошибки разбора (" + errs + "): " + res.errors[0].message;
        errBox.classList.remove("hidden");
        return;
      }
      closeImportModal();
      const note = errs > 0 ? "Импортировано: " + added + ", пропущено с ошибкой: " + errs : "Импортировано прокси: " + added;
      showToast(note, errs > 0 ? "" : "ok");
      if (onChanged) await onChanged();
    } catch (err) {
      errBox.textContent = err.message;
      errBox.classList.remove("hidden");
    }
  }

  window.MimicProxiesView = { init, render, closeImportModal };
})();
