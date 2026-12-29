//! 零依赖 Skill `SKILL.md` YAML frontmatter 解析与名称校验。

use arcpi_contract::{AppError, AppErrorCode, AppResult};

/// 从 `SKILL.md` 解析出的元数据字段。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillFrontmatter {
    pub name: Option<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    pub allowed_tools: Vec<String>,
}

/// 校验 Skill 名称合法性（禁止路径分隔符、`..`、控制字符、空白首尾，长度 1..=64）。
pub fn validate_skill_name(name: &str) -> AppResult<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "Skill 名称长度须在 1～64 之间",
        ));
    }
    if trimmed != name {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "Skill 名称首尾不能包含空白",
        ));
    }
    if trimmed.contains("..")
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch == '/' || ch == '\\' || ch == ':')
    {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "Skill 名称不能包含 `..`、路径分隔符、冒号或控制字符",
        ));
    }
    Ok(())
}

/// 解析 `SKILL.md` 开头的 `--- ... ---` frontmatter；无 frontmatter 时提取首行正文作为摘要。
pub fn parse_skill_frontmatter(markdown: &str) -> SkillFrontmatter {
    let mut out = SkillFrontmatter::default();
    let content = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let mut lines = content.lines();
    let Some(first) = lines.next() else {
        return out;
    };
    if first.trim() != "---" {
        out.description = extract_first_body_summary(content);
        return out;
    }

    let mut current_list_key: Option<&'static str> = None;
    let mut closed = false;
    let mut body_lines = Vec::new();
    for line in lines {
        if !closed {
            if line.trim() == "---" {
                closed = true;
                continue;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(item) = trimmed.strip_prefix("- ") {
                if current_list_key == Some("allowed-tools") {
                    let clean = unquote_yaml(item.trim());
                    if !clean.is_empty() {
                        out.allowed_tools.push(clean);
                    }
                }
                continue;
            }
            if let Some((raw_key, raw_val)) = line.split_once(':') {
                let key = raw_key.trim().to_ascii_lowercase();
                let val = raw_val.trim();
                current_list_key = None;
                match key.as_str() {
                    "name" => {
                        let v = unquote_yaml(val);
                        if !v.is_empty() {
                            out.name = Some(v);
                        }
                    }
                    "description" => {
                        let v = unquote_yaml(val);
                        if !v.is_empty() && v != "|" && v != ">" {
                            out.description = Some(v);
                        }
                    }
                    "license" => {
                        let v = unquote_yaml(val);
                        if !v.is_empty() {
                            out.license = Some(v);
                        }
                    }
                    "allowed-tools" | "allowed_tools" => {
                        if val.is_empty() {
                            current_list_key = Some("allowed-tools");
                        } else {
                            out.allowed_tools.extend(parse_inline_tool_list(val));
                        }
                    }
                    _ => {}
                }
            }
        } else {
            body_lines.push(line);
        }
    }

    if out.description.is_none() {
        out.description = extract_first_body_summary(&body_lines.join("\n"));
    }
    out
}

fn unquote_yaml(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].trim().to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn parse_inline_tool_list(raw: &str) -> Vec<String> {
    let inner = raw
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw);
    let sep_comma = inner.contains(',');
    let parts: Vec<&str> = if sep_comma {
        inner.split(',').collect()
    } else {
        inner.split_whitespace().collect()
    };
    parts
        .into_iter()
        .map(unquote_yaml)
        .filter(|s| !s.is_empty())
        .collect()
}

fn extract_first_body_summary(body: &str) -> Option<String> {
    for line in body.lines() {
        let trimmed = line.trim().trim_start_matches('#').trim();
        if !trimmed.is_empty() {
            let mut chars = trimmed.chars();
            let summary: String = chars.by_ref().take(120).collect();
            return Some(if chars.next().is_some() {
                format!("{summary}…")
            } else {
                summary
            });
        }
    }
    None
}
