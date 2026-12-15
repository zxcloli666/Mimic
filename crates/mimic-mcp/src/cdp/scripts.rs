pub fn snapshot_script(max_chars: usize) -> String {
    format!(
        r#"(() => {{
  const esc = (s) => (window.CSS && CSS.escape) ? CSS.escape(s) : String(s).replace(/([^\w-])/g, '\\$1');
  const isVisible = (el) => {{
    if (!el || !el.getBoundingClientRect) return false;
    const style = window.getComputedStyle(el);
    if (!style || style.display === 'none' || style.visibility === 'hidden' || parseFloat(style.opacity) === 0) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }};
  const uniqueSel = (el) => {{
    if (el.id) {{
      const s = '#' + esc(el.id);
      if (document.querySelectorAll(s).length === 1) return s;
    }}
    const tag = el.tagName.toLowerCase();
    for (const attr of ['data-testid', 'name', 'aria-label', 'placeholder']) {{
      const v = el.getAttribute(attr);
      if (v && v.length <= 80) {{
        const s = `${{tag}}[${{attr}}="${{v.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}}"]`;
        try {{ if (document.querySelectorAll(s).length === 1) return s; }} catch (_) {{}}
      }}
    }}
    const parts = [];
    let cur = el;
    while (cur && cur.nodeType === 1 && parts.length < 6) {{
      const t = cur.tagName.toLowerCase();
      if (cur.id) {{
        parts.unshift('#' + esc(cur.id));
        break;
      }}
      let idx = 1;
      let sib = cur.previousElementSibling;
      while (sib) {{
        if (sib.tagName === cur.tagName) idx++;
        sib = sib.previousElementSibling;
      }}
      parts.unshift(`${{t}}:nth-of-type(${{idx}})`);
      cur = cur.parentElement;
    }}
    return parts.join(' > ');
  }};
  const center = (el) => {{
    const r = el.getBoundingClientRect();
    return {{ x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }};
  }};
  const clip = (s, n) => String(s || '').replace(/\s+/g, ' ').trim().slice(0, n);
  const links = [];
  for (const el of document.querySelectorAll('a[href]')) {{
    if (!isVisible(el) || links.length >= 80) continue;
    const c = center(el);
    links.push({{ index: links.length, text: clip(el.innerText || el.getAttribute('aria-label'), 120), href: el.href || '', x: c.x, y: c.y, selector: uniqueSel(el) }});
  }}
  const buttons = [];
  for (const el of document.querySelectorAll('button, input[type="button"], input[type="submit"], input[type="reset"], [role="button"]')) {{
    if (!isVisible(el) || buttons.length >= 80) continue;
    const c = center(el);
    buttons.push({{ index: buttons.length, text: clip(el.innerText || el.value || el.getAttribute('aria-label'), 120), aria_label: clip(el.getAttribute('aria-label'), 80), disabled: !!el.disabled, x: c.x, y: c.y, selector: uniqueSel(el) }});
  }}
  const inputs = [];
  for (const el of document.querySelectorAll('input, textarea, select')) {{
    if (el.tagName === 'INPUT' && ['hidden', 'button', 'submit', 'reset'].includes((el.type || '').toLowerCase())) continue;
    if (!isVisible(el) || inputs.length >= 80) continue;
    const c = center(el);
    const tag = el.tagName.toLowerCase();
    const type = tag === 'input' ? (el.type || 'text').toLowerCase() : tag;
    const item = {{
      index: inputs.length,
      tag,
      type,
      name: el.getAttribute('name') || '',
      placeholder: el.getAttribute('placeholder') || '',
      aria_label: el.getAttribute('aria-label') || '',
      value: type === 'password' ? '' : clip(el.value, 160),
      x: c.x,
      y: c.y,
      selector: uniqueSel(el)
    }};
    if (type === 'checkbox' || type === 'radio') item.checked = !!el.checked;
    if (tag === 'select') {{
      item.options = Array.from(el.options).slice(0, 30).map((o) => ({{ value: o.value, label: clip(o.text, 80), selected: o.selected }}));
    }}
    inputs.push(item);
  }}
  const rawText = (document.body && document.body.innerText) ? document.body.innerText.trim() : '';
  return {{
    url: location.href,
    title: document.title || '',
    ready_state: document.readyState,
    text: rawText.slice(0, {max_chars}),
    text_truncated: rawText.length > {max_chars},
    links,
    buttons,
    inputs
  }};
}})()"#
    )
}

pub fn locate_target_script(selector: Option<&str>, text: Option<&str>) -> String {
    let sel_json = serde_json::to_string(&selector).unwrap_or_else(|_| "null".to_string());
    let text_json = serde_json::to_string(&text).unwrap_or_else(|_| "null".to_string());
    format!(
        r#"(() => {{
  const selector = {sel_json};
  const targetText = {text_json};
  const isVis = (el) => {{
    const s = window.getComputedStyle(el);
    if (!s || s.display === 'none' || s.visibility === 'hidden') return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }};
  let el = null;
  if (selector) {{
    el = document.querySelector(selector);
  }} else if (targetText) {{
    const needle = targetText.trim().toLowerCase();
    const candidates = document.querySelectorAll('a, button, [role="button"], input[type="submit"], input[type="button"], label, summary, [onclick]');
    for (const c of candidates) {{
      if (!isVis(c)) continue;
      const t = (c.innerText || c.value || c.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().toLowerCase();
      if (t === needle) {{ el = c; break; }}
    }}
    if (!el) {{
      for (const c of candidates) {{
        if (!isVis(c)) continue;
        const t = (c.innerText || c.value || c.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().toLowerCase();
        if (t.includes(needle)) {{ el = c; break; }}
      }}
    }}
    if (!el) {{
      const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_ELEMENT);
      let node;
      while ((node = walker.nextNode())) {{
        if (!isVis(node) || node.children.length > 3) continue;
        const t = (node.innerText || '').replace(/\s+/g, ' ').trim().toLowerCase();
        if (t === needle || (t.length <= 160 && t.includes(needle))) {{ el = node; break; }}
      }}
    }}
  }}
  if (!el) return {{ found: false }};
  el.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
  const r = el.getBoundingClientRect();
  return {{
    found: true,
    x: r.left + r.width / 2,
    y: r.top + r.height / 2,
    width: r.width,
    height: r.height,
    tag: el.tagName.toLowerCase()
  }};
}})()"#
    )
}

pub fn dom_click_fallback_script(selector: Option<&str>, text: Option<&str>) -> String {
    let sel_json = serde_json::to_string(&selector).unwrap_or_else(|_| "null".to_string());
    let text_json = serde_json::to_string(&text).unwrap_or_else(|_| "null".to_string());
    format!(
        r#"(() => {{
  const selector = {sel_json};
  const targetText = {text_json};
  let el = selector ? document.querySelector(selector) : null;
  if (!el && targetText) {{
    const needle = targetText.trim().toLowerCase();
    for (const c of document.querySelectorAll('a, button, [role="button"], input[type="submit"], input[type="button"], label')) {{
      const t = (c.innerText || c.value || c.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().toLowerCase();
      if (t.includes(needle)) {{ el = c; break; }}
    }}
  }}
  if (!el) return false;
  el.click();
  return true;
}})()"#
    )
}

pub fn focus_input_script(selector: &str, clear: bool) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const el = document.querySelector({sel_json});
  if (!el) return {{ found: false }};
  el.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
  el.focus();
  if ({clear}) {{
    if ('value' in el) {{
      el.value = '';
      el.dispatchEvent(new Event('input', {{ bubbles: true }}));
      el.dispatchEvent(new Event('change', {{ bubbles: true }}));
    }} else if (el.isContentEditable) {{
      el.textContent = '';
    }}
  }} else if (typeof el.setSelectionRange === 'function' && typeof el.value === 'string') {{
    const len = el.value.length;
    try {{ el.setSelectionRange(len, len); }} catch (_) {{}}
  }}
  return {{ found: true, tag: el.tagName.toLowerCase() }};
}})()"#
    )
}

pub fn select_option_script(
    selector: &str,
    value: Option<&str>,
    label: Option<&str>,
) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_string());
    let val_json = serde_json::to_string(&value).unwrap_or_else(|_| "null".to_string());
    let lbl_json = serde_json::to_string(&label).unwrap_or_else(|_| "null".to_string());
    format!(
        r#"(() => {{
  const el = document.querySelector({sel_json});
  if (!el || el.tagName.toLowerCase() !== 'select') return {{ ok: false, error: 'select element not found' }};
  const wantVal = {val_json};
  const wantLbl = {lbl_json};
  let chosen = null;
  for (const opt of el.options) {{
    if (wantVal !== null && opt.value === wantVal) {{ chosen = opt; break; }}
    if (wantLbl !== null && opt.text.trim().toLowerCase() === wantLbl.trim().toLowerCase()) {{ chosen = opt; break; }}
  }}
  if (!chosen && wantLbl !== null) {{
    const needle = wantLbl.trim().toLowerCase();
    for (const opt of el.options) {{
      if (opt.text.trim().toLowerCase().includes(needle)) {{ chosen = opt; break; }}
    }}
  }}
  if (!chosen) return {{ ok: false, error: 'matching option not found' }};
  el.value = chosen.value;
  chosen.selected = true;
  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  return {{ ok: true, value: chosen.value, label: chosen.text.trim() }};
}})()"#
    )
}

pub fn wait_condition_script(selector: Option<&str>, text: Option<&str>, visible: bool) -> String {
    let sel_json = serde_json::to_string(&selector).unwrap_or_else(|_| "null".to_string());
    let text_json = serde_json::to_string(&text).unwrap_or_else(|_| "null".to_string());
    format!(
        r#"(() => {{
  const selector = {sel_json};
  const wantText = {text_json};
  const needVisible = {visible};
  const isVis = (el) => {{
    if (!el || !el.getBoundingClientRect) return false;
    const s = window.getComputedStyle(el);
    if (!s || s.display === 'none' || s.visibility === 'hidden' || parseFloat(s.opacity) === 0) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }};
  if (selector) {{
    const el = document.querySelector(selector);
    if (!el) return false;
    return needVisible ? isVis(el) : true;
  }}
  if (wantText) {{
    const body = document.body ? document.body.innerText : '';
    return body.toLowerCase().includes(wantText.toLowerCase());
  }}
  return false;
}})()"#
    )
}
