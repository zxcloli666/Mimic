use crate::cdp::deep::DEEP_DOM_HELPER_JS;

pub fn snapshot_script(max_chars: usize, max_elements: usize) -> String {
    format!(
        r#"(() => {{
{DEEP_DOM_HELPER_JS}
  const clip = (s, n) => String(s || '').replace(/\s+/g, ' ').trim().slice(0, n);
  const center = (el, ctx) => {{
    const r = __vpRect(el, ctx);
    return {{ x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }};
  }};
  const limit = {max_elements};
  const links = [];
  for (const {{ el, ctx }} of __deepQueryAll('a[href]')) {{
    if (!__isVis(el, ctx) || links.length >= limit) continue;
    const c = center(el, ctx);
    links.push({{ index: links.length, text: clip(el.innerText || el.getAttribute('aria-label'), 120), href: el.href || '', x: c.x, y: c.y, selector: __deepUniqueSel(el, ctx) }});
  }}
  const buttons = [];
  for (const {{ el, ctx }} of __deepQueryAll('button, input[type="button"], input[type="submit"], input[type="reset"], [role="button"]')) {{
    if (!__isVis(el, ctx) || buttons.length >= limit) continue;
    const c = center(el, ctx);
    buttons.push({{ index: buttons.length, text: clip(el.innerText || el.value || el.getAttribute('aria-label'), 120), aria_label: clip(el.getAttribute('aria-label'), 80), disabled: !!el.disabled, x: c.x, y: c.y, selector: __deepUniqueSel(el, ctx) }});
  }}
  const inputs = [];
  for (const {{ el, ctx }} of __deepQueryAll('input, textarea, select')) {{
    const tag = el.tagName.toLowerCase();
    const type = tag === 'input' ? (el.type || 'text').toLowerCase() : tag;
    if (tag === 'input' && ['hidden', 'button', 'submit', 'reset'].includes(type)) continue;
    const vis = __isVis(el, ctx);
    if ((!vis && type !== 'file') || inputs.length >= limit) continue;
    const c = center(el, ctx);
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
      selector: __deepUniqueSel(el, ctx)
    }};
    if (type === 'checkbox' || type === 'radio') item.checked = !!el.checked;
    if (tag === 'select') {{
      item.options = Array.from(el.options).slice(0, 100).map((o) => ({{ value: o.value, label: clip(o.text, 80), selected: o.selected }}));
    }}
    inputs.push(item);
  }}
  const rawText = __deepText();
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
{DEEP_DOM_HELPER_JS}
  const selector = {sel_json};
  const targetText = {text_json};
  let hit = null;
  if (selector) {{
    hit = __deepQuery(selector);
  }} else if (targetText) {{
    const needle = targetText.trim().toLowerCase();
    const candidates = __deepQueryAll('a, button, [role="button"], input[type="submit"], input[type="button"], label, summary, [onclick]');
    for (const c of candidates) {{
      if (!__isVis(c.el, c.ctx)) continue;
      const t = (c.el.innerText || c.el.value || c.el.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().toLowerCase();
      if (t === needle) {{ hit = c; break; }}
    }}
    if (!hit) {{
      for (const c of candidates) {{
        if (!__isVis(c.el, c.ctx)) continue;
        const t = (c.el.innerText || c.el.value || c.el.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().toLowerCase();
        if (t.includes(needle)) {{ hit = c; break; }}
      }}
    }}
    if (!hit) {{
      for (const ctx of __collectContexts()) {{
        const start = ctx.root === ctx.doc ? (ctx.doc.body || ctx.doc.documentElement) : ctx.root;
        if (!start) continue;
        const walker = ctx.doc.createTreeWalker(start, NodeFilter.SHOW_ELEMENT);
        let node;
        while ((node = walker.nextNode())) {{
          if (!__isVis(node, ctx) || node.children.length > 3) continue;
          const t = (node.innerText || node.textContent || '').replace(/\s+/g, ' ').trim().toLowerCase();
          if (t === needle || (t.length <= 160 && t.includes(needle))) {{ hit = {{ el: node, ctx }}; break; }}
        }}
        if (hit) break;
      }}
    }}
  }}
  if (!hit) return {{ found: false }};
  hit.el.scrollIntoView({{ block: 'center', inline: 'center', behavior: 'instant' }});
  const r = __vpRect(hit.el, hit.ctx);
  return {{
    found: true,
    x: r.left + r.width / 2,
    y: r.top + r.height / 2,
    width: r.width,
    height: r.height,
    tag: hit.el.tagName.toLowerCase()
  }};
}})()"#
    )
}

pub fn dom_click_fallback_script(selector: Option<&str>, text: Option<&str>) -> String {
    let sel_json = serde_json::to_string(&selector).unwrap_or_else(|_| "null".to_string());
    let text_json = serde_json::to_string(&text).unwrap_or_else(|_| "null".to_string());
    format!(
        r#"(() => {{
{DEEP_DOM_HELPER_JS}
  const selector = {sel_json};
  const targetText = {text_json};
  let hit = selector ? __deepQuery(selector) : null;
  if (!hit && targetText) {{
    const needle = targetText.trim().toLowerCase();
    for (const c of __deepQueryAll('a, button, [role="button"], input[type="submit"], input[type="button"], label')) {{
      const t = (c.el.innerText || c.el.value || c.el.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().toLowerCase();
      if (t.includes(needle)) {{ hit = c; break; }}
    }}
  }}
  if (!hit) return false;
  hit.el.click();
  return true;
}})()"#
    )
}

pub fn focus_input_script(selector: &str, clear: bool) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
{DEEP_DOM_HELPER_JS}
  const hit = __deepQuery({sel_json});
  if (!hit) return {{ found: false }};
  const el = hit.el;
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

pub fn dispatch_change_script(selector: &str) -> String {
    let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
{DEEP_DOM_HELPER_JS}
  const hit = __deepQuery({sel_json});
  if (hit) hit.el.dispatchEvent(new Event('change', {{ bubbles: true }}));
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
{DEEP_DOM_HELPER_JS}
  const hit = __deepQuery({sel_json});
  const el = hit ? hit.el : null;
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
{DEEP_DOM_HELPER_JS}
  const selector = {sel_json};
  const wantText = {text_json};
  const needVisible = {visible};
  if (selector) {{
    const hit = __deepQuery(selector);
    if (!hit) return false;
    return needVisible ? __isVis(hit.el, hit.ctx) : true;
  }}
  if (wantText) {{
    return __deepText().toLowerCase().includes(wantText.toLowerCase());
  }}
  return false;
}})()"#
    )
}
