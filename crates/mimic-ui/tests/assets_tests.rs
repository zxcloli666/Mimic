use mimic_ui::{
    APP_JS, COMPONENTS_CSS, EDITOR_MODAL_JS, ICONS_JS, INDEX_HTML_TEMPLATE, IPC_JS, LAYOUT_CSS,
    MODAL_CSS, PROFILES_VIEW_JS, PROXIES_VIEW_JS, SIDEBAR_JS, STATE_JS, TOKENS_CSS, VAULT_VIEW_JS,
    render_index_html,
};

#[test]
fn rendered_html_inlines_assets_and_has_clean_russian_copy() {
    let html = render_index_html();
    for placeholder in [
        "/*__TOKENS_CSS__*/",
        "/*__LAYOUT_CSS__*/",
        "/*__COMPONENTS_CSS__*/",
        "/*__MODAL_CSS__*/",
        "/*__ICONS_JS__*/",
        "/*__IPC_JS__*/",
        "/*__STATE_JS__*/",
        "/*__SIDEBAR_JS__*/",
        "/*__PROFILES_VIEW_JS__*/",
        "/*__PROXIES_VIEW_JS__*/",
        "/*__VAULT_VIEW_JS__*/",
        "/*__EDITOR_MODAL_JS__*/",
        "/*__APP_JS__*/",
    ] {
        assert!(!html.contains(placeholder), "unreplaced placeholder: {placeholder}");
    }

    for label in [
        "Профили",
        "Запущенные",
        "Прокси",
        "Пароли",
        "Папки",
        "Теги",
        "Новый профиль",
        "Быстрый профиль",
        "Сохранить",
    ] {
        assert!(html.contains(label), "missing required UI label: {label}");
    }
}

#[test]
fn assets_have_zero_ai_buzzwords_emojis_or_native_dialogs_and_fit_line_budget() {
    let files = [
        ("index.html", INDEX_HTML_TEMPLATE),
        ("tokens.css", TOKENS_CSS),
        ("layout.css", LAYOUT_CSS),
        ("components.css", COMPONENTS_CSS),
        ("modal.css", MODAL_CSS),
        ("icons.js", ICONS_JS),
        ("ipc.js", IPC_JS),
        ("state.js", STATE_JS),
        ("sidebar.js", SIDEBAR_JS),
        ("profiles_view.js", PROFILES_VIEW_JS),
        ("proxies_view.js", PROXIES_VIEW_JS),
        ("vault_view.js", VAULT_VIEW_JS),
        ("editor_modal.js", EDITOR_MODAL_JS),
        ("app.js", APP_JS),
    ];

    let forbidden_words = [
        "интеллектуальн",
        "умный",
        "нейро",
        "магическ",
        "seamless",
        "next-gen",
        "powered by",
    ];

    for (name, content) in files {
        let lines = content.lines().count();
        assert!(lines <= 300, "{name} exceeds 300 lines ({lines})");

        let lower = content.to_lowercase();
        for word in forbidden_words {
            assert!(!lower.contains(word), "{name} contains forbidden word {word}");
        }

        for ch in content.chars() {
            let code = ch as u32;
            let is_emoji = (0x1F300..=0x1FAFF).contains(&code)
                || (0x2600..=0x27BF).contains(&code);
            assert!(!is_emoji, "{name} contains emoji character {ch:?}");
        }
    }

    for (name, js) in [
        ("icons.js", ICONS_JS),
        ("ipc.js", IPC_JS),
        ("state.js", STATE_JS),
        ("sidebar.js", SIDEBAR_JS),
        ("profiles_view.js", PROFILES_VIEW_JS),
        ("proxies_view.js", PROXIES_VIEW_JS),
        ("vault_view.js", VAULT_VIEW_JS),
        ("editor_modal.js", EDITOR_MODAL_JS),
        ("app.js", APP_JS),
    ] {
        for forbidden_call in [
            "window.confirm",
            "window.prompt",
            "window.alert",
            "confirm(",
            "prompt(",
            "alert(",
        ] {
            assert!(
                !js.contains(forbidden_call),
                "{name} must not use native browser dialog {forbidden_call}"
            );
        }
    }
}
