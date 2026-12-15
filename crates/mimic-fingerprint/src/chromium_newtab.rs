use mimic_core::FingerprintSpec;

const NEWTAB_CSS: &str = include_str!("../assets/newtab.css");
const NEWTAB_JS: &str = include_str!("../assets/newtab.js");

pub struct NewTabAssets {
    pub html: String,
    pub css: &'static str,
    pub js: &'static str,
}

pub fn generate_newtab_assets(spec: &FingerprintSpec) -> NewTabAssets {
    NewTabAssets {
        html: render_newtab_html(spec),
        css: NEWTAB_CSS,
        js: NEWTAB_JS,
    }
}

fn render_newtab_html(spec: &FingerprintSpec) -> String {
    let major = spec
        .browser_version
        .split('.')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let browser_label = match major {
        Some(ver) => format!("{} {ver}", spec.target_browser.as_str()),
        None => spec.target_browser.as_str().to_string(),
    };

    let identity = format!(
        "{browser_label} \u{00b7} {} \u{00b7} {} \u{00b7} {}",
        spec.target_os.as_str(),
        spec.timezone.trim(),
        spec.locale.trim()
    );

    let lang = escape_html(spec.locale.trim());
    let identity_escaped = escape_html(&identity);

    format!(
        r##"<!doctype html>
<html lang="{lang}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="color-scheme" content="light dark">
  <title>New Tab</title>
  <link rel="stylesheet" href="newtab.css">
</head>
<body>
  <main class="shell">
    <header class="brand">
      <svg class="brand-mark" width="24" height="24" viewBox="0 0 24 24" fill="none" aria-hidden="true">
        <path d="M10.2 8.5H14Q15.4 8.5 15 9.9L13.7 14.9C13 17.6 10.8 19.5 8 19.5H4.4Q3 19.5 3.4 18.1L4.7 13.1C5.4 10.4 7.6 8.5 10.2 8.5Z" fill="#3B82F6"/>
        <path d="M15.8 4.5H19.6Q21 4.5 20.6 5.9L19.3 10.9C18.6 13.6 16.4 15.5 13.6 15.5H10Q8.6 15.5 9 14.1L10.3 9.1C11 6.4 13.2 4.5 15.8 4.5Z" fill="currentColor" fill-opacity="0.88"/>
      </svg>
      <span class="brand-name">Mimic</span>
    </header>

    <form id="nav-form" class="search-form" novalidate>
      <span class="search-icon" aria-hidden="true">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <circle cx="11" cy="11" r="7"/>
          <path d="M20 20l-3.8-3.8"/>
        </svg>
      </span>
      <input
        id="nav-input"
        class="search-input"
        type="text"
        placeholder="Search or enter address"
        autocomplete="off"
        autocorrect="off"
        autocapitalize="off"
        spellcheck="false"
        autofocus
        aria-label="Search or enter address"
      >
      <button class="search-submit" type="submit" aria-label="Navigate">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M5 12h14"/>
          <path d="M13 6l6 6-6 6"/>
        </svg>
      </button>
    </form>

    <div class="identity-pill" aria-label="Active profile">
      <span class="identity-dot" aria-hidden="true"></span>
      <span class="identity-text">{identity_escaped}</span>
    </div>
  </main>
  <script src="newtab.js"></script>
</body>
</html>
"##
    )
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}
