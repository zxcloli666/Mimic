(() => {
  const core = window.__mimicVaultUiCore;
  const ui = window.__mimicVaultUi;
  if (!core || !ui) return;

  function makeFieldRow(labelText, inputEl) {
    const row = document.createElement("div");
    row.className = "form-row";
    const lbl = document.createElement("label");
    lbl.className = "form-label";
    lbl.textContent = labelText;
    row.appendChild(lbl);
    row.appendChild(inputEl);
    return row;
  }

  function renderSaveBar(info, callbacks) {
    const { host, shadow } = core.createHost("save-bar", { top: "14px", right: "14px" });
    const bar = document.createElement("div");
    bar.className = "bar";

    const head = document.createElement("div");
    head.className = "bar-head";
    const headText = document.createElement("div");
    const title = document.createElement("div");
    title.className = "bar-title";
    title.textContent =
      info.mode === "update" ? "Обновить пароль в Mimic?" : "Сохранить пароль в Mimic?";
    const sub = document.createElement("div");
    sub.className = "bar-sub";
    sub.textContent = info.host || "";
    headText.appendChild(title);
    headText.appendChild(sub);
    head.appendChild(headText);
    bar.appendChild(head);

    const userInput = document.createElement("input");
    userInput.type = "text";
    userInput.className = "field-input";
    userInput.value = info.username || "";
    bar.appendChild(makeFieldRow("Логин", userInput));

    const pwWrap = document.createElement("div");
    pwWrap.className = "pw-row";
    const passInput = document.createElement("input");
    passInput.type = "password";
    passInput.className = "field-input";
    passInput.value = info.password || "";
    const eyeBtn = document.createElement("button");
    eyeBtn.type = "button";
    eyeBtn.className = "eye-btn";
    eyeBtn.title = "Показать пароль";
    eyeBtn.innerHTML = core.EYE_SVG;
    eyeBtn.addEventListener("click", () => {
      passInput.type = passInput.type === "password" ? "text" : "password";
    });
    pwWrap.appendChild(passInput);
    pwWrap.appendChild(eyeBtn);
    bar.appendChild(makeFieldRow("Пароль", pwWrap));

    let scope = info.profileId ? "profile" : "global";
    const scopeRow = document.createElement("div");
    scopeRow.className = "scope-row";
    const btnProfile = document.createElement("button");
    btnProfile.type = "button";
    btnProfile.textContent = "Только этот профиль";
    const btnGlobal = document.createElement("button");
    btnGlobal.type = "button";
    btnGlobal.textContent = "Для всех профилей";
    const syncScope = (next) => {
      scope = next;
      btnProfile.className = `scope-btn${scope === "profile" ? " active" : ""}`;
      btnGlobal.className = `scope-btn${scope === "global" ? " active" : ""}`;
    };
    syncScope(scope);
    btnProfile.addEventListener("click", () => syncScope("profile"));
    btnGlobal.addEventListener("click", () => syncScope("global"));
    scopeRow.appendChild(btnProfile);
    scopeRow.appendChild(btnGlobal);
    bar.appendChild(scopeRow);

    const isOffline = info.vaultState === "offline";
    let masterInput = null;
    if (info.vaultState === "locked" || info.vaultState === "missing") {
      masterInput = document.createElement("input");
      masterInput.type = "password";
      masterInput.className = "field-input";
      masterInput.placeholder = "Мастер-пароль";
      const label =
        info.vaultState === "missing"
          ? "Задайте мастер-пароль хранилища (.kdbx)"
          : "Мастер-пароль хранилища (.kdbx)";
      bar.appendChild(makeFieldRow(label, masterInput));
    }

    const errLine = document.createElement("div");
    errLine.className = "err";
    if (isOffline) {
      errLine.textContent = "Хранилище недоступно. Проверьте, что Mimic запущен.";
    }
    bar.appendChild(errLine);

    const actions = document.createElement("div");
    actions.className = "bar-actions";

    const dismiss = document.createElement("button");
    dismiss.type = "button";
    dismiss.className = "btn";
    dismiss.textContent = "Не сейчас";
    dismiss.addEventListener("click", () => {
      core.removeByKind("save-bar");
      callbacks.onDismiss();
    });

    const retryBtn = document.createElement("button");
    retryBtn.type = "button";
    retryBtn.className = isOffline ? "btn btn-primary" : "btn";
    retryBtn.textContent = "Повторить";
    retryBtn.style.display = isOffline ? "" : "none";

    const save = document.createElement("button");
    save.type = "button";
    save.className = isOffline ? "btn" : "btn btn-primary";
    save.style.display = isOffline ? "none" : "";
    const defaultLabel =
      info.vaultState === "missing"
        ? "Создать и сохранить"
        : info.vaultState === "locked"
          ? "Разблокировать и сохранить"
          : info.mode === "update"
            ? "Обновить"
            : "Сохранить";
    save.textContent = defaultLabel;

    retryBtn.addEventListener("click", async () => {
      if (!callbacks.onRetry) return;
      retryBtn.disabled = true;
      retryBtn.textContent = "Подключение...";
      errLine.textContent = "";
      const res = await callbacks.onRetry({
        username: userInput.value.trim(),
        password: passInput.value,
      });
      if (!res || !res.ok) {
        retryBtn.disabled = false;
        retryBtn.textContent = "Повторить";
        errLine.textContent = "Хранилище недоступно. Проверьте, что Mimic запущен.";
      }
    });

    save.addEventListener("click", async () => {
      const masterPassword = masterInput ? masterInput.value : "";
      if (masterInput && !masterPassword) {
        errLine.textContent = "Введите мастер-пароль";
        return;
      }
      save.disabled = true;
      errLine.textContent = "";
      save.textContent = "Сохранение...";
      const res = await callbacks.onSave({
        username: userInput.value.trim(),
        password: passInput.value,
        scope,
        masterPassword,
        createVault: info.vaultState === "missing",
      });
      if (res && res.ok) {
        save.textContent = "Сохранено";
        setTimeout(() => core.removeByKind("save-bar"), 700);
      } else {
        save.disabled = false;
        save.textContent = defaultLabel;
        if (res && (res.error === "bridge_unreachable" || res.unreachable)) {
          errLine.textContent = "Хранилище недоступно. Проверьте, что Mimic запущен.";
          save.className = "btn";
          save.style.display = "none";
          retryBtn.className = "btn btn-primary";
          retryBtn.style.display = "";
        } else {
          errLine.textContent =
            res && res.error === "invalid_password"
              ? "Неверный мастер-пароль"
              : "Не удалось сохранить пароль";
        }
      }
    });

    actions.appendChild(dismiss);
    actions.appendChild(retryBtn);
    actions.appendChild(save);
    bar.appendChild(actions);
    shadow.appendChild(bar);
    return host;
  }

  ui.renderSaveBar = renderSaveBar;
})();
