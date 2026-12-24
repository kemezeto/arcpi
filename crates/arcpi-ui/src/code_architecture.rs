//! 代码架构工作区：零依赖的本地只读项目结构 / 清单元数据 / 语言统计扫描。

use std::collections::HashMap;
use std::path::Path;

use crate::fm_state::format_file_size;

const MAX_FILES: usize = 4000;
const MAX_DEPTH: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestInfo {
    pub kind: String,
    pub file: String,
    pub name: Option<String>,
    pub members: Vec<String>,
    pub dependencies: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSummary {
    pub name: String,
    pub rel_path: String,
    pub full_path: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub languages: Vec<(String, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchFile {
    pub name: String,
    pub rel_path: String,
    pub full_path: String,
    pub kind: String,
    pub size_label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchitectureOverview {
    pub root: String,
    pub root_name: String,
    pub total_files: usize,
    pub total_bytes: u64,
    pub modules: Vec<ModuleSummary>,
    pub languages: Vec<(String, usize, u64)>,
    pub manifests: Vec<ManifestInfo>,
    pub dependencies: Vec<String>,
    pub workspace_members: Vec<String>,
    pub entries: Vec<ArchFile>,
    pub truncated: bool,
}

/// 按扩展名映射主要语言标签。
pub fn language_for_file(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" => "Rust",
        "ts" | "tsx" | "mts" | "cts" => "TypeScript",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "py" => "Python",
        "go" => "Go",
        "java" => "Java",
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" => "C/C++",
        "cs" => "C#",
        "rb" => "Ruby",
        "php" => "PHP",
        "swift" => "Swift",
        "kt" | "kts" => "Kotlin",
        "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd" => "Shell",
        "md" | "markdown" => "Markdown",
        "json" | "jsonc" => "JSON",
        "toml" => "TOML",
        "yaml" | "yml" => "YAML",
        "xml" | "svg" => "XML/SVG",
        "css" | "scss" | "less" => "CSS",
        "html" | "htm" | "vue" | "svelte" => "HTML/模板",
        "sql" => "SQL",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" => "图片",
        "lock" => "Lockfile",
        _ => "其他",
    }
}

fn skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "node_modules"
            | "target"
            | "dist"
            | "out"
            | "build"
            | ".next"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".idea"
            | ".vscode"
            | ".turbo"
            | "Kettu-main"
    )
}

fn is_entry_candidate(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("readme")
        || matches!(
            lower.as_str(),
            "cargo.toml"
                | "package.json"
                | "pyproject.toml"
                | "go.mod"
                | "makefile"
                | "dockerfile"
                | "main.rs"
                | "lib.rs"
                | "main.ts"
                | "main.tsx"
                | "index.ts"
                | "index.tsx"
                | "main.py"
                | "app.py"
                | "settings.gradle"
                | "pom.xml"
        )
}

fn collect_modules(
    dir: &Path,
    rel_prefix: &str,
    depth: usize,
    counter: &mut usize,
    truncated: &mut bool,
    languages: &mut HashMap<&'static str, (usize, u64)>,
) -> (usize, u64, HashMap<&'static str, usize>) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut local_langs: HashMap<&'static str, usize> = HashMap::new();
    if depth > MAX_DEPTH {
        return (files, bytes, local_langs);
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return (files, bytes, local_langs);
    };
    for entry in read.flatten() {
        if *counter >= MAX_FILES {
            *truncated = true;
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            if skip_dir(&name) {
                continue;
            }
            let child_rel = if rel_prefix.is_empty() {
                name.clone()
            } else {
                format!("{rel_prefix}/{name}")
            };
            let (cf, cb, cl) =
                collect_modules(&path, &child_rel, depth + 1, counter, truncated, languages);
            files += cf;
            bytes += cb;
            for (k, v) in cl {
                *local_langs.entry(k).or_default() += v;
            }
        } else {
            *counter += 1;
            files += 1;
            let size = meta.len();
            bytes += size;
            let lang = language_for_file(&name);
            *local_langs.entry(lang).or_default() += 1;
            let entry = languages.entry(lang).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += size;
        }
    }
    (files, bytes, local_langs)
}

fn extract_quoted(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quote = false;
    for ch in text.chars() {
        match ch {
            '"' => {
                if in_quote {
                    out.push(std::mem::take(&mut current));
                    in_quote = false;
                } else {
                    in_quote = true;
                }
            }
            _ if in_quote => current.push(ch),
            _ => {}
        }
    }
    out
}

/// 解析 Cargo.toml 的包名、workspace members 与依赖键名。
pub fn parse_cargo_toml(content: &str) -> ManifestInfo {
    let mut info = ManifestInfo {
        kind: "Cargo".to_owned(),
        file: "Cargo.toml".to_owned(),
        name: None,
        members: Vec::new(),
        dependencies: Vec::new(),
    };
    let mut section = String::new();
    let mut in_members = false;
    let mut members_buf = String::new();
    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if in_members {
            members_buf.push_str(line);
            if line.contains(']') {
                in_members = false;
                info.members.extend(extract_quoted(&members_buf));
                members_buf.clear();
            }
            continue;
        }
        if line.starts_with('[') {
            section = line
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim()
                .to_owned();
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            let value = value.trim();
            if section == "package" && key == "name" {
                info.name = extract_quoted(value).into_iter().next();
            } else if section == "workspace" && key == "members" {
                if value.contains('[') {
                    if value.contains(']') {
                        info.members.extend(extract_quoted(value));
                    } else {
                        in_members = true;
                        members_buf.push_str(value);
                    }
                }
            } else if section == "dependencies"
                || section == "dev-dependencies"
                || section == "build-dependencies"
                || section.ends_with(".dependencies")
            {
                let dep = key.trim_matches('"').to_owned();
                if !dep.is_empty() && !info.dependencies.contains(&dep) {
                    info.dependencies.push(dep);
                }
            }
        }
    }
    info.members.sort();
    info.members.dedup();
    info.dependencies.sort();
    info
}

/// 解析 package.json 的名称、workspace 与依赖项。
pub fn parse_package_json(content: &str) -> ManifestInfo {
    let mut info = ManifestInfo {
        kind: "Node".to_owned(),
        file: "package.json".to_owned(),
        name: None,
        members: Vec::new(),
        dependencies: Vec::new(),
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(content) else {
        return info;
    };
    info.name = value
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    if let Some(ws) = value.get("workspaces") {
        if let Some(arr) = ws.as_array() {
            info.members = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
        } else if let Some(arr) = ws.get("packages").and_then(|v| v.as_array()) {
            info.members = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
        }
    }
    for key in ["dependencies", "devDependencies", "peerDependencies"] {
        if let Some(obj) = value.get(key).and_then(|v| v.as_object()) {
            for dep in obj.keys() {
                if !info.dependencies.contains(dep) {
                    info.dependencies.push(dep.clone());
                }
            }
        }
    }
    info.members.sort();
    info.members.dedup();
    info.dependencies.sort();
    info
}

/// 解析 pyproject.toml 的基础项目名称与依赖。
pub fn parse_pyproject_toml(content: &str) -> ManifestInfo {
    let mut info = ManifestInfo {
        kind: "Python".to_owned(),
        file: "pyproject.toml".to_owned(),
        name: None,
        members: Vec::new(),
        dependencies: Vec::new(),
    };
    let mut section = String::new();
    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_owned();
            continue;
        }
        if section == "project" {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "name" {
                    info.name = extract_quoted(value).into_iter().next();
                }
            }
        }
        for quoted in extract_quoted(line) {
            if (section == "project" || section == "project.optional-dependencies")
                && !quoted.trim().is_empty()
                && !info.dependencies.contains(&quoted)
            {
                info.dependencies.push(quoted);
            }
        }
    }
    info.dependencies.sort();
    info
}

fn push_entry(entries: &mut Vec<ArchFile>, path: &Path, rel_path: String) {
    if entries.len() >= 16 {
        return;
    }
    if entries
        .iter()
        .any(|e| e.full_path == path.to_string_lossy())
    {
        return;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if !meta.is_file() {
        return;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !is_entry_candidate(&name) {
        return;
    }
    let kind = if name.to_ascii_lowercase().starts_with("readme") {
        "文档"
    } else if matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("toml") | Some("json") | Some("mod")
    ) || name.eq_ignore_ascii_case("Makefile")
    {
        "配置"
    } else {
        "入口"
    };
    entries.push(ArchFile {
        name,
        rel_path,
        full_path: path.to_string_lossy().into_owned(),
        kind: kind.to_owned(),
        size_label: format_file_size(meta.len()),
    });
}

/// 扫描项目根目录并生成只读架构概览（最多扫描 4000 个文件，深度 5）。
pub fn analyze_architecture(root: &str) -> ArchitectureOverview {
    let root_path = Path::new(root);
    let root_name = root_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_owned());
    let mut overview = ArchitectureOverview {
        root: root.to_owned(),
        root_name,
        ..Default::default()
    };
    if !root_path.is_dir() {
        return overview;
    }
    let mut counter = 0usize;
    let mut languages: HashMap<&'static str, (usize, u64)> = HashMap::new();
    let Ok(read) = std::fs::read_dir(root_path) else {
        return overview;
    };
    let mut root_files = Vec::new();
    let mut subdirs = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            if !skip_dir(&name) {
                subdirs.push((name, path));
            }
        } else {
            root_files.push((name, path));
        }
    }
    root_files.sort_by_key(|a| a.0.to_lowercase());
    subdirs.sort_by_key(|a| a.0.to_lowercase());

    // 根目录文件统计
    let mut root_file_count = 0usize;
    let mut root_bytes = 0u64;
    let mut root_langs: HashMap<&'static str, usize> = HashMap::new();
    for (name, path) in &root_files {
        if let Ok(meta) = std::fs::metadata(path) {
            root_file_count += 1;
            root_bytes += meta.len();
            let lang = language_for_file(name);
            *root_langs.entry(lang).or_default() += 1;
            let e = languages.entry(lang).or_insert((0, 0));
            e.0 += 1;
            e.1 += meta.len();
            counter += 1;
        }
        if is_entry_candidate(name) {
            push_entry(&mut overview.entries, path, name.clone());
        }
        let lower = name.to_ascii_lowercase();
        if lower == "cargo.toml" || lower == "package.json" || lower == "pyproject.toml" {
            if let Ok(content) = std::fs::read_to_string(path) {
                let mut info = if lower == "cargo.toml" {
                    parse_cargo_toml(&content)
                } else if lower == "package.json" {
                    parse_package_json(&content)
                } else {
                    parse_pyproject_toml(&content)
                };
                info.file = name.clone();
                for dep in &info.dependencies {
                    if !overview.dependencies.contains(dep) {
                        overview.dependencies.push(dep.clone());
                    }
                }
                for member in &info.members {
                    if !overview.workspace_members.contains(member) {
                        overview.workspace_members.push(member.clone());
                    }
                }
                overview.manifests.push(info);
            }
        }
    }
    if root_file_count > 0 {
        let mut langs: Vec<(String, usize)> = root_langs
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        langs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        overview.modules.push(ModuleSummary {
            name: "(根目录文件)".to_owned(),
            rel_path: ".".to_owned(),
            full_path: root.to_owned(),
            file_count: root_file_count,
            total_bytes: root_bytes,
            languages: langs,
        });
    }

    for (name, path) in subdirs {
        let (files, bytes, local_langs) = collect_modules(
            &path,
            &name,
            1,
            &mut counter,
            &mut overview.truncated,
            &mut languages,
        );
        let mut langs: Vec<(String, usize)> = local_langs
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        langs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        overview.modules.push(ModuleSummary {
            name: name.clone(),
            rel_path: name.clone(),
            full_path: path.to_string_lossy().into_owned(),
            file_count: files,
            total_bytes: bytes,
            languages: langs,
        });
        // 顶层目录下的 README / 清单 / 入口文件
        if let Ok(read) = std::fs::read_dir(&path) {
            for child in read.flatten() {
                let cname = child.file_name().to_string_lossy().to_string();
                let cpath = child.path();
                if is_entry_candidate(&cname) {
                    push_entry(&mut overview.entries, &cpath, format!("{name}/{cname}"));
                }
                let lower = cname.to_ascii_lowercase();
                if (lower == "cargo.toml" || lower == "package.json")
                    && overview.manifests.len() < 24
                {
                    if let Ok(content) = std::fs::read_to_string(&cpath) {
                        let mut info = if lower == "cargo.toml" {
                            parse_cargo_toml(&content)
                        } else {
                            parse_package_json(&content)
                        };
                        info.file = format!("{name}/{cname}");
                        for dep in &info.dependencies {
                            if !overview.dependencies.contains(dep) {
                                overview.dependencies.push(dep.clone());
                            }
                        }
                        for member in &info.members {
                            if !overview.workspace_members.contains(member) {
                                overview.workspace_members.push(member.clone());
                            }
                        }
                        overview.manifests.push(info);
                    }
                }
            }
        }
    }
    overview.total_files = counter;
    overview.total_bytes = languages.values().map(|(_, b)| *b).sum();
    let mut lang_list: Vec<(String, usize, u64)> = languages
        .into_iter()
        .map(|(k, (count, bytes))| (k.to_owned(), count, bytes))
        .collect();
    lang_list.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    overview.languages = lang_list;
    overview.modules.sort_by(|a, b| {
        b.file_count
            .cmp(&a.file_count)
            .then_with(|| a.name.cmp(&b.name))
    });
    if overview.dependencies.len() > 64 {
        overview.dependencies.truncate(64);
        overview.truncated = true;
    }
    overview
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_mapping_covers_common_extensions() {
        assert_eq!(language_for_file("main.rs"), "Rust");
        assert_eq!(language_for_file("App.tsx"), "TypeScript");
        assert_eq!(language_for_file("README.md"), "Markdown");
        assert_eq!(language_for_file("unknown.xyz"), "其他");
    }

    #[test]
    fn cargo_and_package_parsers_extract_manifests() {
        let cargo = r#"
[workspace]
members = ["crates/a", "crates/b"]

[package]
name = "rootpkg"

[dependencies]
serde = "1"
tokio = { version = "1" }
"#;
        let parsed = parse_cargo_toml(cargo);
        assert_eq!(parsed.name.as_deref(), Some("rootpkg"));
        assert_eq!(parsed.members, vec!["crates/a", "crates/b"]);
        assert_eq!(parsed.dependencies, vec!["serde", "tokio"]);

        let pkg = r#"{
            "name": "demo",
            "workspaces": ["packages/*"],
            "dependencies": {"react": "^19"},
            "devDependencies": {"vite": "^6"}
        }"#;
        let parsed = parse_package_json(pkg);
        assert_eq!(parsed.name.as_deref(), Some("demo"));
        assert_eq!(parsed.members, vec!["packages/*"]);
        assert_eq!(parsed.dependencies, vec!["react", "vite"]);
    }

    #[test]
    fn analyze_architecture_scans_temp_project() {
        let root = std::env::temp_dir().join(format!("arcpi-arch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).expect("create src");
        std::fs::create_dir_all(root.join("target")).expect("create target");
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\n").expect("manifest");
        std::fs::write(root.join("src/main.rs"), "fn main() {}").expect("main");
        std::fs::write(root.join("target/ignored.rs"), "x").expect("ignored");
        let overview = analyze_architecture(&root.to_string_lossy());
        assert_eq!(overview.total_files, 2);
        assert!(overview
            .modules
            .iter()
            .any(|m| m.name == "src" && m.file_count == 1));
        assert!(overview.manifests.iter().any(|m| m.kind == "Cargo"));
        assert!(overview.entries.iter().any(|e| e.name == "main.rs"));
        assert!(!overview.modules.iter().any(|m| m.name == "target"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
