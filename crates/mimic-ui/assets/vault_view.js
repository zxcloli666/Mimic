(function () {
  const { state, el, esc, askConfirmation } = window.MimicState;
  const { iconHtml } = window.MimicIcons;
  const { invoke, showToast, copyToClipboard } = window.MimicBridge;

  let onStatusChanged = null;
  let searchTimer = null;
  const revealedIds = new Set();

  function init(callbacks) {
    onStatusChanged = callbacks.onStatusChanged;
    const bd = el("vault-modal-backdrop");
    bd.addEventListener("click", (ev) => { if (ev.target === bd) closeModal(); });
  }

  function knownProfiles() { return state.vaultProfiles.length ? state.vaultProfiles : state.profiles; }

  function profileOptionsHtml(selected, includeAll) {
    let html = includeAll
      ? '<option value=""' + (!selected ? " selected" : "") + '>Все профили</option><option value="__global__"' + (selected === "__global__" ? " selected" : "") + '>Общие</option>'
      : '<option value=""' + (!selected ? " selected" : "") + '>Общий для всех</option>';
    for (const p of knownProfiles()) html += '<option value="' + esc(p.id) + '"' + (selected === p.id ? " selected" : "") + ">" + esc(p.name) + "</option>";
    return html;
  }

  function showErr(id, msg) { const b = el(id); b.textContent = msg; b.classList.remove("hidden"); }

  async function refresh() {
    const status = await invoke("vault_status");
    state.vaultStatus = status;
    if (status.unlocked) {
      const pid = state.vaultFilter.profile_id === "__global__" ? "" : (state.vaultFilter.profile_id || null);
      state.vaultEntries = (await invoke("vault_list", {
        query: state.vaultFilter.query || null,
        profile_id: pid,
      })) || [];
    } else {
      state.vaultEntries = [];
      revealedIds.clear();
    }
    if (onStatusChanged) onStatusChanged();
    render();
  }

  function render() {
    const root = el("view-vault");
    if (!root) return;
    const vs = state.vaultStatus || { exists: false, unlocked: false, path: "", entry_count: 0 };
    if (!vs.exists) return renderCreateState(root, vs);
    if (!vs.unlocked) return renderLockedState(root, vs);
    renderUnlockedState(root, vs);
  }

  function renderAuthCard(root, ico, title, sub, path, bodyHtml) {
    root.innerHTML =
      '<div class="vault-center"><div class="vault-card">' +
        '<div class="vault-card-head"><span class="vault-card-icon">' + iconHtml(ico, 18) + '</span>' +
          '<div><h1 class="vault-card-title">' + esc(title) + '</h1><p class="vault-card-sub">' + esc(sub) + '</p></div></div>' +
        '<div class="vault-path-hint mono" title="' + esc(path) + '">' + esc(path) + '</div>' + bodyHtml + '</div></div>';
  }

  function renderCreateState(root, vs) {
    renderAuthCard(root, "key", "Хранилище KeePass (.kdbx)",
      "Локальное шифрование паролей внутри Mimic без системной связки ключей.", vs.path,
      '<form id="vault-create-form" class="form-section" novalidate>' +
        '<div class="field"><label class="field-label" for="vc-pass">Мастер-пароль</label><input id="vc-pass" class="input" type="password" autocomplete="new-password" placeholder="Минимум 4 символа"></div>' +
        '<div class="field"><label class="field-label" for="vc-repeat">Повторите мастер-пароль</label><input id="vc-repeat" class="input" type="password" autocomplete="new-password" placeholder="Повторите пароль"></div>' +
        '<div id="vc-error" class="form-error hidden"></div><button class="btn btn-primary btn-block" type="submit">Создать хранилище</button></form><hr class="vault-divider">' +
      '<form id="vault-init-import" class="form-section" novalidate><span class="section-label">Или импортировать .kdbx</span>' +
        '<div class="field"><label class="field-label" for="vi-path">Путь к файлу .kdbx</label><input id="vi-path" class="input mono" type="text" placeholder="/Users/.../passwords.kdbx"></div>' +
        '<div class="field"><label class="field-label" for="vi-pass">Пароль файла .kdbx</label><input id="vi-pass" class="input" type="password" placeholder="Пароль импортируемого файла"></div>' +
        '<div id="vi-error" class="form-error hidden"></div><button class="btn btn-secondary btn-block" type="submit">' + iconHtml("upload", 14) + '<span>Импортировать .kdbx</span></button></form>');

    el("vault-create-form").addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const pass = el("vc-pass").value;
      if (!pass || pass.length < 4) return showErr("vc-error", "Введите мастер-пароль (от 4 символов)");
      if (pass !== el("vc-repeat").value) return showErr("vc-error", "Пароли не совпадают");
      el("vc-error").classList.add("hidden");
      try { await invoke("vault_create", { master_password: pass }); showToast("Хранилище создано", "ok"); await refresh(); }
      catch (e) { showErr("vc-error", e.message); }
    });

    el("vault-init-import").addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const sourcePath = el("vi-path").value.trim(), sourcePass = el("vi-pass").value;
      if (!sourcePath || !sourcePass) return showErr("vi-error", "Укажите путь к .kdbx и пароль файла");
      el("vi-error").classList.add("hidden");
      try {
        const res = await invoke("vault_import_kdbx", { source_path: sourcePath, source_password: sourcePass, master_password: sourcePass });
        showToast("Импортировано записей: " + res.imported, "ok");
        await refresh();
      } catch (e) { showErr("vi-error", e.message); }
    });
    el("vc-pass").focus();
  }

  function renderLockedState(root, vs) {
    renderAuthCard(root, "lock", "Хранилище закрыто",
      "Введите мастер-пароль для доступа и автозаполнения в браузере.", vs.path,
      '<form id="vault-unlock-form" class="form-section" novalidate>' +
        '<div class="field"><label class="field-label" for="vu-pass">Мастер-пароль</label><input id="vu-pass" class="input" type="password" autocomplete="current-password" placeholder="Мастер-пароль"></div>' +
        '<div id="vu-error" class="form-error hidden"></div><button class="btn btn-primary btn-block" type="submit">' + iconHtml("unlock", 14) + '<span>Разблокировать</span></button></form>');

    el("vault-unlock-form").addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const pass = el("vu-pass").value;
      if (!pass) return showErr("vu-error", "Введите мастер-пароль");
      el("vu-error").classList.add("hidden");
      try { await invoke("vault_unlock", { master_password: pass }); showToast("Хранилище разблокировано", "ok"); await refresh(); }
      catch (e) { showErr("vu-error", e.message); el("vu-pass").select(); }
    });
    el("vu-pass").focus();
  }

  function renderUnlockedState(root, vs) {
    const entries = state.vaultEntries || [];
    root.innerHTML =
      '<header class="view-header">' +
        '<div class="view-title-wrap"><h1 class="view-title">Пароли</h1><span class="count-pill">' + esc(vs.entry_count) + '</span>' +
          '<span class="vault-path-hint mono" title="' + esc(vs.path) + '">' + esc(vs.path) + '</span></div>' +
        '<div class="view-actions">' +
          '<button id="btn-vault-import" class="btn btn-secondary btn-sm" type="button">' + iconHtml("upload", 13) + '<span>Импорт</span></button>' +
          '<button id="btn-vault-export" class="btn btn-secondary btn-sm" type="button">' + iconHtml("download", 13) + '<span>Экспорт</span></button>' +
          '<button id="btn-vault-lock" class="btn btn-secondary" type="button">' + iconHtml("lock", 14) + '<span>Заблокировать</span></button>' +
          '<button id="btn-vault-add" class="btn btn-primary" type="button">' + iconHtml("plus", 14) + '<span>Добавить</span></button>' +
        '</div></header>' +
      '<div class="filter-strip">' +
        '<div class="search-box"><span class="ico">' + iconHtml("search", 14) + '</span>' +
          '<input id="vault-search" class="input" type="search" value="' + esc(state.vaultFilter.query) + '" placeholder="Поиск по сервису, URL или логину..." autocomplete="off"></div>' +
        '<select id="vault-profile-filter" class="select" aria-label="Профиль">' + profileOptionsHtml(state.vaultFilter.profile_id, true) + '</select>' +
      '</div>' +
      '<div class="table-scroll"><table class="data-table"><thead><tr><th>Сервис / URL</th><th>Логин</th><th>Пароль</th><th>Профиль</th><th class="col-actions">Действия</th></tr></thead><tbody id="vault-tbody"></tbody></table>' +
        '<div id="vault-empty" class="empty-state' + (entries.length ? " hidden" : "") + '"><div class="empty-icon">' + iconHtml("key", 20) + '</div>' +
          '<p class="empty-title">Записей пока нет</p><p class="empty-desc">Добавьте пароль вручную или сохраните его прямо из браузера Mimic.</p>' +
          '<button id="btn-vault-empty-add" class="btn btn-primary btn-sm" type="button">+ Добавить запись</button></div></div>';

    const names = new Map(knownProfiles().map((p) => [p.id, p.name]));
    const frag = document.createDocumentFragment();
    for (const item of entries) frag.appendChild(buildRow(item, names));
    el("vault-tbody").appendChild(frag);

    el("btn-vault-add").addEventListener("click", () => openEntryModal(null));
    el("btn-vault-empty-add").addEventListener("click", () => openEntryModal(null));
    el("btn-vault-import").addEventListener("click", () => openTransferModal("import"));
    el("btn-vault-export").addEventListener("click", () => openTransferModal("export"));
    el("btn-vault-lock").addEventListener("click", async () => { await invoke("vault_lock"); showToast("Хранилище заблокировано"); await refresh(); });
    el("vault-search").addEventListener("input", () => {
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => { state.vaultFilter.query = el("vault-search").value.trim(); refresh(); }, 150);
    });
    el("vault-profile-filter").addEventListener("change", () => { state.vaultFilter.profile_id = el("vault-profile-filter").value; refresh(); });
  }

  function buildRow(item, names) {
    const tr = document.createElement("tr");
    const revealed = revealedIds.has(item.id);
    const profLabel = item.profile_id ? (names.get(item.profile_id) || item.profile_id.slice(0, 8)) : "Общий";
    tr.innerHTML =
      '<td><div class="profile-text"><span class="profile-name">' + esc(item.title || item.url || "Без названия") + '</span>' +
        (item.url ? '<span class="vault-url mono">' + esc(item.url) + '</span>' : "") + '</div></td>' +
      '<td><div class="vault-pass-cell"><span class="mono">' + esc(item.username || "—") + '</span>' +
        (item.username ? '<button class="icon-btn act-cu" type="button" title="Копировать логин">' + iconHtml("copy", 13) + '</button>' : "") + '</div></td>' +
      '<td><div class="vault-pass-cell"><span class="vault-secret">' + (revealed ? esc(item.password) : "••••••••") + '</span>' +
        '<button class="icon-btn act-eye" type="button" title="' + (revealed ? "Скрыть" : "Показать") + '">' + iconHtml(revealed ? "eyeOff" : "eye", 14) + '</button>' +
        '<button class="icon-btn act-cp" type="button" title="Копировать пароль">' + iconHtml("copy", 13) + '</button></div></td>' +
      '<td><span class="tag-chip">' + esc(profLabel) + '</span></td>' +
      '<td class="col-actions"><div class="row-actions">' +
        '<button class="icon-btn act-ed" type="button" title="Редактировать">' + iconHtml("edit", 14) + '</button>' +
        '<button class="icon-btn danger act-dl" type="button" title="Удалить">' + iconHtml("trash", 14) + '</button></div></td>';

    const cu = tr.querySelector(".act-cu");
    if (cu) cu.addEventListener("click", () => copyToClipboard(item.username, "Логин скопирован"));
    tr.querySelector(".act-cp").addEventListener("click", () => copyToClipboard(item.password, "Пароль скопирован"));
    tr.querySelector(".act-eye").addEventListener("click", () => { revealed ? revealedIds.delete(item.id) : revealedIds.add(item.id); render(); });
    tr.querySelector(".act-ed").addEventListener("click", () => openEntryModal(item));
    tr.querySelector(".act-dl").addEventListener("click", async () => {
      const ok = await askConfirmation("Удалить запись?", "Пароль для «" + (item.title || item.url || "записи") + "» будет удалён из .kdbx.", "Удалить");
      if (!ok) return;
      try { await invoke("vault_delete", { id: item.id }); showToast("Запись удалена"); await refresh(); }
      catch (e) { showToast(e.message, "error"); }
    });
    return tr;
  }

  function showModal(size, title, formId, bodyHtml, submitLabel) {
    const bd = el("vault-modal-backdrop");
    bd.innerHTML =
      '<section class="modal-card ' + size + '" role="dialog" aria-modal="true">' +
        '<header class="modal-head"><h2>' + esc(title) + '</h2><button id="vm-close" class="icon-btn" type="button" aria-label="Закрыть">' + iconHtml("close", 16) + '</button></header>' +
        '<form id="' + formId + '" class="modal-body" novalidate>' + bodyHtml + '<div id="vm-error" class="form-error hidden"></div></form>' +
        '<footer class="modal-foot"><div class="modal-foot-right"><button id="vm-cancel" class="btn btn-secondary" type="button">Отмена</button>' +
          '<button class="btn btn-primary" type="submit" form="' + formId + '">' + esc(submitLabel) + '</button></div></footer></section>';
    bd.classList.remove("hidden");
    bd.setAttribute("aria-hidden", "false");
    el("vm-close").addEventListener("click", closeModal);
    el("vm-cancel").addEventListener("click", closeModal);
  }

  function openEntryModal(entry) {
    const isEdit = Boolean(entry);
    showModal("modal-md", isEdit ? "Редактировать запись" : "Новая запись", "vm-form",
      '<div class="field-grid-2">' +
        '<div class="field"><label class="field-label" for="vm-title">Название</label><input id="vm-title" class="input" type="text" value="' + esc(entry ? entry.title : "") + '" placeholder="Например, GitHub"></div>' +
        '<div class="field"><label class="field-label" for="vm-profile">Профиль</label><select id="vm-profile" class="select select-full">' + profileOptionsHtml(entry && entry.profile_id ? entry.profile_id : "", false) + '</select></div>' +
      '</div>' +
      '<div class="field"><label class="field-label" for="vm-url">URL сайта</label><input id="vm-url" class="input mono" type="text" value="' + esc(entry ? entry.url : "") + '" placeholder="https://example.com/login"></div>' +
      '<div class="field"><label class="field-label" for="vm-user">Логин</label><input id="vm-user" class="input mono" type="text" value="' + esc(entry ? entry.username : "") + '" placeholder="user@example.com"></div>' +
      '<div class="field"><label class="field-label" for="vm-pass">Пароль</label><div class="vault-inline-row">' +
        '<input id="vm-pass" class="input mono" type="password" value="' + esc(entry ? entry.password : "") + '" autocomplete="new-password">' +
        '<button id="vm-toggle" class="icon-btn" type="button" title="Показать">' + iconHtml("eye", 14) + '</button>' +
        '<button id="vm-gen" class="btn btn-secondary btn-sm" type="button">Сгенерировать</button></div></div>' +
      '<div class="field"><label class="field-label" for="vm-notes">Заметки</label><textarea id="vm-notes" class="textarea" rows="3">' + esc(entry ? entry.notes : "") + '</textarea></div>',
      "Сохранить");

    el("vm-toggle").addEventListener("click", () => {
      const inp = el("vm-pass");
      inp.type = inp.type === "password" ? "text" : "password";
      el("vm-toggle").innerHTML = iconHtml(inp.type === "password" ? "eye" : "eyeOff", 14);
    });
    el("vm-gen").addEventListener("click", async () => {
      try {
        const res = await invoke("vault_generate_password", { length: 20, include_symbols: true });
        el("vm-pass").value = res.password || "";
        el("vm-pass").type = "text";
        el("vm-toggle").innerHTML = iconHtml("eyeOff", 14);
      } catch (e) { showToast(e.message, "error"); }
    });
    el("vm-form").addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const title = el("vm-title").value.trim();
      const url = el("vm-url").value.trim();
      if (!title && !url) return showErr("vm-error", "Укажите название или URL сайта");
      try {
        await invoke("vault_save", {
          id: entry ? entry.id : null,
          title: title || url,
          url,
          username: el("vm-user").value.trim(),
          password: el("vm-pass").value,
          notes: el("vm-notes").value,
          profile_id: el("vm-profile").value || null,
        });
        closeModal();
        showToast(isEdit ? "Запись обновлена" : "Запись сохранена", "ok");
        await refresh();
      } catch (e) { showErr("vm-error", e.message); }
    });
    el("vm-title").focus();
  }

  function openTransferModal(mode) {
    const isImp = mode === "import";
    showModal("modal-sm", isImp ? "Импорт .kdbx" : "Экспорт .kdbx", "vt-form",
      '<div class="field"><label class="field-label" for="vt-path">' + (isImp ? "Путь к файлу .kdbx" : "Куда сохранить .kdbx") + '</label><input id="vt-path" class="input mono" type="text" placeholder="/Users/.../backup.kdbx"></div>' +
      (isImp ? '<div class="field"><label class="field-label" for="vt-pass">Пароль импортируемого файла</label><input id="vt-pass" class="input" type="password"></div>' : ""),
      isImp ? "Импортировать" : "Экспортировать");

    el("vt-form").addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const path = el("vt-path").value.trim();
      if (!path) return showErr("vm-error", "Укажите путь к файлу");
      try {
        if (isImp) {
          const res = await invoke("vault_import_kdbx", { source_path: path, source_password: el("vt-pass").value });
          closeModal();
          showToast("Импортировано записей: " + res.imported, "ok");
          await refresh();
        } else {
          await invoke("vault_export_kdbx", { dest_path: path });
          closeModal();
          showToast("Хранилище экспортировано", "ok");
        }
      } catch (e) { showErr("vm-error", e.message); }
    });
    el("vt-path").focus();
  }

  function closeModal() {
    const bd = el("vault-modal-backdrop");
    if (!bd) return;
    bd.classList.add("hidden");
    bd.setAttribute("aria-hidden", "true");
    bd.innerHTML = "";
  }

  window.MimicVaultView = { init, refresh, render, closeModal };
})();
