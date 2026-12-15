use mimic_ui::render_index_html;
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn ui_assets_have_clean_russian_copy_modern_layout_and_no_ai_artifacts() {
    let rendered = render_index_html();
    for label in [
        "Профили",
        "Запущенные",
        "Прокси",
        "Пароли",
        "Папки",
        "Теги",
        "Быстрый профиль",
        "Новый профиль",
        "Массовый импорт",
        "Движок браузера",
        "Без прокси",
        "Из сохранённых",
        "Указать вручную",
        "Расширенные параметры",
        "Сохранить",
        "id=\"engine-card\"",
        "id=\"editor-backdrop\"",
        "id=\"import-backdrop\"",
        "id=\"confirm-backdrop\"",
    ] {
        assert!(
            rendered.contains(label),
            "missing required UI element/label: {label}"
        );
    }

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
        assert!(
            !rendered.contains(placeholder),
            "unreplaced asset placeholder: {placeholder}"
        );
    }

    let assets_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("mimic-ui/assets");
    let mut contents = vec![("rendered.html".to_string(), rendered)];
    for entry in fs::read_dir(&assets_dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_file() {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if name.ends_with(".js") {
                let out = Command::new("node").arg("--check").arg(&path).output().unwrap();
                assert!(
                    out.status.success(),
                    "JS syntax error in {name}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            contents.push((name, fs::read_to_string(&path).unwrap()));
        }
    }

    let forbidden_words = [
        "интеллектуальн",
        "умный",
        "нейро",
        "магическ",
        "seamless",
        "next-gen",
        "powered by",
        "linear-gradient",
    ];
    let forbidden_dialogs = [
        "window.confirm",
        "window.prompt",
        "window.alert",
        "confirm(",
        "prompt(",
        "alert(",
    ];

    for (name, body) in &contents {
        let lower = body.to_lowercase();
        for word in forbidden_words {
            assert!(!lower.contains(word), "forbidden word '{word}' in {name}");
        }
        if name.ends_with(".js") || name == "rendered.html" {
            for call in forbidden_dialogs {
                assert!(
                    !body.contains(call),
                    "forbidden native browser dialog '{call}' in {name}"
                );
            }
        }
        for ch in body.chars() {
            let cp = ch as u32;
            let is_emoji = (0x1F300..=0x1FAFF).contains(&cp)
                || (0x2600..=0x27BF).contains(&cp)
                || cp == 0xFE0F;
            assert!(!is_emoji, "forbidden emoji U+{cp:04X} found in {name}");
        }
    }
}
