pub const DEEP_DOM_HELPER_JS: &str = r#"
const __esc = (s) => (window.CSS && CSS.escape) ? CSS.escape(s) : String(s).replace(/([^\w-])/g, '\\$1');
const __collectContexts = () => {
  const out = [];
  const seen = new Set();
  const visit = (root, doc, win, ox, oy, hostPath) => {
    if (!root || seen.has(root)) return;
    seen.add(root);
    out.push({ root, doc, win, ox, oy, hostPath });
    let all;
    try { all = root.querySelectorAll('*'); } catch (_) { return; }
    for (const el of all) {
      if (el.shadowRoot) {
        visit(el.shadowRoot, doc, win, ox, oy, hostPath.concat([el]));
      }
      if (el.tagName === 'IFRAME' || el.tagName === 'FRAME') {
        try {
          const cdoc = el.contentDocument;
          const cwin = el.contentWindow;
          if (cdoc && cwin) {
            const r = el.getBoundingClientRect();
            visit(cdoc, cdoc, cwin, ox + r.left, oy + r.top, hostPath.concat([el]));
          }
        } catch (_) {}
      }
    }
  };
  visit(document, document, window, 0, 0, []);
  return out;
};
const __localSel = (el, root) => {
  if (el.id) {
    const s = '#' + __esc(el.id);
    try { if (root.querySelectorAll(s).length === 1) return s; } catch (_) {}
  }
  const tag = el.tagName.toLowerCase();
  for (const attr of ['data-testid', 'name', 'aria-label', 'placeholder']) {
    const v = el.getAttribute(attr);
    if (v && v.length <= 80) {
      const s = `${tag}[${attr}="${v.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"]`;
      try { if (root.querySelectorAll(s).length === 1) return s; } catch (_) {}
    }
  }
  const parts = [];
  let cur = el;
  while (cur && cur.nodeType === 1 && parts.length < 6) {
    const t = cur.tagName.toLowerCase();
    if (cur.id) { parts.unshift('#' + __esc(cur.id)); break; }
    let idx = 1, sib = cur.previousElementSibling;
    while (sib) { if (sib.tagName === cur.tagName) idx++; sib = sib.previousElementSibling; }
    parts.unshift(`${t}:nth-of-type(${idx})`);
    cur = cur.parentElement;
  }
  return parts.join(' > ');
};
const __deepUniqueSel = (el, ctx) => {
  const segs = [];
  let curRoot = document;
  for (const host of ctx.hostPath) {
    segs.push(__localSel(host, curRoot));
    if (host.shadowRoot) curRoot = host.shadowRoot;
    else if (host.contentDocument) curRoot = host.contentDocument;
  }
  segs.push(__localSel(el, ctx.root));
  return segs.join(' >>> ');
};
const __pierceQuery = (selector) => {
  const parts = selector.split('>>>').map((s) => s.trim()).filter(Boolean);
  if (!parts.length) return null;
  let root = document, doc = document, win = window, ox = 0, oy = 0, hostPath = [];
  for (let i = 0; i < parts.length; i++) {
    let found = null;
    try { found = root.querySelector(parts[i]); } catch (_) { return null; }
    if (!found) return null;
    if (i === parts.length - 1) return { el: found, ctx: { root, doc, win, ox, oy, hostPath } };
    if (found.shadowRoot) {
      hostPath = hostPath.concat([found]);
      root = found.shadowRoot;
    } else if (found.tagName === 'IFRAME' || found.tagName === 'FRAME') {
      try {
        const cdoc = found.contentDocument, cwin = found.contentWindow;
        if (!cdoc || !cwin) return null;
        const r = found.getBoundingClientRect();
        ox += r.left; oy += r.top;
        hostPath = hostPath.concat([found]);
        root = cdoc; doc = cdoc; win = cwin;
      } catch (_) { return null; }
    } else {
      return null;
    }
  }
  return null;
};
const __deepQuery = (selector) => {
  if (!selector) return null;
  if (selector.includes('>>>')) return __pierceQuery(selector);
  const ctxs = __collectContexts();
  for (const ctx of ctxs) {
    try {
      const el = ctx.root.querySelector(selector);
      if (el) return { el, ctx };
    } catch (_) {}
  }
  return null;
};
const __deepQueryAll = (selector) => {
  const res = [];
  if (!selector) return res;
  if (selector.includes('>>>')) {
    const one = __pierceQuery(selector);
    if (one) res.push(one);
    return res;
  }
  for (const ctx of __collectContexts()) {
    try {
      for (const el of ctx.root.querySelectorAll(selector)) res.push({ el, ctx });
    } catch (_) {}
  }
  return res;
};
const __isVis = (el, ctx) => {
  if (!el || !el.getBoundingClientRect) return false;
  const s = (ctx.win || window).getComputedStyle(el);
  if (!s || s.display === 'none' || s.visibility === 'hidden' || parseFloat(s.opacity) === 0) return false;
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0;
};
const __vpRect = (el, ctx) => {
  const r = el.getBoundingClientRect();
  return { left: r.left + ctx.ox, top: r.top + ctx.oy, width: r.width, height: r.height };
};
const __deepText = () => {
  const chunks = [];
  for (const ctx of __collectContexts()) {
    const src = ctx.root === ctx.doc ? ctx.doc.body : ctx.root;
    if (!src) continue;
    const t = (src.innerText || src.textContent || '').trim();
    if (t) chunks.push(t);
  }
  return chunks.join('\n');
};
"#;
