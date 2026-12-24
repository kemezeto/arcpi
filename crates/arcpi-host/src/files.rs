//! 远程只读文件浏览：所有路径限定在 Space 根目录内，拒绝目录穿越与符号链接越界。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use arcpi_contract::{AppError, AppErrorCode, AppResult, SpaceId};
use arcpi_core::AppCore;
use serde::{Deserialize, Serialize};

/// 单条远程文件/目录条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_at_ms: Option<i64>,
}

/// 目录列表结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileListResult {
    pub path: String,
    pub entries: Vec<RemoteFileEntry>,
    pub truncated: bool,
}

/// 文本文件读取结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReadResult {
    pub path: String,
    pub content: String,
    pub size_bytes: u64,
}

fn file_error(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorCode::AdapterProtocolError, message)
}

fn space_root(core: &AppCore, space_id: &SpaceId) -> AppResult<PathBuf> {
    let space = core.get_space(space_id)?.ok_or_else(|| {
        AppError::new(
            AppErrorCode::SpaceDirNotFound,
            format!("Space 不存在：{}", space_id.as_str()),
        )
    })?;
    fs::canonicalize(&space.root_dir)
        .map_err(|err| file_error(format!("Space 根目录不可访问：{err}")))
}

fn resolve_space_path(root: &Path, requested: Option<&str>) -> AppResult<PathBuf> {
    let requested = requested.map(str::trim).filter(|path| !path.is_empty());
    let candidate = match requested {
        None => root.to_path_buf(),
        Some(path) => {
            if path.contains('\0') {
                return Err(file_error("路径包含非法字符"));
            }
            let requested_path = Path::new(path);
            if requested_path.is_absolute() {
                requested_path.to_path_buf()
            } else {
                root.join(requested_path)
            }
        }
    };
    let canonical = fs::canonicalize(&candidate)
        .map_err(|err| file_error(format!("路径不存在或不可访问：{err}")))?;
    if !canonical.starts_with(root) {
        return Err(file_error("路径超出 Space 根目录"));
    }
    Ok(canonical)
}

fn display_path(path: &Path) -> String {
    arcpi_contract::strip_windows_extended_prefix(&path.to_string_lossy())
}

/// 列出 Space 根目录或其中子目录的条目（只读，跳过符号链接）。
pub fn list_space_files(
    core: &AppCore,
    space_id: &SpaceId,
    path: Option<&str>,
    limit: usize,
) -> AppResult<FileListResult> {
    let root = space_root(core, space_id)?;
    let target = resolve_space_path(&root, path)?;
    let meta = fs::metadata(&target).map_err(|err| file_error(format!("无法读取目标：{err}")))?;
    if !meta.is_dir() {
        return Err(file_error("目标不是目录"));
    }
    let limit = limit.clamp(1, 500);
    let entries =
        fs::read_dir(&target).map_err(|err| file_error(format!("无法读取目录：{err}")))?;
    let mut files = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let modified_at_ms = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as i64);
        files.push(RemoteFileEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            path: display_path(&entry.path()),
            is_dir: metadata.is_dir(),
            size_bytes: if metadata.is_dir() { 0 } else { metadata.len() },
            modified_at_ms,
        });
    }
    files.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    let truncated = files.len() > limit;
    files.truncate(limit);
    Ok(FileListResult {
        path: display_path(&target),
        entries: files,
        truncated,
    })
}

/// 读取 Space 内的 UTF-8 文本文件（限制大小，拒绝二进制与越界路径）。
pub fn read_space_file(
    core: &AppCore,
    space_id: &SpaceId,
    path: &str,
    max_bytes: usize,
) -> AppResult<FileReadResult> {
    let root = space_root(core, space_id)?;
    let target = resolve_space_path(&root, Some(path))?;
    let meta = fs::metadata(&target).map_err(|err| file_error(format!("无法读取目标：{err}")))?;
    if meta.is_dir() {
        return Err(file_error("不能读取目录"));
    }
    let max_bytes = max_bytes.clamp(1, 256 * 1024);
    if meta.len() > max_bytes as u64 {
        return Err(file_error(format!(
            "文件过大（{} 字节，上限 {max_bytes} 字节）",
            meta.len()
        )));
    }
    let bytes = fs::read(&target).map_err(|err| file_error(format!("读取文件失败：{err}")))?;
    if bytes.len() > max_bytes {
        return Err(file_error(format!("文件超过读取上限 {max_bytes} 字节")));
    }
    if bytes.contains(&0) {
        return Err(file_error("二进制文件不支持文本读取"));
    }
    let size_bytes = bytes.len() as u64;
    let content = String::from_utf8(bytes).map_err(|_| file_error("文件不是合法 UTF-8 文本"))?;
    Ok(FileReadResult {
        path: display_path(&target),
        content,
        size_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let base =
            std::env::temp_dir().join(format!("arcpi-host-{label}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(base.join("workspace").join("sub")).expect("create workspace");
        base
    }

    fn setup_space(core: &mut AppCore, root: &Path) -> SpaceId {
        core.create_space("远程文件测试", &root.to_string_lossy(), "#638C7D", None)
            .expect("create space")
            .id
    }

    #[test]
    fn ac_files_list_and_read_are_rooted_in_space() {
        let base = temp_root("files");
        let workspace = base.join("workspace");
        fs::write(workspace.join("sub").join("note.txt"), "hello arcpi").expect("write note");
        fs::write(workspace.join("readme.md"), "# ArcPi").expect("write readme");
        fs::write(base.join("outside.txt"), "secret").expect("write outside");
        let mut core = AppCore::open_in_memory().expect("open core");
        let space_id = setup_space(&mut core, &workspace);

        let root = list_space_files(&core, &space_id, None, 50).expect("list root");
        assert_eq!(root.entries.len(), 2);
        assert!(root.entries[0].is_dir);
        assert_eq!(root.entries[0].name, "sub");
        assert_eq!(root.entries[1].name, "readme.md");
        assert!(!root.truncated);

        let sub = list_space_files(&core, &space_id, Some("sub"), 50).expect("list sub");
        assert_eq!(sub.entries.len(), 1);
        assert_eq!(sub.entries[0].name, "note.txt");
        assert_eq!(sub.entries[0].size_bytes, 11);

        let read = read_space_file(&core, &space_id, "sub/note.txt", 1024).expect("read note");
        assert_eq!(read.content, "hello arcpi");
        assert_eq!(read.size_bytes, 11);
        let absolute = workspace
            .join("sub")
            .join("note.txt")
            .to_string_lossy()
            .into_owned();
        let read_abs =
            read_space_file(&core, &space_id, &absolute, 1024).expect("read absolute inside root");
        assert_eq!(read_abs.content, "hello arcpi");

        let traversal = list_space_files(&core, &space_id, Some("../"), 50);
        assert!(traversal.is_err(), "相对路径穿越必须被拒绝");
        let outside = base.join("outside.txt");
        assert!(read_space_file(&core, &space_id, &outside.to_string_lossy(), 1024).is_err());
        assert!(read_space_file(&core, &space_id, "sub", 1024).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn ac_files_read_enforces_size_binary_and_utf8_limits() {
        let base = temp_root("limits");
        let workspace = base.join("workspace");
        fs::write(workspace.join("big.txt"), "0123456789").expect("write big");
        fs::write(workspace.join("binary.bin"), [0u8, 1, 2, 3]).expect("write binary");
        fs::write(workspace.join("bad-utf8.txt"), [0xffu8, 0xfe, 0xfd]).expect("write bad utf8");
        let mut core = AppCore::open_in_memory().expect("open core");
        let space_id = setup_space(&mut core, &workspace);

        let err = read_space_file(&core, &space_id, "big.txt", 4).expect_err("too large");
        assert!(err.message.contains("文件过大"));
        let err = read_space_file(&core, &space_id, "binary.bin", 1024).expect_err("binary");
        assert!(err.message.contains("二进制"));
        let err = read_space_file(&core, &space_id, "bad-utf8.txt", 1024).expect_err("bad utf8");
        assert!(err.message.contains("UTF-8"));
        let ok = read_space_file(&core, &space_id, "big.txt", 1024).expect("within limit");
        assert_eq!(ok.content, "0123456789");

        let err = list_space_files(&core, &space_id, Some("missing"), 50).expect_err("missing");
        assert!(err.message.contains("路径不存在"));
        let _ = fs::remove_dir_all(&base);
    }
}
