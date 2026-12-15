(function () {
  const { state, el, esc } = window.MimicState;
  const { iconHtml } = window.MimicIcons;
  const { formatBytes } = window.MimicBridge;

  let onSelectFolder = null;
  let onSelectTag = null;
  let onInstallRuntime = null;

  function init(callbacks) {
    onSelectFolder = callbacks.onSelectFolder;
    onSelectTag = callbacks.onSelectTag;
    onInstallRuntime = callbacks.onInstallRuntime;
  }

  function render() {
    el("sidebar-total").textContent = String(state.totalAll);
    el("badge-all").textContent = String(state.totalAll);

    const runningCount = state.runningIds.length;
    const runBadge = el("badge-running");
    runBadge.textContent = String(runningCount);
    runBadge.classList.toggle("live", runningCount > 0);

    el("badge-proxies").textContent = String(state.proxies.length);

    const vaultBadge = el("badge-vault");
    const vs = state.vaultStatus || { exists: false, unlocked: false, entry_count: 0 };
    if (!vs.exists) {
      vaultBadge.textContent = "—";
      vaultBadge.classList.remove("live");
      vaultBadge.title = "Хранилище не создано";
    } else if (vs.unlocked) {
      vaultBadge.textContent = String(vs.entry_count || 0);
      vaultBadge.classList.add("live");
      vaultBadge.title = "Хранилище разблокировано";
    } else {
      vaultBadge.innerHTML = iconHtml("lock", 11);
      vaultBadge.classList.remove("live");
      vaultBadge.title = "Хранилище закрыто";
    }

    el("nav-profiles").classList.toggle("active", state.view === "profiles" && !state.onlyRunning);
    el("nav-running").classList.toggle("active", state.view === "profiles" && state.onlyRunning);
    el("nav-proxies").classList.toggle("active", state.view === "proxies");
    el("nav-vault").classList.toggle("active", state.view === "vault");

    renderFolders();
    renderTags();
    renderRuntimeCard();
  }

  function renderFolders() {
    const host = el("folder-list");
    el("btn-clear-folder").classList.toggle("hidden", !state.filter.folder);
    if (!state.folders.length) {
      host.innerHTML = '<span class="side-empty">Нет папок</span>';
      return;
    }
    host.innerHTML = "";
    for (const folder of state.folders) {
      const btn = document.createElement("button");
      btn.type = "button";
      const active = state.view === "profiles" && state.filter.folder === folder;
      btn.className = "side-item" + (active ? " active" : "");
      btn.innerHTML = iconHtml("folder", 14) + '<span class="side-item-label">' + esc(folder) + "</span>";
      btn.addEventListener("click", () => {
        if (onSelectFolder) onSelectFolder(state.filter.folder === folder ? null : folder);
      });
      host.appendChild(btn);
    }
  }

  function renderTags() {
    const host = el("tag-list");
    el("btn-clear-tag").classList.toggle("hidden", !state.filter.tag);
    if (!state.tags.length) {
      host.innerHTML = '<span class="side-empty">Нет тегов</span>';
      return;
    }
    host.innerHTML = "";
    for (const tag of state.tags) {
      const btn = document.createElement("button");
      btn.type = "button";
      const active = state.view === "profiles" && state.filter.tag === tag;
      btn.className = "tag-chip clickable" + (active ? " active" : "");
      btn.textContent = tag;
      btn.addEventListener("click", () => {
        if (onSelectTag) onSelectTag(state.filter.tag === tag ? null : tag);
      });
      host.appendChild(btn);
    }
  }

  function renderRuntimeCard() {
    const card = el("engine-card");
    const rt = state.runtime || { state: "not_installed" };

    if (rt.state === "ready") {
      const ver = rt.version ? "Mimic Browser " + esc(rt.version) : "Mimic Browser готов";
      card.innerHTML =
        '<div class="engine-top">' +
          '<span class="engine-title"><span class="dot green"></span>Движок браузера</span>' +
        "</div>" +
        '<div class="engine-meta mono">' + ver + "</div>";
      return;
    }

    if (rt.state === "downloading") {
      const pct = Math.max(0, Math.min(100, Number(rt.percent || 0)));
      const detail = rt.total_bytes
        ? formatBytes(rt.downloaded_bytes) + " / " + formatBytes(rt.total_bytes)
        : formatBytes(rt.downloaded_bytes);
      card.innerHTML =
        '<div class="engine-top">' +
          '<span class="engine-title"><span class="dot amber"></span>Загрузка движка</span>' +
          '<span class="engine-meta num">' + pct + "%</span>" +
        "</div>" +
        '<div class="progress-track"><div class="progress-fill" style="width:' + pct + '%"></div></div>' +
        '<div class="engine-meta num">' + esc(detail) + "</div>";
      return;
    }

    if (rt.state === "extracting") {
      card.innerHTML =
        '<div class="engine-top">' +
          '<span class="engine-title"><span class="dot amber"></span>Распаковка движка</span>' +
        "</div>" +
        '<div class="progress-track"><div class="progress-fill" style="width:100%"></div></div>' +
        '<div class="engine-meta">Подготовка файлов Mimic Browser...</div>';
      return;
    }

    if (rt.state === "error") {
      card.innerHTML =
        '<div class="engine-top">' +
          '<span class="engine-title"><span class="dot red"></span>Движок браузера</span>' +
        "</div>" +
        '<div class="engine-meta">' + esc(rt.message || "Ошибка установки") + "</div>" +
        '<button id="btn-install-runtime" class="btn btn-secondary btn-sm btn-block" type="button">' +
          iconHtml("refresh", 13) + "<span>Повторить</span>" +
        "</button>";
      bindInstallButton();
      return;
    }

    card.innerHTML =
      '<div class="engine-top">' +
        '<span class="engine-title"><span class="dot"></span>Движок браузера</span>' +
      "</div>" +
      '<div class="engine-meta">Встроенный Mimic Browser не установлен</div>' +
      '<button id="btn-install-runtime" class="btn btn-primary btn-sm btn-block" type="button">' +
        iconHtml("download", 13) + "<span>Установить</span>" +
      "</button>";
    bindInstallButton();
  }

  function bindInstallButton() {
    const btn = el("btn-install-runtime");
    if (btn && onInstallRuntime) {
      btn.addEventListener("click", onInstallRuntime);
    }
  }

  window.MimicSidebar = { init, render, renderRuntimeCard };
})();
