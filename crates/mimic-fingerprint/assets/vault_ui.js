(() => {
  const HOST_ATTR = "data-mimic-vault-ui";

  const STYLES = `
:host { all: initial; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, sans-serif; }
.menu, .bar {
  box-sizing: border-box;
  color: #111827;
  background: #ffffff;
  border: 1px solid rgba(17, 24, 39, 0.14);
  border-radius: 10px;
  box-shadow: 0 10px 28px rgba(0, 0, 0, 0.14);
  font-size: 13px;
  line-height: 1.35;
}
.menu { width: 268px; max-width: calc(100vw - 16px); overflow: hidden; }
.head {
  padding: 8px 11px 6px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: #6b7280;
  border-bottom: 1px solid rgba(17, 24, 39, 0.08);
}
.list { max-height: 210px; overflow-y: auto; padding: 4px; }
.item, .action {
  display: flex;
  flex-direction: column;
  width: 100%;
  box-sizing: border-box;
  text-align: left;
  background: transparent;
  border: 0;
  border-radius: 7px;
  padding: 7px 9px;
  cursor: pointer;
  color: inherit;
  font: inherit;
}
.item:hover, .action:hover { background: rgba(59, 130, 246, 0.10); }
.title { font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.sub { font-size: 11.5px; color: #6b7280; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.muted { padding: 9px 11px; font-size: 12px; color: #6b7280; }
.sep { height: 1px; background: rgba(17, 24, 39, 0.08); margin: 2px 0; }
.action { flex-direction: row; align-items: center; font-weight: 500; color: #2563eb; }
.bar { width: 328px; max-width: calc(100vw - 24px); padding: 12px 14px; }
.bar-title { font-size: 13px; font-weight: 600; margin-bottom: 4px; }
.bar-sub { font-size: 12px; color: #6b7280; margin-bottom: 11px; word-break: break-all; }
.bar-actions { display: flex; justify-content: flex-end; gap: 8px; }
.btn {
  border-radius: 7px;
  padding: 6px 12px;
  font: inherit;
  font-size: 12px;
  font-weight: 500;
  cursor: pointer;
  border: 1px solid rgba(17, 24, 39, 0.15);
  background: transparent;
  color: inherit;
}
.btn:hover { background: rgba(17, 24, 39, 0.06); }
.btn-primary { background: #2563eb; border-color: #2563eb; color: #ffffff; }
.btn-primary:hover { background: #1d4ed8; }
@media (prefers-color-scheme: dark) {
  .menu, .bar {
    color: #f3f4f6;
    background: #18181b;
    border-color: rgba(255, 255, 255, 0.14);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
  }
  .head, .sub, .muted, .bar-sub { color: #a1a1aa; }
  .head, .sep { border-color: rgba(255, 255, 255, 0.10); background-color: transparent; }
  .sep { background: rgba(255, 255, 255, 0.10); }
  .item:hover, .action:hover { background: rgba(96, 165, 250, 0.16); }
  .action { color: #60a5fa; }
  .btn { border-color: rgba(255, 255, 255, 0.16); }
  .btn:hover { background: rgba(255, 255, 255, 0.08); }
  .btn-primary { background: #3b82f6; border-color: #3b82f6; color: #ffffff; }
  .btn-primary:hover { background: #2563eb; }
}
`;

  function removeByKind(kind) {
    const existing = document.querySelector(`[${HOST_ATTR}="${kind}"]`);
    if (existing) existing.remove();
  }

  function createHost(kind, styleObj) {
    removeByKind(kind);
    const host = document.createElement("div");
    host.setAttribute(HOST_ATTR, kind);
    Object.assign(host.style, {
      position: "fixed",
      zIndex: "2147483647",
      margin: "0",
      padding: "0",
      ...styleObj,
    });
    const shadow = host.attachShadow({ mode: "open" });
    const style = document.createElement("style");
    style.textContent = STYLES;
    shadow.appendChild(style);
    (document.documentElement || document.body).appendChild(host);
    return { host, shadow };
  }

  function renderDropdown(anchorRect, state, callbacks) {
    const width = 268;
    const left = Math.max(8, Math.min(anchorRect.left, window.innerWidth - width - 8));
    const top = Math.min(anchorRect.bottom + 6, window.innerHeight - 120);
    const { host, shadow } = createHost("dropdown", {
      left: `${Math.round(left)}px`,
      top: `${Math.round(Math.max(8, top))}px`,
    });

    const menu = document.createElement("div");
    menu.className = "menu";

    const head = document.createElement("div");
    head.className = "head";
    head.textContent = "Mimic Пароли";
    menu.appendChild(head);

    if (!state.unlocked) {
      const hint = document.createElement("div");
      hint.className = "muted";
      hint.textContent = "Хранилище закрыто";
      menu.appendChild(hint);
    } else if (state.entries.length === 0) {
      const empty = document.createElement("div");
      empty.className = "muted";
      empty.textContent = "Нет сохраненных паролей";
      menu.appendChild(empty);
    } else {
      const list = document.createElement("div");
      list.className = "list";
      for (const entry of state.entries) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "item";
        const title = document.createElement("span");
        title.className = "title";
        title.textContent = entry.title || state.host || "Запись";
        const sub = document.createElement("span");
        sub.className = "sub";
        sub.textContent = entry.username || "Без логина";
        btn.appendChild(title);
        btn.appendChild(sub);
        btn.addEventListener("mousedown", (e) => {
          e.preventDefault();
          callbacks.onSelect(entry);
        });
        list.appendChild(btn);
      }
      menu.appendChild(list);
    }

    if (callbacks.onGenerate) {
      const sep = document.createElement("div");
      sep.className = "sep";
      menu.appendChild(sep);
      const wrap = document.createElement("div");
      wrap.className = "list";
      const gen = document.createElement("button");
      gen.type = "button";
      gen.className = "action";
      gen.textContent = "Сгенерировать пароль";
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

  function renderSaveBar(info, callbacks) {
    const { host, shadow } = createHost("save-bar", {
      top: "14px",
      right: "14px",
    });

    const bar = document.createElement("div");
    bar.className = "bar";

    const title = document.createElement("div");
    title.className = "bar-title";
    title.textContent = `Сохранить пароль для ${info.host} в Mimic (.kdbx)?`;
    bar.appendChild(title);

    const sub = document.createElement("div");
    sub.className = "bar-sub";
    sub.textContent = info.username || "Без логина";
    bar.appendChild(sub);

    const actions = document.createElement("div");
    actions.className = "bar-actions";

    const dismiss = document.createElement("button");
    dismiss.type = "button";
    dismiss.className = "btn";
    dismiss.textContent = "Не сейчас";
    dismiss.addEventListener("click", () => {
      removeByKind("save-bar");
      callbacks.onDismiss();
    });

    const save = document.createElement("button");
    save.type = "button";
    save.className = "btn btn-primary";
    save.textContent = "Сохранить";
    save.addEventListener("click", async () => {
      save.disabled = true;
      save.textContent = "Сохранение...";
      const ok = await callbacks.onSave();
      if (ok) {
        save.textContent = "Сохранено";
        setTimeout(() => removeByKind("save-bar"), 700);
      } else {
        save.disabled = false;
        save.textContent = "Сохранить";
      }
    });

    actions.appendChild(dismiss);
    actions.appendChild(save);
    bar.appendChild(actions);
    shadow.appendChild(bar);
    return host;
  }

  window.__mimicVaultUi = {
    renderDropdown,
    renderSaveBar,
    closeDropdown: () => removeByKind("dropdown"),
    closeSaveBar: () => removeByKind("save-bar"),
    isDropdownOpen: () => Boolean(document.querySelector(`[${HOST_ATTR}="dropdown"]`)),
    containsTarget: (node) => {
      const dd = document.querySelector(`[${HOST_ATTR}="dropdown"]`);
      return Boolean(dd && (dd === node || dd.contains(node)));
    },
  };
})();
