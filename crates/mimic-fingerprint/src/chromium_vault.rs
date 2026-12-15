const VAULT_UI_JS: &str = include_str!("../assets/vault_ui.js");
const VAULT_AUTOFILL_JS: &str = include_str!("../assets/vault_autofill.js");

pub struct VaultExtensionAssets {
    pub background_js: String,
    pub ui_js: &'static str,
    pub autofill_js: &'static str,
}

pub fn generate_vault_extension_assets(
    profile_id: &str,
    bridge_url: &str,
    token: &str,
) -> VaultExtensionAssets {
    let base_lit = serde_json::to_string(bridge_url.trim_end_matches('/'))
        .unwrap_or_else(|_| "\"\"".to_string());
    let token_lit = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".to_string());
    let profile_lit = serde_json::to_string(profile_id).unwrap_or_else(|_| "\"\"".to_string());

    let background_js = format!(
        r#"const BRIDGE_URL = {base_lit};
const BRIDGE_TOKEN = {token_lit};
const PROFILE_ID = {profile_lit};

async function bridgeRequest(path, method, body) {{
  const headers = {{
    "X-Mimic-Vault-Token": BRIDGE_TOKEN,
  }};
  const init = {{ method, headers }};
  if (body !== undefined) {{
    headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(body);
  }}
  const res = await fetch(`${{BRIDGE_URL}}${{path}}`, init);
  if (!res.ok) {{
    return {{ ok: false, status: res.status }};
  }}
  const data = await res.json();
  return {{ ok: true, ...data }};
}}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {{
  if (!msg || typeof msg.type !== "string") {{
    return false;
  }}

  (async () => {{
    try {{
      if (msg.type === "vault_status") {{
        sendResponse(await bridgeRequest("/v1/status", "GET"));
        return;
      }}
      if (msg.type === "vault_match") {{
        const params = new URLSearchParams();
        params.set("url", typeof msg.url === "string" ? msg.url : "");
        if (PROFILE_ID) {{
          params.set("profile_id", PROFILE_ID);
        }}
        sendResponse(await bridgeRequest(`/v1/match?${{params.toString()}}`, "GET"));
        return;
      }}
      if (msg.type === "vault_save") {{
        const payload = {{
          title: typeof msg.title === "string" ? msg.title : "",
          url: typeof msg.url === "string" ? msg.url : "",
          username: typeof msg.username === "string" ? msg.username : "",
          password: typeof msg.password === "string" ? msg.password : "",
          profile_id: PROFILE_ID || null,
        }};
        sendResponse(await bridgeRequest("/v1/save", "POST", payload));
        return;
      }}
      if (msg.type === "vault_generate") {{
        const len = Number.isFinite(msg.length) ? Math.max(8, Math.min(128, Math.trunc(msg.length))) : 20;
        const symbols = msg.symbols !== false ? "true" : "false";
        sendResponse(await bridgeRequest(`/v1/generate?length=${{len}}&symbols=${{symbols}}`, "GET"));
        return;
      }}
      sendResponse({{ ok: false, error: "unknown_message" }});
    }} catch (_err) {{
      sendResponse({{ ok: false, error: "bridge_unreachable" }});
    }}
  }})();

  return true;
}});
"#
    );

    VaultExtensionAssets {
        background_js,
        ui_js: VAULT_UI_JS,
        autofill_js: VAULT_AUTOFILL_JS,
    }
}
