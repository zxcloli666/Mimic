(() => {
  const core = window.__mimicVaultUiCore;
  if (!core) return;

  function renderEntriesList(container, entries, fallbackHost, onSelect, emptyText) {
    container.textContent = "";
    if (!entries || entries.length === 0) {
      const empty = document.createElement("div");
      empty.className = "muted";
      empty.textContent = emptyText || "Нет сохраненных паролей";
      container.appendChild(empty);
      return;
    }
    for (const entry of entries) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "item";
      const title = document.createElement("span");
      title.className = "title";
      title.textContent = entry.title || fallbackHost || "Запись";
      const sub = document.createElement("span");
      sub.className = "sub";
      sub.textContent = entry.username || "Без логина";
      btn.appendChild(title);
      btn.appendChild(sub);
      btn.addEventListener("mousedown", (e) => {
        e.preventDefault();
        onSelect(entry);
      });
      container.appendChild(btn);
    }
  }

  function renderDropdown(anchorRect, state, callbacks) {
    const width = 296;
    const left = Math.max(8, Math.min(anchorRect.left, window.innerWidth - width - 8));
    const spaceBelow = window.innerHeight - anchorRect.bottom - 10;
    const top = spaceBelow >= 160 ? anchorRect.bottom + 6 : Math.max(8, anchorRect.top - 220);

    const { host, shadow } = core.createHost("dropdown", {
      left: `${Math.round(left)}px`,
      top: `${Math.round(Math.max(8, top))}px`,
    });

    const menu = document.createElement("div");
    menu.className = "menu";

    const head = document.createElement("div");
    head.className = "head";
    const headTitle = document.createElement("span");
    headTitle.textContent = "Mimic Пароли";
    const headHost = document.createElement("span");
    headHost.className = "head-host";
    headHost.textContent = state.host || "";
    head.appendChild(headTitle);
    head.appendChild(headHost);
    menu.appendChild(head);

    if (state.offline) {
      const box = document.createElement("div");
      box.className = "unlock-box";
      const hint = document.createElement("div");
      hint.className = "sub";
      hint.textContent = "Хранилище недоступно. Проверьте, что Mimic запущен.";
      const retryBtn = document.createElement("button");
      retryBtn.type = "button";
      retryBtn.className = "btn btn-primary";
      retryBtn.textContent = "Повторить";
      retryBtn.addEventListener("click", async () => {
        if (!callbacks.onRetry) return;
        retryBtn.disabled = true;
        retryBtn.textContent = "Подключение...";
        const ok = await callbacks.onRetry();
        if (!ok) {
          retryBtn.disabled = false;
          retryBtn.textContent = "Повторить";
        }
      });
      box.appendChild(hint);
      box.appendChild(retryBtn);
      menu.appendChild(box);
    } else if (!state.unlocked) {
      const box = document.createElement("div");
      box.className = "unlock-box";
      const hint = document.createElement("div");
      hint.className = "sub";
      hint.textContent = state.exists
        ? "Хранилище закрыто. Введите мастер-пароль:"
        : "Хранилище еще не создано. Задайте мастер-пароль:";
      const passInput = document.createElement("input");
      passInput.type = "password";
      passInput.className = "field-input";
      passInput.placeholder = "Мастер-пароль (.kdbx)";
      const err = document.createElement("div");
      err.className = "err";
      const submitBtn = document.createElement("button");
      submitBtn.type = "button";
      submitBtn.className = "btn btn-primary";
      submitBtn.textContent = state.exists ? "Разблокировать" : "Создать хранилище";

      const runUnlock = async () => {
        const pw = passInput.value;
        if (!pw) {
          err.textContent = "Введите мастер-пароль";
          return;
        }
        submitBtn.disabled = true;
        err.textContent = "";
        const res = await callbacks.onUnlock(pw, !state.exists);
        if (!res || !res.ok) {
          submitBtn.disabled = false;
          err.textContent =
            res && res.error === "invalid_password"
              ? "Неверный мастер-пароль"
              : "Не удалось открыть хранилище";
        }
      };

      submitBtn.addEventListener("click", runUnlock);
      passInput.addEventListener("keydown", (e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          void runUnlock();
        }
      });

      box.appendChild(hint);
      box.appendChild(passInput);
      box.appendChild(err);
      box.appendChild(submitBtn);
      menu.appendChild(box);
    } else {
      const list = document.createElement("div");
      list.className = "list";
      renderEntriesList(
        list,
        state.entries,
        state.host,
        callbacks.onSelect,
        "Нет сохраненных паролей для этого сайта"
      );
      menu.appendChild(list);

      if (callbacks.onSearchAll) {
        const sepSearch = document.createElement("div");
        sepSearch.className = "sep";
        menu.appendChild(sepSearch);

        const searchWrap = document.createElement("div");
        searchWrap.className = "search-wrap";
        const searchInput = document.createElement("input");
        searchInput.type = "search";
        searchInput.className = "field-input";
        searchInput.placeholder = "Выбрать из всех паролей...";
        let timer = null;
        searchInput.addEventListener("input", () => {
          const q = searchInput.value.trim();
          if (timer) clearTimeout(timer);
          if (!q) {
            renderEntriesList(
              list,
              state.entries,
              state.host,
              callbacks.onSelect,
              "Нет сохраненных паролей для этого сайта"
            );
            return;
          }
          timer = setTimeout(async () => {
            const all = await callbacks.onSearchAll(q);
            renderEntriesList(list, all, state.host, callbacks.onSelect, "Ничего не найдено");
          }, 140);
        });
        searchWrap.appendChild(searchInput);
        menu.appendChild(searchWrap);
      }
    }

    if (!state.offline && state.isPasswordField && callbacks.onGenerate) {
      const sep = document.createElement("div");
      sep.className = "sep";
      menu.appendChild(sep);
      const wrap = document.createElement("div");
      wrap.className = "list";
      const gen = document.createElement("button");
      gen.type = "button";
      gen.className = "action";
      gen.textContent = "Сгенерировать надёжный пароль";
      gen.addEventListener("mousedown", (e) => {
        e.preventDefault();
        callbacks.onGenerate();
      });
      wrap.appendChild(gen);
      menu.appendChild(wrap);
    }

    shadow.appendChild(menu);
    return host;
  }

  function syncKeyButtons(inputs, onKeyClick) {
    if (!inputs || inputs.length === 0) {
      core.removeByKind("keys");
      return;
    }
    const { shadow } = core.createHost("keys", {
      inset: "0",
      pointerEvents: "none",
      zIndex: "2147483646",
    });

    for (const input of inputs) {
      const rect = input.getBoundingClientRect();
      if (rect.width < 48 || rect.height < 18) continue;
      if (rect.bottom < 0 || rect.top > window.innerHeight) continue;
      if (rect.right < 0 || rect.left > window.innerWidth) continue;

      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "key-btn";
      btn.title = "Подставить из Mimic Пароли";
      btn.innerHTML = core.KEY_SVG;
      btn.style.top = `${Math.round(rect.top + (rect.height - 24) / 2)}px`;
      btn.style.left = `${Math.round(rect.right - 28)}px`;
      btn.addEventListener("mousedown", (e) => {
        e.preventDefault();
        e.stopPropagation();
      });
      btn.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        onKeyClick(input);
      });
      shadow.appendChild(btn);
    }
  }

  window.__mimicVaultUi = {
    renderDropdown,
    syncKeyButtons,
    closeDropdown: () => core.removeByKind("dropdown"),
    closeSaveBar: () => core.removeByKind("save-bar"),
    isDropdownOpen: () => Boolean(document.querySelector(`[${core.HOST_ATTR}="dropdown"]`)),
    containsTarget: (node) =>
      core.containsKind("dropdown", node) ||
      core.containsKind("save-bar", node) ||
      core.containsKind("keys", node),
  };
})();
