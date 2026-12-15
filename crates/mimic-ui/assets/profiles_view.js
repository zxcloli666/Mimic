(function () {
  const { state, el, esc } = window.MimicState;
  const { iconHtml } = window.MimicIcons;
  const { osLabel, protoLabel } = window.MimicBridge;

  let handlers = {};

  function init(cb) {
    handlers = cb;
  }

  function hasActiveFilters() {
    const f = state.filter;
    return Boolean(f.query || f.folder || f.tag || f.browser || f.os || f.proxy_protocol);
  }

  function headingText() {
    if (state.onlyRunning) return "Запущенные";
    if (state.filter.folder) return "Папка: " + state.filter.folder;
    if (state.filter.tag) return "Тег: " + state.filter.tag;
    return "Профили";
  }

  function render() {
    el("profiles-heading").textContent = headingText();
    el("profiles-count").textContent = String(state.totalMatched);
    el("btn-reset-filters").classList.toggle("hidden", !hasActiveFilters());

    const tbody = el("profiles-tbody");
    const empty = el("profiles-empty");

    if (!state.profiles.length) {
      tbody.innerHTML = "";
      empty.classList.remove("hidden");
      renderPagination();
      return;
    }

    empty.classList.add("hidden");
    const frag = document.createDocumentFragment();
    for (const item of state.profiles) {
      frag.appendChild(buildRow(item));
    }
    tbody.innerHTML = "";
    tbody.appendChild(frag);
    renderPagination();
  }

  function buildRow(item) {
    const tr = document.createElement("tr");

    const tdProfile = document.createElement("td");
    const folderHtml = item.folder
      ? '<span class="profile-sub">' + iconHtml("folder", 12) + esc(item.folder) + "</span>"
      : '<span class="profile-sub">' + esc(item.timezone || "") + "</span>";
    tdProfile.innerHTML =
      '<div class="profile-cell">' +
        '<span class="dot ' + (item.running ? "green" : "") + '" title="' + (item.running ? "Запущен" : "Остановлен") + '"></span>' +
        '<div class="profile-text">' +
          '<span class="profile-name">' + esc(item.name) + "</span>" +
          folderHtml +
        "</div>" +
      "</div>";
    tdProfile.style.cursor = "pointer";
    tdProfile.addEventListener("click", () => handlers.onEdit(item.id));
    tr.appendChild(tdProfile);

    const tdEnv = document.createElement("td");
    const ver = item.browser_version ? " " + esc(item.browser_version.split(".")[0]) : "";
    tdEnv.innerHTML =
      '<div class="env-cell">' +
        '<span class="env-part">' + iconHtml(item.target_browser, 14) + esc(item.target_browser) + ver + "</span>" +
        '<span class="env-sep">·</span>' +
        '<span class="env-part">' + iconHtml(item.target_os, 14) + esc(osLabel(item.target_os)) + "</span>" +
      "</div>";
    tr.appendChild(tdEnv);

    const tdProxy = document.createElement("td");
    const proxyBtn = document.createElement("button");
    proxyBtn.type = "button";
    const isDirect = !item.proxy_protocol || item.proxy_protocol === "Direct";
    proxyBtn.className = "proxy-pill" + (isDirect ? " direct" : "");
    proxyBtn.title = isDirect ? "Настроить прокси" : "Редактировать или проверить прокси";
    if (isDirect) {
      proxyBtn.innerHTML = iconHtml("globe", 13) + "<span>Прямое</span>";
    } else {
      const lock = item.proxy_has_auth ? iconHtml("lock", 12) : "";
      proxyBtn.innerHTML =
        '<span class="proxy-proto">' + esc(protoLabel(item.proxy_protocol)) + "</span>" +
        '<span class="proxy-addr mono">' + esc(item.proxy_host) + ":" + esc(item.proxy_port) + "</span>" +
        lock;
    }
    proxyBtn.addEventListener("click", () => handlers.onEdit(item.id, true));
    tdProxy.appendChild(proxyBtn);
    tr.appendChild(tdProxy);

    const tdTags = document.createElement("td");
    const tagRow = document.createElement("div");
    tagRow.className = "tag-row";
    for (const tag of (item.tags || []).slice(0, 3)) {
      const chip = document.createElement("button");
      chip.type = "button";
      chip.className = "tag-chip clickable" + (state.filter.tag === tag ? " active" : "");
      chip.textContent = tag;
      chip.addEventListener("click", () => handlers.onFilterTag(tag));
      tagRow.appendChild(chip);
    }
    if ((item.tags || []).length > 3) {
      const more = document.createElement("span");
      more.className = "tag-chip";
      more.textContent = "+" + (item.tags.length - 3);
      tagRow.appendChild(more);
    }
    tdTags.appendChild(tagRow);
    tr.appendChild(tdTags);

    const tdAct = document.createElement("td");
    tdAct.className = "col-actions";
    const actions = document.createElement("div");
    actions.className = "row-actions";

    const runBtn = document.createElement("button");
    runBtn.type = "button";
    runBtn.className = item.running ? "btn btn-stop" : "btn btn-run";
    runBtn.innerHTML = item.running
      ? iconHtml("stop", 11) + "<span>Стоп</span>"
      : iconHtml("play", 11) + "<span>Запустить</span>";
    runBtn.addEventListener("click", () => handlers.onToggleRun(item));
    actions.appendChild(runBtn);

    actions.appendChild(actionIcon("edit", "Редактировать", () => handlers.onEdit(item.id)));
    actions.appendChild(actionIcon("copy", "Дублировать", () => handlers.onDuplicate(item.id)));
    actions.appendChild(actionIcon("trash", "Удалить", () => handlers.onDelete(item), true));

    tdAct.appendChild(actions);
    tr.appendChild(tdAct);
    return tr;
  }

  function actionIcon(name, title, onClick, isDanger) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "icon-btn" + (isDanger ? " danger" : "");
    btn.title = title;
    btn.setAttribute("aria-label", title);
    btn.innerHTML = iconHtml(name, 14);
    btn.addEventListener("click", onClick);
    return btn;
  }

  function renderPagination() {
    const total = state.totalMatched;
    const totalPages = Math.max(1, Math.ceil(total / state.pageSize));
    const from = total === 0 ? 0 : (state.page - 1) * state.pageSize + 1;
    const to = Math.min(total, state.page * state.pageSize);
    el("page-summary").textContent = "Показано " + from + "–" + to + " из " + total;
    el("page-indicator").textContent = state.page + " / " + totalPages;
    el("btn-prev-page").disabled = state.page <= 1;
    el("btn-next-page").disabled = state.page >= totalPages;
  }

  window.MimicProfilesView = { init, render };
})();
