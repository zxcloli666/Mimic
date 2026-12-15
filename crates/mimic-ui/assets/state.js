(function () {
  const DEFAULT_CATALOGS = {
    browsers: [
      { id: "Chrome", label: "Chrome", supported_os: ["MacOs", "Windows", "Linux"] },
      { id: "Safari", label: "Safari", supported_os: ["MacOs"] },
      { id: "Edge", label: "Edge", supported_os: ["Windows", "MacOs", "Linux"] },
      { id: "Firefox", label: "Firefox", supported_os: ["Windows", "MacOs", "Linux"] },
    ],
    operating_systems: [
      { id: "MacOs", label: "macOS" },
      { id: "Windows", label: "Windows" },
      { id: "Linux", label: "Linux" },
    ],
    screen_presets: [
      { id: "1920x1080@1", label: "1920×1080 (Full HD)", width: 1920, height: 1080, avail_width: 1920, avail_height: 1040, color_depth: 24, pixel_ratio: "1" },
      { id: "1440x900@2", label: "1440×900 (MacBook)", width: 1440, height: 900, avail_width: 1440, avail_height: 875, color_depth: 24, pixel_ratio: "2" },
      { id: "1512x982@2", label: "1512×982 (MacBook Pro 14)", width: 1512, height: 982, avail_width: 1512, avail_height: 944, color_depth: 30, pixel_ratio: "2" },
      { id: "2560x1440@1", label: "2560×1440 (QHD)", width: 2560, height: 1440, avail_width: 2560, avail_height: 1400, color_depth: 24, pixel_ratio: "1" },
      { id: "1366x768@1", label: "1366×768 (Ноутбук)", width: 1366, height: 768, avail_width: 1366, avail_height: 728, color_depth: 24, pixel_ratio: "1" },
    ],
    timezone_presets: [
      { id: "Europe/Moscow", label: "Москва (UTC+3)", offset: "UTC+3", city: "Москва", country: "Россия", lat: 55.75, lon: 37.62, default_locale: "ru-RU", region: "cis" },
      { id: "Europe/Berlin", label: "Берлин (UTC+1)", offset: "UTC+1", city: "Берлин", country: "Германия", lat: 52.52, lon: 13.4, default_locale: "de-DE", region: "europe" },
      { id: "Europe/London", label: "Лондон (UTC+0)", offset: "UTC+0", city: "Лондон", country: "Великобритания", lat: 51.51, lon: -0.13, default_locale: "en-GB", region: "europe" },
      { id: "America/New_York", label: "Нью-Йорк (UTC-5)", offset: "UTC-5", city: "Нью-Йорк", country: "США", lat: 40.71, lon: -74.01, default_locale: "en-US", region: "americas" },
      { id: "America/Los_Angeles", label: "Лос-Анджелес (UTC-8)", offset: "UTC-8", city: "Лос-Анджелес", country: "США", lat: 34.05, lon: -118.24, default_locale: "en-US", region: "americas" },
      { id: "Asia/Tokyo", label: "Токио (UTC+9)", offset: "UTC+9", city: "Токио", country: "Япония", lat: 35.68, lon: 139.69, default_locale: "ja-JP", region: "asia" },
    ],
    locale_presets: [
      { id: "ru-RU", label: "Русский (ru-RU)", accept_language: "ru-RU,ru;q=0.9,en-US;q=0.8,en;q=0.7" },
      { id: "en-US", label: "English US (en-US)", accept_language: "en-US,en;q=0.9" },
      { id: "en-GB", label: "English UK (en-GB)", accept_language: "en-GB,en;q=0.9" },
      { id: "de-DE", label: "Deutsch (de-DE)", accept_language: "de-DE,de;q=0.9,en;q=0.8" },
      { id: "fr-FR", label: "Français (fr-FR)", accept_language: "fr-FR,fr;q=0.9,en;q=0.8" },
    ],
    webrtc_modes: [
      { id: "ProxyOnly", label: "Только через прокси" },
      { id: "Disabled", label: "Отключён" },
      { id: "PublicOnly", label: "Публичный IP" },
    ],
  };

  const state = {
    view: "profiles",
    onlyRunning: false,
    page: 1,
    pageSize: 50,
    totalMatched: 0,
    totalAll: 0,
    runningIds: [],
    folders: [],
    tags: [],
    profiles: [],
    proxies: [],
    proxyChecks: {},
    vaultStatus: { exists: false, unlocked: false, path: "", entry_count: 0 },
    vaultEntries: [],
    vaultProfiles: [],
    vaultFilter: { query: "", profile_id: "" },
    runtime: { state: "not_installed" },
    catalogs: DEFAULT_CATALOGS,
    filter: { query: "", folder: null, tag: null, browser: null, os: null, proxy_protocol: null, sort: "Recent" },
  };

  function el(id) {
    return document.getElementById(id);
  }

  function esc(value) {
    return String(value ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function matchScreenPresetId(presets, screen) {
    if (!screen) return "";
    const list = presets || [];
    const ratio = Number(screen.pixel_ratio || 1);
    const exact = list.find((s) => s.width === screen.width && s.height === screen.height && Number(s.pixel_ratio || 1) === ratio);
    if (exact) return exact.id;
    const bySize = list.find((s) => s.width === screen.width && s.height === screen.height);
    if (bySize) return bySize.id;
    return screen.width + "x" + screen.height;
  }

  function buildSelectOpts(list, current, fallbackLabel) {
    const items = list || [];
    let found = false;
    let html = items.map((item) => {
      if (item.id === current) found = true;
      return '<option value="' + esc(item.id) + '"' + (item.id === current ? " selected" : "") + ">" + esc(item.label) + "</option>";
    }).join("");
    if (current && !found) {
      html = '<option value="' + esc(current) + '" selected>' + esc(fallbackLabel || current) + "</option>" + html;
    }
    return html;
  }

  function renderCheckBadge(check) {
    if (!check) return "";
    if (check.pending) return '<span class="status-pill">Проверка...</span>';
    if (check.ok) {
      const ip = check.external_ip ? esc(check.external_ip) + " · " : "";
      return '<span class="status-pill ok mono">' + ip + esc(check.latency_ms) + " мс</span>";
    }
    return '<span class="status-pill err">' + esc(check.message || "Ошибка") + "</span>";
  }

  function isDarkActive() {
    const explicit = document.documentElement.getAttribute("data-theme");
    if (explicit === "dark") return true;
    if (explicit === "light") return false;
    return window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches;
  }

  function updateThemeIcon() {
    const btn = el("btn-theme-toggle");
    if (!btn) return;
    const dark = isDarkActive();
    btn.innerHTML = window.MimicIcons.iconHtml(dark ? "sun" : "moon", 15);
    btn.title = dark ? "Светлая тема" : "Тёмная тема";
  }

  function initTheme() {
    let saved = null;
    try { saved = localStorage.getItem("mimic-theme"); } catch {}
    if (saved === "dark" || saved === "light") {
      document.documentElement.setAttribute("data-theme", saved);
    }
    updateThemeIcon();
  }

  function toggleTheme() {
    const next = isDarkActive() ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", next);
    try { localStorage.setItem("mimic-theme", next); } catch {}
    updateThemeIcon();
  }

  function askConfirmation(title, message, okLabel) {
    return new Promise((resolve) => {
      const backdrop = el("confirm-backdrop");
      const btnOk = el("confirm-ok");
      const btnCancel = el("confirm-cancel");
      el("confirm-title").textContent = title;
      el("confirm-message").textContent = message;
      btnOk.textContent = okLabel || "Подтвердить";
      backdrop.classList.remove("hidden");
      backdrop.setAttribute("aria-hidden", "false");

      function finish(result) {
        backdrop.classList.add("hidden");
        backdrop.setAttribute("aria-hidden", "true");
        btnOk.removeEventListener("click", onOk);
        btnCancel.removeEventListener("click", onCancel);
        backdrop.removeEventListener("click", onBackdrop);
        document.removeEventListener("keydown", onKey);
        resolve(result);
      }

      const onOk = () => finish(true);
      const onCancel = () => finish(false);
      const onBackdrop = (ev) => { if (ev.target === backdrop) finish(false); };
      const onKey = (ev) => { if (ev.key === "Escape") finish(false); };

      btnOk.addEventListener("click", onOk);
      btnCancel.addEventListener("click", onCancel);
      backdrop.addEventListener("click", onBackdrop);
      document.addEventListener("keydown", onKey);
      btnCancel.focus();
    });
  }

  window.MimicState = {
    state,
    el,
    esc,
    matchScreenPresetId,
    buildSelectOpts,
    renderCheckBadge,
    initTheme,
    toggleTheme,
    askConfirmation,
  };
})();
