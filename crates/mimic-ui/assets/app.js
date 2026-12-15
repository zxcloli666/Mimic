(function () {
  const { state, el, initTheme, toggleTheme, askConfirmation } = window.MimicState;
  const { iconHtml } = window.MimicIcons;
  const { invoke, showToast } = window.MimicBridge;

  let searchTimer = null;
  let runtimeTimer = null;

  function hydrateIcons() {
    el("brand-logo").innerHTML = iconHtml("logo", 18);
    el("ico-nav-profiles").innerHTML = iconHtml("profiles", 15);
    el("ico-nav-running").innerHTML = iconHtml("running", 15);
    el("ico-nav-proxies").innerHTML = iconHtml("proxy", 15);
    el("ico-search").innerHTML = iconHtml("search", 14);
    el("ico-empty-profiles").innerHTML = iconHtml("profiles", 20);
    el("ico-empty-proxies").innerHTML = iconHtml("proxy", 20);
    el("btn-quick-profile").innerHTML = iconHtml("zap", 14) + "<span>Быстрый профиль</span>";
    el("btn-new-profile").innerHTML = iconHtml("plus", 14) + "<span>Новый профиль</span>";
    el("btn-bulk-import").innerHTML = iconHtml("upload", 14) + "<span>Массовый импорт</span>";
    el("btn-focus-quick-proxy").innerHTML = iconHtml("plus", 14) + "<span>Добавить прокси</span>";
    el("btn-close-editor").innerHTML = iconHtml("close", 16);
    el("btn-close-import").innerHTML = iconHtml("close", 16);
  }

  function switchView(view, onlyRunning) {
    state.view = view;
    state.onlyRunning = Boolean(onlyRunning);
    el("view-profiles").classList.toggle("hidden", view !== "profiles");
    el("view-proxies").classList.toggle("hidden", view !== "proxies");
    window.MimicSidebar.render();
    if (view === "profiles") {
      state.page = 1;
      loadProfiles();
    } else {
      loadProxies();
    }
  }

  async function loadCatalogs() {
    try {
      const data = await invoke("get_catalogs");
      if (data && data.browsers) {
        state.catalogs = data;
      }
    } catch {}
  }

  async function loadRuntimeStatus() {
    try {
      const rt = await invoke("runtime_status");
      if (rt && rt.state) {
        state.runtime = rt;
        window.MimicSidebar.renderRuntimeCard();
        scheduleRuntimePoll(rt.state === "downloading" || rt.state === "extracting");
      }
    } catch {}
  }

  function scheduleRuntimePoll(active) {
    if (active && !runtimeTimer) {
      runtimeTimer = setInterval(loadRuntimeStatus, 900);
    } else if (!active && runtimeTimer) {
      clearInterval(runtimeTimer);
      runtimeTimer = null;
    }
  }

  async function handleInstallRuntime() {
    try {
      const rt = await invoke("install_runtime");
      if (rt && rt.state) {
        state.runtime = rt;
        window.MimicSidebar.renderRuntimeCard();
        scheduleRuntimePoll(rt.state === "downloading" || rt.state === "extracting");
      }
      showToast("Установка движка Chromium запущена");
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  async function loadProfiles() {
    try {
      const filter = Object.assign({}, state.filter, {
        limit: state.pageSize,
        offset: (state.page - 1) * state.pageSize,
      });
      const res = await invoke("list_profiles", {
        filter,
        only_running: state.onlyRunning,
      });
      state.profiles = res.profiles || [];
      state.totalMatched = res.total_matched || 0;
      state.totalAll = res.total_all || 0;
      state.runningIds = res.running_ids || [];
      state.folders = res.folders || [];
      state.tags = res.tags || [];
      window.MimicSidebar.render();
      window.MimicProfilesView.render();
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  async function loadProxies() {
    try {
      state.proxies = (await invoke("list_proxies")) || [];
      window.MimicSidebar.render();
      window.MimicProxiesView.render();
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  async function handleQuickCreate() {
    try {
      const created = await invoke("quick_create_profile", {
        folder: state.filter.folder || null,
      });
      showToast("Создан профиль «" + created.name + "»", "ok");
      state.page = 1;
      await loadProfiles();
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  async function handleToggleRun(item) {
    try {
      if (item.running) {
        await invoke("stop_profile", { id: item.id });
        showToast("Профиль «" + item.name + "» остановлен");
      } else {
        await invoke("launch_profile", { id: item.id });
        showToast("Профиль «" + item.name + "» запущен", "ok");
      }
      await loadProfiles();
    } catch (err) {
      showToast(err.message, "error");
      await loadRuntimeStatus();
    }
  }

  async function handleDuplicate(id) {
    try {
      await invoke("duplicate_profile", { id });
      showToast("Копия профиля создана", "ok");
      await loadProfiles();
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  async function handleDeleteProfile(item) {
    const ok = await askConfirmation("Удалить профиль?", "Профиль «" + item.name + "» и его данные будут удалены.", "Удалить");
    if (!ok) return;
    try {
      await invoke("delete_profile", { id: item.id });
      showToast("Профиль удалён");
      await loadProfiles();
    } catch (err) {
      showToast(err.message, "error");
    }
  }

  function resetFilters() {
    state.filter.query = "";
    state.filter.folder = null;
    state.filter.tag = null;
    state.filter.browser = null;
    state.filter.os = null;
    state.filter.proxy_protocol = null;
    state.page = 1;
    el("search-input").value = "";
    el("filter-browser").value = "";
    el("filter-os").value = "";
    el("filter-proxy").value = "";
    loadProfiles();
  }

  function bindControls() {
    el("nav-profiles").addEventListener("click", () => switchView("profiles", false));
    el("nav-running").addEventListener("click", () => switchView("profiles", true));
    el("nav-proxies").addEventListener("click", () => switchView("proxies", false));
    el("btn-theme-toggle").addEventListener("click", toggleTheme);

    el("btn-clear-folder").addEventListener("click", () => { state.filter.folder = null; state.page = 1; loadProfiles(); });
    el("btn-clear-tag").addEventListener("click", () => { state.filter.tag = null; state.page = 1; loadProfiles(); });
    el("btn-reset-filters").addEventListener("click", resetFilters);

    el("btn-new-profile").addEventListener("click", () => window.MimicEditorModal.openNew());
    el("btn-empty-new-profile").addEventListener("click", () => window.MimicEditorModal.openNew());
    el("btn-quick-profile").addEventListener("click", handleQuickCreate);

    el("search-input").addEventListener("input", () => {
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => {
        state.filter.query = el("search-input").value.trim();
        state.page = 1;
        loadProfiles();
      }, 150);
    });

    el("filter-browser").addEventListener("change", () => { state.filter.browser = el("filter-browser").value || null; state.page = 1; loadProfiles(); });
    el("filter-os").addEventListener("change", () => { state.filter.os = el("filter-os").value || null; state.page = 1; loadProfiles(); });
    el("filter-proxy").addEventListener("change", () => { state.filter.proxy_protocol = el("filter-proxy").value || null; state.page = 1; loadProfiles(); });
    el("filter-sort").addEventListener("change", () => { state.filter.sort = el("filter-sort").value; state.page = 1; loadProfiles(); });

    el("btn-prev-page").addEventListener("click", () => { if (state.page > 1) { state.page--; loadProfiles(); } });
    el("btn-next-page").addEventListener("click", () => {
      const maxPage = Math.max(1, Math.ceil(state.totalMatched / state.pageSize));
      if (state.page < maxPage) { state.page++; loadProfiles(); }
    });

    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        window.MimicEditorModal.close();
        window.MimicProxiesView.closeImportModal();
      } else if (ev.key === "/" && !["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement.tagName)) {
        ev.preventDefault();
        if (state.view === "profiles") el("search-input").focus();
      }
    });
  }

  async function boot() {
    hydrateIcons();
    initTheme();
    window.MimicSidebar.init({
      onSelectFolder: (folder) => { state.filter.folder = folder; switchView("profiles", false); },
      onSelectTag: (tag) => { state.filter.tag = tag; switchView("profiles", false); },
      onInstallRuntime: handleInstallRuntime,
    });
    window.MimicProfilesView.init({
      onEdit: (id, focusProxy) => window.MimicEditorModal.openEdit(id, focusProxy),
      onToggleRun: handleToggleRun,
      onDuplicate: handleDuplicate,
      onDelete: handleDeleteProfile,
      onFilterTag: (tag) => { state.filter.tag = state.filter.tag === tag ? null : tag; state.page = 1; loadProfiles(); },
    });
    window.MimicProxiesView.init({ onChanged: loadProxies });
    window.MimicEditorModal.init({ onSaved: loadProfiles, onProxiesChanged: loadProxies });
    bindControls();

    await Promise.all([loadCatalogs(), loadProxies(), loadRuntimeStatus(), loadProfiles()]);
  }

  document.addEventListener("DOMContentLoaded", boot);
})();
