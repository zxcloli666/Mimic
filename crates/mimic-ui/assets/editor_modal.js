(function () {
  const { state, el, esc, matchScreenPresetId, buildSelectOpts, renderCheckBadge, askConfirmation } = window.MimicState;
  const { iconHtml } = window.MimicIcons;
  const { invoke, showToast, osLabel, protoLabel, parseProxyLocal } = window.MimicBridge;

  const DIRECT = { protocol: "Direct", host: "", port: 0, username: null, password: null, tls_mitm: true };
  let draft = null, isEditing = false, proxyMode = "direct", selectedPresetId = "";
  let advancedOpen = false, proxyCheckState = null, onSaved = null, onProxiesChanged = null;

  function init(callbacks) {
    onSaved = callbacks.onSaved; onProxiesChanged = callbacks.onProxiesChanged;
    el("btn-close-editor").addEventListener("click", close);
    el("btn-cancel-editor").addEventListener("click", close);
    el("btn-delete-profile").addEventListener("click", handleDelete);
    el("editor-form").addEventListener("submit", handleSubmit);
    el("editor-backdrop").addEventListener("click", (ev) => { if (ev.target === el("editor-backdrop")) close(); });
  }

  async function openNew() {
    isEditing = false; advancedOpen = false; proxyMode = "direct"; selectedPresetId = ""; proxyCheckState = null;
    try {
      const fp = await invoke("generate_fingerprint", { browser: "Chrome", os: "MacOs" });
      draft = { id: "", name: "", folder: state.filter.folder || null, tags: state.filter.tag ? [state.filter.tag] : [], notes: "", engine: "Chromium", proxy: Object.assign({}, DIRECT), fingerprint: fp, created_at: 0, updated_at: 0, last_launched_at: null };
      showModal("Новый профиль", false);
    } catch (err) { showToast(err.message, "error"); }
  }

  async function openEdit(id, focusProxy) {
    isEditing = true; advancedOpen = false; proxyCheckState = null;
    try {
      draft = await invoke("get_profile", { id }); detectProxyMode();
      showModal("Редактирование профиля", true);
      if (focusProxy && el("ed-proxy-section")) el("ed-proxy-section").scrollIntoView({ behavior: "smooth", block: "nearest" });
    } catch (err) { showToast(err.message, "error"); }
  }

  function detectProxyMode() {
    const p = draft.proxy;
    if (!p || p.protocol === "Direct" || !p.host) { proxyMode = "direct"; selectedPresetId = ""; return; }
    const match = state.proxies.find((x) => x.config && x.config.protocol === p.protocol && x.config.host === p.host && x.config.port === p.port);
    proxyMode = match ? "saved" : "manual"; selectedPresetId = match ? match.id : "";
  }

  function showModal(title, showDelete) {
    el("editor-title").textContent = title;
    el("btn-delete-profile").classList.toggle("hidden", !showDelete);
    renderForm();
    if (el("editor-form")) el("editor-form").scrollTop = 0;
    el("editor-backdrop").classList.remove("hidden");
    el("editor-backdrop").setAttribute("aria-hidden", "false");
    if (el("ed-name")) el("ed-name").focus();
  }

  function close() { el("editor-backdrop").classList.add("hidden"); el("editor-backdrop").setAttribute("aria-hidden", "true"); draft = null; }

  function fpSummaryText(fp) {
    const ver = fp.browser_version ? " " + fp.browser_version.split(".")[0] : "";
    const scr = fp.screen ? fp.screen.width + "×" + fp.screen.height : "";
    return fp.target_browser + ver + " · " + osLabel(fp.target_os) + " · " + scr + " · " + fp.timezone;
  }

  function updateFpPreview() {
    if (!draft) return;
    if (el("ed-fp-summary")) el("ed-fp-summary").textContent = fpSummaryText(draft.fingerprint);
    if (el("ed-fp-locale")) el("ed-fp-locale").textContent = draft.fingerprint.locale || "";
  }

  function renderForm() {
    const fp = draft.fingerprint;
    const cats = state.catalogs;
    const bInfo = (cats.browsers || []).find((b) => b.id === fp.target_browser);
    const allowedOs = bInfo && bInfo.supported_os ? bInfo.supported_os : ["MacOs", "Windows", "Linux"];
    const formEl = el("editor-form");
    const prevScroll = formEl ? formEl.scrollTop : 0;

    const browsersHtml = (cats.browsers || []).map((b) =>
      '<button type="button" class="choice-btn' + (fp.target_browser === b.id ? " active" : "") + '" data-browser="' + esc(b.id) + '">' + iconHtml(b.id, 15) + "<span>" + esc(b.label) + "</span></button>"
    ).join("");

    const osHtml = (cats.operating_systems || []).map((o) =>
      '<button type="button" class="choice-btn' + (fp.target_os === o.id ? " active" : "") + '" data-os="' + esc(o.id) + '"' + (!allowedOs.includes(o.id) ? " disabled" : "") + ">" + iconHtml(o.id, 15) + "<span>" + esc(o.label) + "</span></button>"
    ).join("");

    formEl.innerHTML =
      '<div id="ed-error" class="form-error hidden"></div>' +
      '<div class="field-grid-3">' +
        '<label class="field"><span class="field-label">Название профиля</span><input id="ed-name" class="input" type="text" value="' + esc(draft.name) + '" placeholder="Автоназвание, если пусто"></label>' +
        '<label class="field"><span class="field-label">Папка</span><input id="ed-folder" class="input" type="text" value="' + esc(draft.folder || "") + '" placeholder="Необязательно"></label>' +
        '<label class="field"><span class="field-label">Теги</span><input id="ed-tags" class="input" type="text" value="' + esc((draft.tags || []).join(", ")) + '" placeholder="через запятую"></label>' +
      "</div>" +
      '<div class="form-section">' +
        '<div class="section-label-row"><span class="section-label">Браузер и ОС</span><button id="ed-regen" class="btn btn-ghost btn-sm" type="button">' + iconHtml("refresh", 13) + "<span>Новый отпечаток</span></button></div>" +
        '<div class="choice-grid">' + browsersHtml + '</div><div class="choice-grid choice-grid-3">' + osHtml + "</div>" +
        '<div class="field-grid-2">' +
          '<label class="field"><span class="field-label">Язык</span><select id="ed-locale" class="select select-full">' + buildSelectOpts(cats.locale_presets, fp.locale) + "</select></label>" +
          '<div class="field"><label class="field-label" for="ed-timezone">Часовой пояс</label><div class="field-inline">' +
            '<select id="ed-timezone" class="select select-full">' + buildSelectOpts(cats.timezone_presets, fp.timezone) + "</select>" +
            '<button id="ed-tz-map" class="btn btn-secondary btn-sm" type="button" title="Выбрать город на карте">' + iconHtml("globe", 13) + "<span>Карта</span></button>" +
          "</div></div>" +
        "</div>" +
        '<button id="ed-fp-preview" type="button" class="fp-preview' + (advancedOpen ? " open" : "") + '" aria-expanded="' + (advancedOpen ? "true" : "false") + '" title="Расширенные параметры">' +
          '<span class="fp-preview-text">' + iconHtml(fp.target_browser, 14) + '<span id="ed-fp-summary">' + esc(fpSummaryText(fp)) + "</span></span>" +
          '<span class="fp-preview-meta"><span id="ed-fp-locale" class="mono">' + esc(fp.locale) + '</span><span class="disclosure-chevron">' + iconHtml("chevron", 14) + "</span></span>" +
        "</button>" +
      "</div>" +
      '<div id="ed-proxy-section" class="form-section">' +
        '<div class="section-label-row"><span class="section-label">Прокси</span></div>' +
        '<div class="segmented">' + segBtn("direct", "Без прокси") + segBtn("saved", "Из сохранённых") + segBtn("manual", "Указать вручную") + "</div>" +
        renderProxyPanel() +
      "</div>" +
      renderAdvanced();

    formEl.scrollTop = prevScroll;
    bindFormEvents();
  }

  function segBtn(mode, label) {
    return '<button type="button" class="seg-btn' + (proxyMode === mode ? " active" : "") + '" data-proxy-mode="' + mode + '">' + label + "</button>";
  }

  function renderProxyPanel() {
    if (proxyMode === "direct") return "";
    const badge = renderCheckBadge(proxyCheckState);
    if (proxyMode === "saved") {
      const opts = state.proxies.length
        ? '<option value="">Выберите прокси...</option>' + state.proxies.map((p) =>
            '<option value="' + esc(p.id) + '"' + (p.id === selectedPresetId ? " selected" : "") + ">" + esc(protoLabel(p.config.protocol) + " · " + p.config.host + ":" + p.config.port + (p.name ? " (" + p.name + ")" : "")) + "</option>"
          ).join("")
        : '<option value="">Нет сохранённых прокси — добавьте в разделе «Прокси»</option>';
      return '<div class="proxy-panel"><select id="ed-proxy-preset" class="select select-full">' + opts + '</select><div class="proxy-check-row"><button id="ed-check-proxy" class="btn btn-secondary btn-sm" type="button">' + iconHtml("check", 13) + "<span>Проверить</span></button>" + badge + "</div></div>";
    }
    const p = draft.proxy || {};
    const pr = p.protocol && p.protocol !== "Direct" ? p.protocol : "Socks5";
    return '<div class="proxy-panel">' +
      '<div class="proxy-paste-row"><span class="field-label">Быстрая вставка (любой формат)</span><input id="ed-proxy-paste" class="input mono" type="text" placeholder="socks5://user:pass@host:port или host:port:user:pass" autocomplete="off"></div>' +
      '<div class="field-grid-proxy">' +
        '<label class="field"><span class="field-label">Протокол</span><select id="ed-proxy-proto" class="select select-full"><option value="Socks5"' + (pr === "Socks5" ? " selected" : "") + '>SOCKS5</option><option value="Http"' + (pr === "Http" ? " selected" : "") + '>HTTP</option><option value="Https"' + (pr === "Https" ? " selected" : "") + '>HTTPS</option></select></label>' +
        '<label class="field"><span class="field-label">Хост</span><input id="ed-proxy-host" class="input mono" type="text" value="' + esc(p.host || "") + '" placeholder="127.0.0.1"></label>' +
        '<label class="field"><span class="field-label">Порт</span><input id="ed-proxy-port" class="input mono" type="number" min="1" max="65535" value="' + esc(p.port || "") + '" placeholder="1080"></label>' +
      "</div>" +
      '<div class="field-grid-2">' +
        '<label class="field"><span class="field-label">Логин</span><input id="ed-proxy-user" class="input" type="text" value="' + esc(p.username || "") + '" placeholder="Необязательно"></label>' +
        '<label class="field"><span class="field-label">Пароль</span><input id="ed-proxy-pass" class="input" type="password" value="' + esc(p.password || "") + '" placeholder="Необязательно"></label>' +
      "</div>" +
      '<div class="proxy-check-row"><div class="proxy-check-actions"><button id="ed-check-proxy" class="btn btn-secondary btn-sm" type="button">' + iconHtml("check", 13) + '<span>Проверить</span></button><button id="ed-save-pool" class="btn btn-ghost btn-sm" type="button">Сохранить в список</button></div>' + badge + "</div></div>";
  }

  function renderAdvanced() {
    const fp = draft.fingerprint;
    const c = state.catalogs;
    const scrId = matchScreenPresetId(c.screen_presets, fp.screen);
    return '<div id="ed-advanced" class="disclosure' + (advancedOpen ? " open" : "") + '">' +
      '<button id="ed-adv-toggle" class="disclosure-toggle" type="button"><span class="disclosure-toggle-left">' + iconHtml("sliders", 14) + '<span>Расширенные параметры</span></span><span class="disclosure-chevron">' + iconHtml("chevron", 15) + "</span></button>" +
      '<div class="disclosure-body' + (advancedOpen ? "" : " hidden") + '">' +
        '<div class="field-grid-2">' +
          '<label class="field"><span class="field-label">Экран</span><select id="ed-screen" class="select select-full">' + buildSelectOpts(c.screen_presets, scrId, fp.screen ? fp.screen.width + "×" + fp.screen.height : null) + "</select></label>" +
          '<label class="field"><span class="field-label">WebRTC</span><select id="ed-webrtc" class="select select-full">' + buildSelectOpts(c.webrtc_modes, fp.webrtc) + "</select></label>" +
        "</div>" +
        '<div class="field-grid-2">' +
          '<label class="switch-row"><span class="switch-label">Защита Canvas</span><input id="ed-canvas" class="switch-input" type="checkbox"' + (fp.canvas_noise !== "Off" ? " checked" : "") + "></label>" +
          '<label class="switch-row"><span class="switch-label">Защита Audio</span><input id="ed-audio" class="switch-input" type="checkbox"' + (fp.audio_noise !== "Off" ? " checked" : "") + "></label>" +
        "</div>" +
        '<label class="field"><span class="field-label">Заметки</span><textarea id="ed-notes" class="textarea" rows="2" placeholder="Заметки по профилю">' + esc(draft.notes || "") + "</textarea></label>" +
      "</div></div>";
  }

  function syncDraftFromDom() {
    if (!draft) return;
    if (el("ed-name")) draft.name = el("ed-name").value.trim();
    if (el("ed-folder")) draft.folder = el("ed-folder").value.trim() || null;
    if (el("ed-tags")) draft.tags = el("ed-tags").value.split(",").map((t) => t.trim()).filter(Boolean);
    if (el("ed-notes")) draft.notes = el("ed-notes").value;

    if (proxyMode === "direct") draft.proxy = Object.assign({}, DIRECT);
    else if (proxyMode === "saved") {
      const preset = state.proxies.find((p) => p.id === selectedPresetId);
      draft.proxy = preset ? Object.assign({}, preset.config) : Object.assign({}, DIRECT);
    } else if (el("ed-proxy-host")) {
      draft.proxy = { protocol: el("ed-proxy-proto").value, host: el("ed-proxy-host").value.trim(), port: Number(el("ed-proxy-port").value || 0), username: el("ed-proxy-user").value.trim() || null, password: el("ed-proxy-pass").value || null, tls_mitm: true };
    }
    if (el("ed-screen")) {
      const sp = (state.catalogs.screen_presets || []).find((s) => s.id === el("ed-screen").value);
      if (sp) draft.fingerprint.screen = { width: sp.width, height: sp.height, avail_width: sp.avail_width, avail_height: sp.avail_height, color_depth: sp.color_depth, pixel_ratio: sp.pixel_ratio };
    }
    if (el("ed-timezone")) draft.fingerprint.timezone = el("ed-timezone").value;
    if (el("ed-locale")) applyLocale(el("ed-locale").value);
    if (el("ed-webrtc")) draft.fingerprint.webrtc = el("ed-webrtc").value;
    if (el("ed-canvas")) draft.fingerprint.canvas_noise = el("ed-canvas").checked ? "Deterministic" : "Off";
    if (el("ed-audio")) draft.fingerprint.audio_noise = el("ed-audio").checked ? "Deterministic" : "Off";
  }

  function applyLocale(locale) {
    draft.fingerprint.locale = locale;
    const lp = (state.catalogs.locale_presets || []).find((l) => l.id === locale);
    if (lp && lp.accept_language) draft.fingerprint.accept_language = lp.accept_language;
  }

  function toggleAdvanced() {
    syncDraftFromDom(); advancedOpen = !advancedOpen; renderForm();
    if (advancedOpen && el("ed-advanced")) el("ed-advanced").scrollIntoView({ behavior: "smooth", block: "nearest" });
  }

  function openTimezoneMap() {
    if (!window.MimicTzMap || !draft) return;
    syncDraftFromDom();
    window.MimicTzMap.open({
      timezone: draft.fingerprint.timezone, locale: draft.fingerprint.locale,
      onSelect: ({ timezone, locale }) => {
        if (timezone) draft.fingerprint.timezone = timezone;
        if (locale) applyLocale(locale);
        renderForm();
      },
    });
  }

  function bindFormEvents() {
    const form = el("editor-form");
    form.querySelectorAll("[data-browser]").forEach((b) => b.addEventListener("click", () => selectEnv(b.dataset.browser, draft.fingerprint.target_os)));
    form.querySelectorAll("[data-os]").forEach((o) => o.addEventListener("click", () => selectEnv(draft.fingerprint.target_browser, o.dataset.os)));
    form.querySelectorAll("[data-proxy-mode]").forEach((s) => s.addEventListener("click", () => {
      syncDraftFromDom();
      proxyMode = s.dataset.proxyMode;
      proxyCheckState = null;
      if (proxyMode === "manual" && (!draft.proxy || draft.proxy.protocol === "Direct")) {
        draft.proxy = { protocol: "Socks5", host: "", port: 0, username: null, password: null, tls_mitm: true };
      }
      renderForm();
    }));

    if (el("ed-regen")) el("ed-regen").addEventListener("click", () => selectEnv(draft.fingerprint.target_browser, draft.fingerprint.target_os));
    if (el("ed-tz-map")) el("ed-tz-map").addEventListener("click", openTimezoneMap);
    ["ed-locale", "ed-timezone", "ed-screen"].forEach((id) => { if (el(id)) el(id).addEventListener("change", () => { syncDraftFromDom(); updateFpPreview(); }); });
    ["ed-adv-toggle", "ed-fp-preview"].forEach((id) => { if (el(id)) el(id).addEventListener("click", toggleAdvanced); });
    if (el("ed-proxy-preset")) el("ed-proxy-preset").addEventListener("change", () => { selectedPresetId = el("ed-proxy-preset").value; proxyCheckState = null; syncDraftFromDom(); renderForm(); });
    if (el("ed-proxy-paste")) el("ed-proxy-paste").addEventListener("input", () => {
      const parsed = parseProxyLocal(el("ed-proxy-paste").value, el("ed-proxy-proto").value);
      if (!parsed) return;
      el("ed-proxy-proto").value = parsed.protocol; el("ed-proxy-host").value = parsed.host; el("ed-proxy-port").value = String(parsed.port);
      el("ed-proxy-user").value = parsed.username || ""; el("ed-proxy-pass").value = parsed.password || "";
      proxyCheckState = null;
    });
    if (el("ed-check-proxy")) el("ed-check-proxy").addEventListener("click", handleCheckProxy);
    if (el("ed-save-pool")) el("ed-save-pool").addEventListener("click", handleSaveToPool);
  }

  async function selectEnv(browser, os) {
    syncDraftFromDom();
    const bInfo = (state.catalogs.browsers || []).find((b) => b.id === browser);
    const nextOs = bInfo && bInfo.supported_os && !bInfo.supported_os.includes(os) ? bInfo.supported_os[0] : os;
    try { draft.fingerprint = await invoke("generate_fingerprint", { browser, os: nextOs }); renderForm(); }
    catch (err) { showError(err.message); }
  }

  async function handleCheckProxy() {
    syncDraftFromDom();
    if (!draft.proxy || draft.proxy.protocol === "Direct" || !draft.proxy.host || !draft.proxy.port) { showError("Укажите хост и порт прокси для проверки"); return; }
    proxyCheckState = { pending: true };
    renderForm();
    try { proxyCheckState = await invoke("check_proxy", { config: draft.proxy }); }
    catch (err) { proxyCheckState = { ok: false, message: err.message }; }
    renderForm();
  }

  async function handleSaveToPool() {
    syncDraftFromDom();
    if (!draft.proxy || !draft.proxy.host || !draft.proxy.port) { showError("Укажите хост и порт прокси"); return; }
    try { await invoke("save_proxy", { config: draft.proxy }); showToast("Прокси сохранён в список", "ok"); if (onProxiesChanged) await onProxiesChanged(); }
    catch (err) { showError(err.message); }
  }

  async function handleSubmit(ev) {
    ev.preventDefault(); syncDraftFromDom();
    if (!draft.name) draft.name = draft.fingerprint.target_browser + " " + osLabel(draft.fingerprint.target_os) + " #" + (state.totalAll + 1);
    if (proxyMode === "saved" && !selectedPresetId) { showError("Выберите прокси из списка или переключите режим на «Без прокси»"); return; }
    if (proxyMode === "manual" && (!draft.proxy.host || !draft.proxy.port)) { showError("Укажите хост и порт прокси"); return; }
    try {
      await invoke("save_profile", { profile: draft }); close();
      showToast(isEditing ? "Профиль обновлён" : "Профиль создан", "ok");
      if (onSaved) await onSaved();
    } catch (err) { showError(err.message); }
  }

  async function handleDelete() {
    if (!draft || !draft.id) return;
    if (!(await askConfirmation("Удалить профиль?", "Профиль «" + draft.name + "» и его данные будут удалены без возможности восстановления.", "Удалить"))) return;
    try { await invoke("delete_profile", { id: draft.id }); close(); showToast("Профиль удалён"); if (onSaved) await onSaved(); }
    catch (err) { showError(err.message); }
  }

  function showError(msg) { const box = el("ed-error"); if (box) { box.textContent = msg; box.classList.remove("hidden"); } }

  window.MimicEditorModal = { init, openNew, openEdit, close };
})();
