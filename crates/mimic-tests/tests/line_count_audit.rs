use std::fs;
use std::path::{Path, PathBuf};

const MAX_LINES: usize = 300;
const AUDITED_EXTS: &[&str] = &["rs", "html", "css", "js"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "target" || name == ".git" {
                continue;
            }
            collect_files(&path, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && AUDITED_EXTS.contains(&ext)
        {
            out.push(path);
        }
    }
}

#[test]
fn all_source_files_are_at_most_300_lines() {
    let root = workspace_root();
    let mut files = Vec::new();
    for top in ["crates", "apps"] {
        let dir = root.join(top);
        if dir.exists() {
            collect_files(&dir, &mut files);
        }
    }
    files.sort();
    assert!(!files.is_empty(), "expected audited source files");

    let mut violations = Vec::new();
    for path in &files {
        let content = fs::read_to_string(path).unwrap_or_else(|e| {
            panic!("failed reading {}: {e}", path.display());
        });
        let lines = content.lines().count();
        if lines > MAX_LINES {
            let rel = path.strip_prefix(&root).unwrap_or(path);
            violations.push(format!("{} ({lines} lines > {MAX_LINES})", rel.display()));
        }
    }

    assert!(
        violations.is_empty(),
        "files exceeding {MAX_LINES} lines:\n{}",
        violations.join("\n")
    );
}
