(() => {
  const HOST_ATTR = "data-mimic-vault-ui";

  const KEY_SVG =
    '<svg viewBox="0 0 20 20" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="7.5" cy="10" r="3.5"/><path d="M11 10h6.5M15 10v2.5M17.5 10v2"/></svg>';
  const EYE_SVG =
    '<svg viewBox="0 0 20 20" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M2 10s3-5 8-5 8 5 8 5-3 5-8 5-8-5-8-5z"/><circle cx="10" cy="10" r="2.2"/></svg>';

  const STYLES = `
:host { all: initial; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Inter, sans-serif; }
.menu, .bar {
  box-sizing: border-box;
  color: #111827;
  background: #ffffff;
  border: 1px solid rgba(17, 24, 39, 0.14);
  border-radius: 11px;
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.16);
  font-size: 13px;
  line-height: 1.35;
}
.menu { width: 296px; max-width: calc(100vw - 16px); overflow: hidden; }
.head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 11px 7px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: #4b5563;
  border-bottom: 1px solid rgba(17, 24, 39, 0.08);
}
.head-host { font-weight: 400; color: #6b7280; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 155px; }
.search-wrap { padding: 6px 8px 4px; }
.field-input {
  width: 100%;
  box-sizing: border-box;
  padding: 6px 9px;
  border-radius: 7px;
  border: 1px solid rgba(17, 24, 39, 0.16);
  background: #f9fafb;
  color: inherit;
  font: inherit;
  font-size: 12px;
  outline: none;
}
.field-input:focus { border-color: #2563eb; background: #ffffff; }
.list { max-height: 204px; overflow-y: auto; padding: 4px; }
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
.item:hover, .action:hover { background: rgba(37, 99, 235, 0.10); }
.title { font-weight: 500; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.sub { font-size: 11.5px; color: #6b7280; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.muted { padding: 9px 11px; font-size: 12px; color: #6b7280; }
.sep { height: 1px; background: rgba(17, 24, 39, 0.08); margin: 2px 0; }
.action { flex-direction: row; align-items: center; gap: 6px; font-weight: 500; color: #2563eb; }
.unlock-box { padding: 9px 10px 10px; display: flex; flex-direction: column; gap: 7px; }
.err { font-size: 11.5px; color: #dc2626; min-height: 14px; }
.bar { width: 344px; max-width: calc(100vw - 24px); padding: 13px 14px; }
.bar-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 8px; margin-bottom: 9px; }
.bar-title { font-size: 13.5px; font-weight: 600; }
.bar-sub { font-size: 11.5px; color: #6b7280; word-break: break-all; margin-top: 2px; }
.form-row { display: flex; flex-direction: column; gap: 3px; margin-bottom: 8px; }
.form-label { font-size: 11px; font-weight: 500; color: #6b7280; }
.pw-row { display: flex; gap: 6px; align-items: center; }
.eye-btn {
  display: inline-flex; align-items: center; justify-content: center;
  width: 30px; height: 30px; flex-shrink: 0;
  border-radius: 7px; border: 1px solid rgba(17, 24, 39, 0.16);
  background: transparent; color: #4b5563; cursor: pointer;
}
.eye-btn:hover { background: rgba(17, 24, 39, 0.06); }
.scope-row { display: flex; gap: 6px; margin-bottom: 10px; }
.scope-btn {
  flex: 1; padding: 5px 8px; border-radius: 7px; font: inherit; font-size: 11.5px;
  border: 1px solid rgba(17, 24, 39, 0.14); background: transparent; color: #4b5563; cursor: pointer;
}
.scope-btn.active { background: rgba(37, 99, 235, 0.12); border-color: #2563eb; color: #1d4ed8; font-weight: 500; }
.bar-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 6px; }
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
.btn:disabled { opacity: 0.6; cursor: default; }
.btn-primary { background: #2563eb; border-color: #2563eb; color: #ffffff; }
.btn-primary:hover { background: #1d4ed8; }
.key-btn {
  position: fixed;
  pointer-events: auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border-radius: 6px;
  border: 1px solid rgba(17, 24, 39, 0.12);
  background: rgba(255, 255, 255, 0.92);
  color: #374151;
  cursor: pointer;
  padding: 0;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.10);
  transition: background 0.12s, color 0.12s, border-color 0.12s;
}
.key-btn:hover { background: #2563eb; border-color: #2563eb; color: #ffffff; }
@media (prefers-color-scheme: dark) {
  .menu, .bar {
    color: #f3f4f6;
    background: #18181b;
    border-color: rgba(255, 255, 255, 0.14);
    box-shadow: 0 12px 34px rgba(0, 0, 0, 0.50);
  }
  .head, .sub, .muted, .bar-sub, .head-host, .form-label { color: #a1a1aa; }
  .head { border-color: rgba(255, 255, 255, 0.10); }
  .sep { background: rgba(255, 255, 255, 0.10); }
  .field-input { background: #27272a; border-color: rgba(255, 255, 255, 0.16); color: #f4f4f5; }
  .field-input:focus { border-color: #60a5fa; background: #1f1f23; }
  .item:hover, .action:hover { background: rgba(96, 165, 250, 0.16); }
  .action { color: #60a5fa; }
  .eye-btn, .scope-btn, .btn { border-color: rgba(255, 255, 255, 0.16); color: #e4e4e7; }
  .eye-btn:hover, .btn:hover { background: rgba(255, 255, 255, 0.08); }
  .scope-btn.active { background: rgba(59, 130, 246, 0.22); border-color: #60a5fa; color: #93c5fd; }
  .btn-primary { background: #3b82f6; border-color: #3b82f6; color: #ffffff; }
  .btn-primary:hover { background: #2563eb; }
  .key-btn { background: rgba(24, 24, 27, 0.92); border-color: rgba(255, 255, 255, 0.18); color: #d4d4d8; }
  .key-btn:hover { background: #3b82f6; border-color: #3b82f6; color: #ffffff; }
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

  function containsKind(kind, node) {
    const host = document.querySelector(`[${HOST_ATTR}="${kind}"]`);
    if (!host || !node) return false;
    if (host === node || host.contains(node)) return true;
    const root = typeof node.getRootNode === "function" ? node.getRootNode() : null;
    return Boolean(root && root.host === host);
  }

  window.__mimicVaultUiCore = {
    HOST_ATTR,
    KEY_SVG,
    EYE_SVG,
    removeByKind,
    createHost,
    containsKind,
  };
})();
