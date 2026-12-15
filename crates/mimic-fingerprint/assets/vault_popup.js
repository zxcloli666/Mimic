(() => {
  const $ = (id) => document.getElementById(id);

  let activeTab = null;
  let vaultExists = false;
  let manualScope = "profile";
  let lastGenerated = "";
  let toastTimer = null;
  let reconnecting = false;

  function sendBg(payload) {
    return new Promise((resolve) => {
      try {
        chrome.runtime.sendMessage(payload, (resp) => {
          if (chrome.runtime.lastError) {
            resolve({ ok: false, error: "extension_error", detail: chrome.runtime.lastError.message || "" });
            return;
          }
          resolve(resp || { ok: false, error: "empty_response" });
        });
      } catch (err) {
        resolve({ ok: false, error: "extension_error", detail: String(err || "") });
      }
    });
  }

  function formatOfflineReason(res) {
    if (!res) return "Ошибка ответа расширения";
    if (res.reason === "missing_config") return "Мост не запущен";
    if (res.reason === "network_error") {
      return res.bridgeHost ? `Нет связи с ${res.bridgeHost}` : "Нет связи с локальным мостом";
    }
    if (res.reason === "unauthorized") {
      return res.bridgeHost ? `Устаревший токен моста (${res.bridgeHost})` : "Устаревший токен моста";
    }
    if (res.error === "unknown_message") return "Расширение устарело — перезапустите профиль";
    if (res.error === "extension_error" || res.error === "empty_response") {
      return "Ошибка ответа расширения";
    }
    return res.error ? `Ошибка моста: ${res.error}` : "Локальный мост не отвечает";
  }

  function showToast(text) {
    const el = $("toast");
    el.textContent = text;
    el.classList.remove("hidden");
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add("hidden"), 2000);
  }

  function extractHost(rawUrl) {
    try { return new URL(rawUrl).hostname || ""; } catch (_) { return ""; }
  }

  async function fillActiveTab(username, password) {
    if (!activeTab || !Number.isInteger(activeTab.id)) return showToast("Нет активной вкладки");
    try {
      const resp = await chrome.tabs.sendMessage(activeTab.id, {
        type: "fill_credentials", username: username || "", password: password || "",
      });
      showToast(resp && resp.ok ? "Данные подставлены" : "На странице не найдены поля входа");
    } catch (_) { showToast("Подстановка недоступна на этой странице"); }
  }

  async function copyText(text, label) {
    try { await navigator.clipboard.writeText(text || ""); showToast(`${label} скопирован`); }
    catch (_) { showToast("Не удалось скопировать"); }
  }

  function makeBtn(className, text, title, onClick) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = className;
    btn.textContent = text;
    if (title) btn.title = title;
    btn.addEventListener("click", onClick);
    return btn;
  }

  function renderEntries(container, entries, emptyText) {
    container.textContent = "";
    if (!entries || entries.length === 0) {
      const p = document.createElement("p");
      p.className = "muted";
      p.textContent = emptyText;
      container.appendChild(p);
      return;
    }
    for (const entry of entries) {
      const row = document.createElement("div");
      row.className = "entry";
      const info = document.createElement("div");
      info.className = "entry-info";
      const title = document.createElement("div");
      title.className = "entry-title";
      title.textContent = entry.title || extractHost(entry.url) || "Запись";
      const user = document.createElement("div");
      user.className = "entry-user";
      user.textContent = entry.username || "Без логина";
      info.append(title, user);

      const actions = document.createElement("div");
      actions.className = "entry-actions";
      actions.append(
        makeBtn("mini-btn primary", "Подставить", "", () => void fillActiveTab(entry.username, entry.password)),
        makeBtn("mini-btn", "Логин", "Копировать логин", () => void copyText(entry.username, "Логин")),
        makeBtn("mini-btn", "Пароль", "Копировать пароль", () => void copyText(entry.password, "Пароль"))
      );
      row.append(info, actions);
      container.appendChild(row);
    }
  }

  async function refreshLists(query = "") {
    const url = activeTab && activeTab.url ? activeTab.url : "";
    const [matchedRes, allRes] = await Promise.all([
      url ? sendBg({ type: "vault_match", url }) : Promise.resolve({ ok: true, entries: [] }),
      sendBg({ type: "vault_entries", query }),
    ]);
    if ((!matchedRes || !matchedRes.ok) && (!allRes || !allRes.ok)) {
      showOffline(allRes || matchedRes);
      return;
    }

    const matched = matchedRes && matchedRes.ok && Array.isArray(matchedRes.entries)
      ? matchedRes.entries
      : [];
    const all = allRes && allRes.ok && Array.isArray(allRes.entries) ? allRes.entries : [];

    $("matched-section").classList.toggle("hidden", Boolean(query));
    renderEntries($("matched-list"), matched, "Нет записей для этого сайта");
    $("all-title").textContent = query ? `Результаты (${all.length})` : `Все записи (${all.length})`;
    renderEntries($("all-list"), all, query ? "Ничего не найдено" : "Хранилище пока пусто");
  }

  function setView(mode) {
    $("auth-view").classList.toggle("hidden", mode !== "auth");
    $("main-view").classList.toggle("hidden", mode !== "main");
    $("offline-view").classList.toggle("hidden", mode !== "offline");
    $("lock-btn").classList.toggle("hidden", mode !== "main");
  }

  function showOffline(res) {
    const reasonEl = $("offline-reason");
    if (reasonEl) {
      reasonEl.textContent = formatOfflineReason(res);
      reasonEl.classList.remove("hidden");
    }
    setView("offline");
  }

  function setReconnecting(busy) {
    reconnecting = busy;
    $("retry-btn").disabled = busy;
    $("retry-btn").textContent = busy ? "Подключение..." : "Повторить";
    $("refresh-btn").disabled = busy;
    $("refresh-btn").classList.toggle("spinning", busy);
  }

  async function init(forceReconnect = false) {
    if (reconnecting) return;
    if (forceReconnect) setReconnecting(true);
    try {
      try {
        const tabs = await chrome.tabs.query({ active: true, currentWindow: true });
        activeTab = tabs && tabs[0] ? tabs[0] : null;
      } catch (_) { activeTab = null; }

      const host = activeTab && activeTab.url ? extractHost(activeTab.url) : "";
      $("tab-host").textContent = host || "Локальная страница";

      const st = await sendBg({ type: forceReconnect ? "vault_reconnect" : "vault_status" });
      if (!st || !st.ok) return showOffline(st);
      vaultExists = Boolean(st.exists);
      if (!st.unlocked) {
        $("auth-title").textContent = vaultExists ? "Разблокировать хранилище" : "Создать хранилище (.kdbx)";
        $("auth-desc").textContent = vaultExists
          ? "Введите мастер-пароль для доступа к сохраненным паролям."
          : "Задайте мастер-пароль для создания зашифрованного хранилища.";
        $("auth-submit").textContent = vaultExists ? "Разблокировать" : "Создать";
        $("auth-error").textContent = "";
        setView("auth");
        $("master-input").focus();
        return;
      }
      setView("main");
      await refreshLists($("search-input").value.trim());
    } finally {
      if (forceReconnect) setReconnecting(false);
    }
  }

  $("auth-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const pw = $("master-input").value;
    if (!pw) { $("auth-error").textContent = "Введите мастер-пароль"; return; }
    $("auth-submit").disabled = true;
    $("auth-error").textContent = "";
    const res = await sendBg({ type: vaultExists ? "vault_unlock" : "vault_create", master_password: pw });
    $("auth-submit").disabled = false;
    if (!res || !res.ok) {
      $("auth-error").textContent = res && res.error === "invalid_password"
        ? "Неверный мастер-пароль" : "Не удалось открыть хранилище";
      return;
    }
    $("master-input").value = "";
    setView("main");
    await refreshLists("");
  });

  $("retry-btn").addEventListener("click", () => void init(true));
  $("refresh-btn").addEventListener("click", () => void init(true));

  $("lock-btn").addEventListener("click", async () => {
    await sendBg({ type: "vault_lock" });
    await init();
  });

  let searchTimer = null;
  $("search-input").addEventListener("input", () => {
    const q = $("search-input").value.trim();
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => void refreshLists(q), 120);
  });

  $("gen-btn").addEventListener("click", async () => {
    const res = await sendBg({ type: "vault_generate", length: 20, symbols: true });
    if (!res || !res.ok || !res.password) return;
    lastGenerated = res.password;
    $("gen-value").textContent = lastGenerated;
    $("gen-box").classList.remove("hidden");
  });

  $("gen-copy").addEventListener("click", () => void copyText(lastGenerated, "Пароль"));
  $("gen-fill").addEventListener("click", () => void fillActiveTab("", lastGenerated));

  function updateScopeButtons(scope) {
    manualScope = scope;
    $("scope-profile").classList.toggle("active", scope === "profile");
    $("scope-global").classList.toggle("active", scope === "global");
  }

  $("scope-profile").addEventListener("click", () => updateScopeButtons("profile"));
  $("scope-global").addEventListener("click", () => updateScopeButtons("global"));

  $("manual-toggle").addEventListener("click", () => {
    const form = $("manual-form");
    const opening = form.classList.contains("hidden");
    form.classList.toggle("hidden", !opening);
    if (opening && activeTab) {
      const host = extractHost(activeTab.url || "");
      if (!$("m-url").value) $("m-url").value = activeTab.url || "";
      if (!$("m-title").value) $("m-title").value = (activeTab.title || "").trim() || host;
      $("m-user").focus();
    }
  });

  $("m-cancel").addEventListener("click", () => $("manual-form").classList.add("hidden"));

  $("m-gen").addEventListener("click", async () => {
    const res = await sendBg({ type: "vault_generate", length: 20, symbols: true });
    if (res && res.ok && res.password) {
      $("m-pass").type = "text";
      $("m-pass").value = res.password;
    }
  });

  $("manual-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    const res = await sendBg({
      type: "vault_save",
      title: $("m-title").value.trim(),
      url: $("m-url").value.trim(),
      username: $("m-user").value.trim(),
      password: $("m-pass").value,
      scope: manualScope,
      tabId: activeTab ? activeTab.id : null,
    });
    if (res && res.ok) {
      $("m-pass").value = "";
      $("m-pass").type = "password";
      $("manual-form").classList.add("hidden");
      showToast(res.updated ? "Пароль обновлен" : "Пароль сохранен");
      await refreshLists($("search-input").value.trim());
    } else {
      showToast("Не удалось сохранить");
    }
  });

  void init();
})();
