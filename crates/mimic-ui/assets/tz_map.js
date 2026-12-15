(function () {
  const { state, el, esc } = window.MimicState;
  const { iconHtml } = window.MimicIcons;
  const { project, buildMapSvg, computeOffsetStr, bandForOffset, formatLocalTime } = window.MimicTzMapSvg;

  const REGIONS = [
    { id: "all", label: "Все" },
    { id: "europe", label: "Европа" },
    { id: "cis", label: "СНГ" },
    { id: "americas", label: "Америка" },
    { id: "asia", label: "Азия" },
    { id: "oceania_africa", label: "Океания / Африка" },
  ];

  let allIanaCache = null, isOpen = false, selectedTz = "Europe/Moscow", hoveredTz = null;
  let activeRegion = "all", searchQuery = "", applyLocale = true, onSelectCb = null, clockTimer = null;

  function getCatalogEntries() {
    return ((state.catalogs && state.catalogs.timezone_presets) || []).map((item) => {
      const hasCoords = item.id !== "UTC" && typeof item.lat === "number" && typeof item.lon === "number" && (item.lat !== 0 || item.lon !== 0);
      return {
        id: item.id, city: item.city || item.label || item.id, country: item.country || "",
        offset: item.offset || computeOffsetStr(item.id),
        lat: hasCoords ? item.lat : null, lon: hasCoords ? item.lon : null,
        default_locale: item.default_locale || "", region: item.region || "all",
      };
    });
  }

  function getAllIanaZones() {
    if (allIanaCache) return allIanaCache;
    try { allIanaCache = typeof Intl !== "undefined" && Intl.supportedValuesOf ? Intl.supportedValuesOf("timeZone") : []; }
    catch { allIanaCache = []; }
    return allIanaCache;
  }

  function makeIanaEntry(tz) {
    const parts = tz.split("/");
    return {
      id: tz, city: (parts[parts.length - 1] || tz).replace(/_/g, " "),
      country: parts.length > 1 ? parts[0].replace(/_/g, " ") : "",
      offset: computeOffsetStr(tz), lat: null, lon: null, default_locale: "", region: "extra",
    };
  }

  function findEntry(tz) {
    return getCatalogEntries().find((e) => e.id === tz) || makeIanaEntry(tz);
  }

  function matchesQuery(entry, q) {
    return !q || (entry.city + " " + entry.country + " " + entry.id + " " + entry.offset).toLowerCase().includes(q);
  }

  function getFilteredEntries() {
    const cat = getCatalogEntries();
    const q = searchQuery.trim().toLowerCase();
    const matched = cat.filter((e) => (q || activeRegion === "all" || e.region === activeRegion) && matchesQuery(e, q));
    if (q.length >= 2) {
      const seen = new Set(cat.map((e) => e.id));
      let added = 0;
      for (const tz of getAllIanaZones()) {
        if (seen.has(tz)) continue;
        const low = tz.toLowerCase();
        if (low.includes(q) || low.replace(/_/g, " ").includes(q)) {
          matched.push(makeIanaEntry(tz));
          if (++added >= 50) break;
        }
      }
    }
    return matched;
  }

  function renderModalShell() {
    const entries = getCatalogEntries();
    const regionHtml = REGIONS.map((r) =>
      '<button type="button" class="tz-pill' + (activeRegion === r.id ? " active" : "") + '" data-tz-region="' + r.id + '">' + r.label + "</button>"
    ).join("");

    el("tz-map-backdrop").innerHTML =
      '<section class="modal-card tz-map-modal" role="dialog" aria-modal="true" aria-labelledby="tz-map-title">' +
        '<header class="modal-head"><div class="tz-head-left">' + iconHtml("globe", 16) + '<h2 id="tz-map-title">Выбор города и часового пояса</h2></div>' +
          '<button id="tz-map-close" class="icon-btn" type="button" aria-label="Закрыть">' + iconHtml("close", 16) + "</button></header>" +
        '<div class="tz-map-body">' +
          '<div class="tz-toolbar">' +
            '<div class="tz-search-wrap"><span class="tz-search-ico">' + iconHtml("search", 14) + '</span>' +
              '<input id="tz-map-search" class="input" type="search" value="' + esc(searchQuery) + '" placeholder="Поиск города, страны или IANA-зоны..." autocomplete="off"></div>' +
            '<div id="tz-region-pills" class="tz-pills">' + regionHtml + "</div>" +
          "</div>" +
          '<div id="tz-map-stage" class="tz-map-stage">' + buildMapSvg(entries, esc) + '<div id="tz-map-tooltip" class="tz-tooltip hidden"></div></div>' +
          '<div id="tz-selected-bar" class="tz-selected-bar"></div>' +
          '<div id="tz-city-list" class="tz-city-list"></div>' +
        "</div>" +
        '<footer class="modal-foot">' +
          '<label id="tz-locale-sync-wrap" class="tz-locale-check"><input id="tz-locale-sync" type="checkbox"' + (applyLocale ? " checked" : "") + ">" +
            '<span>Подставить язык региона</span><span id="tz-locale-pill" class="tz-locale-pill mono"></span></label>' +
          '<div class="modal-foot-right"><button id="tz-map-cancel" class="btn btn-secondary" type="button">Отмена</button>' +
            '<button id="tz-map-apply" class="btn btn-primary" type="button">Применить</button></div>' +
        "</footer>" +
      "</section>";

    bindModalEvents();
    syncAllViews();
  }

  function updateMapState(filteredSet) {
    const stage = el("tz-map-stage");
    if (!stage) return;
    const pinsLayer = stage.querySelector(".tz-pins");
    let selectedPin = null;

    stage.querySelectorAll(".tz-pin").forEach((pin) => {
      const tz = pin.dataset.tz;
      const isSel = tz === selectedTz;
      pin.classList.toggle("selected", isSel);
      pin.classList.toggle("dimmed", Boolean(filteredSet && !filteredSet.has(tz) && !isSel));
      if (isSel) selectedPin = pin;
    });
    if (selectedPin && pinsLayer) pinsLayer.appendChild(selectedPin);

    const sel = findEntry(selectedTz);
    const selBand = bandForOffset(sel.offset, sel.id);
    const hov = hoveredTz ? findEntry(hoveredTz) : null;
    const hovBand = hov ? bandForOffset(hov.offset, hov.id) : null;
    stage.querySelectorAll(".tz-band").forEach((band) => {
      const h = Number(band.dataset.utcBand);
      band.classList.toggle("active", h === selBand);
      band.classList.toggle("hovered", hovBand !== null && h === hovBand && h !== selBand);
    });
  }

  function updateSummaryAndFooter() {
    const entry = findEntry(selectedTz);
    const bar = el("tz-selected-bar");
    if (bar) {
      const locTitle = entry.country ? entry.city + ", " + entry.country : entry.city;
      bar.innerHTML =
        '<div class="tz-sel-left"><span class="tz-sel-dot"></span><span class="tz-sel-title">' + esc(locTitle) + "</span>" +
          '<span class="tz-sel-iana mono">' + esc(entry.id) + '</span><span class="tz-sel-offset mono">' + esc(entry.offset) + "</span></div>" +
        '<div class="tz-sel-time mono">Сейчас ' + esc(formatLocalTime(entry.id)) + "</div>";
    }
    const chk = el("tz-locale-sync"), pill = el("tz-locale-pill"), wrap = el("tz-locale-sync-wrap");
    if (chk && pill && wrap) {
      const hasLoc = Boolean(entry.default_locale);
      chk.disabled = !hasLoc;
      chk.checked = hasLoc && applyLocale;
      wrap.classList.toggle("disabled", !hasLoc);
      pill.textContent = hasLoc ? entry.default_locale : "—";
    }
  }

  function renderCityList(filtered) {
    const listEl = el("tz-city-list");
    if (!listEl) return;
    if (!filtered.length) {
      listEl.innerHTML = '<div class="tz-empty">Города не найдены. Попробуйте ввести название или IANA-зону, например Europe/Tallinn.</div>';
      return;
    }
    listEl.innerHTML = filtered.map((e) =>
      '<button type="button" class="tz-city-row' + (e.id === selectedTz ? " active" : "") + '" data-tz-row="' + esc(e.id) + '">' +
        '<div class="tz-city-main"><span class="tz-city-name">' + esc(e.city) + "</span>" +
          (e.country ? '<span class="tz-city-country">' + esc(e.country) + "</span>" : "") + "</div>" +
        '<div class="tz-city-meta mono"><span class="tz-city-iana">' + esc(e.id) + '</span><span class="tz-city-off">' + esc(e.offset) +
          '</span><span class="tz-city-time">' + esc(formatLocalTime(e.id)) + "</span></div>" +
      "</button>"
    ).join("");
  }

  function syncAllViews() {
    const filtered = getFilteredEntries();
    updateMapState(new Set(filtered.map((e) => e.id)));
    updateSummaryAndFooter();
    renderCityList(filtered);
  }

  function showTooltip(tz) {
    const tip = el("tz-map-tooltip");
    if (!tip) return;
    const entry = findEntry(tz);
    if (entry.lat === null || entry.lon === null) { tip.classList.add("hidden"); return; }
    const pt = project(entry.lon, entry.lat);
    const xPct = (pt[0] / 1000) * 100, yPct = (pt[1] / 500) * 100;
    tip.textContent = (entry.country ? entry.city + ", " + entry.country : entry.city) + " · " + entry.offset + " · " + formatLocalTime(entry.id);
    tip.style.left = xPct.toFixed(2) + "%";
    tip.style.top = yPct.toFixed(2) + "%";
    tip.classList.toggle("align-left", xPct < 18);
    tip.classList.toggle("align-right", xPct > 82);
    tip.classList.toggle("below", yPct < 16);
    tip.classList.remove("hidden");
  }

  function selectTimezone(tz, scrollRow) {
    selectedTz = tz;
    syncAllViews();
    if (scrollRow) {
      const listEl = el("tz-city-list");
      const row = listEl && Array.from(listEl.children).find((node) => node.dataset && node.dataset.tzRow === tz);
      if (row) row.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  }

  function commitSelection() {
    const entry = findEntry(selectedTz);
    const nextLocale = applyLocale && entry.default_locale ? entry.default_locale : null;
    const cb = onSelectCb;
    close();
    if (cb) cb({ timezone: selectedTz, locale: nextLocale });
  }

  function bindModalEvents() {
    el("tz-map-close").addEventListener("click", close);
    el("tz-map-cancel").addEventListener("click", close);
    el("tz-map-apply").addEventListener("click", commitSelection);
    el("tz-locale-sync").addEventListener("change", (ev) => { applyLocale = ev.target.checked; });
    el("tz-map-search").addEventListener("input", (ev) => { searchQuery = ev.target.value; syncAllViews(); });

    el("tz-region-pills").addEventListener("click", (ev) => {
      const btn = ev.target.closest("[data-tz-region]");
      if (!btn) return;
      activeRegion = btn.dataset.tzRegion;
      el("tz-region-pills").querySelectorAll(".tz-pill").forEach((p) => p.classList.toggle("active", p.dataset.tzRegion === activeRegion));
      syncAllViews();
    });

    const stage = el("tz-map-stage");
    stage.addEventListener("mouseover", (ev) => {
      const pin = ev.target.closest(".tz-pin");
      const tz = pin ? pin.dataset.tz : null;
      if (tz === hoveredTz) return;
      hoveredTz = tz;
      if (tz) showTooltip(tz);
      else if (el("tz-map-tooltip")) el("tz-map-tooltip").classList.add("hidden");
      updateMapState(new Set(getFilteredEntries().map((e) => e.id)));
    });
    stage.addEventListener("mouseleave", () => {
      hoveredTz = null;
      if (el("tz-map-tooltip")) el("tz-map-tooltip").classList.add("hidden");
      updateMapState(new Set(getFilteredEntries().map((e) => e.id)));
    });
    stage.addEventListener("click", (ev) => { const pin = ev.target.closest(".tz-pin"); if (pin) selectTimezone(pin.dataset.tz, true); });
    stage.addEventListener("dblclick", (ev) => { const pin = ev.target.closest(".tz-pin"); if (pin) { selectedTz = pin.dataset.tz; commitSelection(); } });

    const listEl = el("tz-city-list");
    listEl.addEventListener("click", (ev) => { const row = ev.target.closest("[data-tz-row]"); if (row) selectTimezone(row.dataset.tzRow, false); });
    listEl.addEventListener("dblclick", (ev) => { const row = ev.target.closest("[data-tz-row]"); if (row) { selectedTz = row.dataset.tzRow; commitSelection(); } });
  }

  function onBackdropClick(ev) { if (ev.target === el("tz-map-backdrop")) close(); }

  function onKeyCapture(ev) {
    if (!isOpen) return;
    if (ev.key === "Escape") { ev.preventDefault(); ev.stopImmediatePropagation(); close(); }
    else if (ev.key === "Enter" && document.activeElement === el("tz-map-search")) {
      ev.preventDefault();
      const first = getFilteredEntries()[0];
      if (first) selectTimezone(first.id, false);
    }
  }

  function open(opts) {
    const o = opts || {};
    selectedTz = o.timezone || "Europe/Moscow";
    hoveredTz = null; activeRegion = "all"; searchQuery = ""; applyLocale = true;
    onSelectCb = typeof o.onSelect === "function" ? o.onSelect : null;
    isOpen = true;

    const backdrop = el("tz-map-backdrop");
    renderModalShell();
    backdrop.classList.remove("hidden");
    backdrop.setAttribute("aria-hidden", "false");
    backdrop.addEventListener("click", onBackdropClick);
    document.addEventListener("keydown", onKeyCapture, true);
    clearInterval(clockTimer);
    clockTimer = setInterval(syncAllViews, 30000);
    if (el("tz-map-search")) el("tz-map-search").focus();
  }

  function close() {
    if (!isOpen) return;
    isOpen = false;
    clearInterval(clockTimer);
    clockTimer = null;
    const backdrop = el("tz-map-backdrop");
    if (backdrop) {
      backdrop.classList.add("hidden");
      backdrop.setAttribute("aria-hidden", "true");
      backdrop.removeEventListener("click", onBackdropClick);
    }
    document.removeEventListener("keydown", onKeyCapture, true);
    onSelectCb = null;
  }

  window.MimicTzMap = { open, close };
})();
