//! 扫描器的共享过滤规则。
//!
//! 这些规则同时服务于大文件、重复文件和空间分析：
//! - 不跟随符号链接；
//! - 不进入 `.git`、应用包、照片库与常见构建产物目录；
//! - 版本库根目录整棵子树跳过，避免把源代码资产当作可清理内容。

use serde::Serialize;
use std::path::{Path, PathBuf};
use walkdir::DirEntry;

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

/// 某个默认扫描目录被跳过时，向用户展示的明确原因。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedRoot {
    pub name: String,
    pub reason: String,
}

/// 解析大文件/重复文件扫描的根目录。
///
/// - 默认目录（Downloads / Desktop / Documents / Movies）走 `resolve_user_folder`：
///   允许 iCloud「桌面与文稿」的标准符号链接，其他符号链接明确报告原因而不是静默跳过。
/// - `allow_custom` 为真时额外接受主目录或 `/Volumes` 内的绝对路径目录（只读扫描；删除仍由会话授权决定）。
pub fn resolve_scan_roots(
    home: &Path,
    requested: Option<&[String]>,
    default_names: &[&str],
    allow_custom: bool,
) -> Result<(Vec<PathBuf>, Vec<SkippedRoot>), String> {
    let names: Vec<String> = match requested {
        Some(names) if !names.is_empty() => names.to_vec(),
        Some(_) => return Err("请至少选择一个扫描目录".to_string()),
        None => default_names.iter().map(|name| name.to_string()).collect(),
    };

    let mut roots = Vec::new();
    let mut skipped = Vec::new();

    for name in names {
        if default_names.contains(&name.as_str()) {
            match crate::safety::resolve_user_folder(home, &name) {
                Ok(path) => {
                    if !roots.contains(&path) {
                        roots.push(path);
                    }
                }
                Err(reason) => skipped.push(SkippedRoot { name, reason }),
            }
            continue;
        }

        let path = PathBuf::from(&name);
        if allow_custom && path.is_absolute() {
            let display = path
                .file_name()
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.clone());
            let metadata = match path.symlink_metadata() {
                Ok(metadata) => metadata,
                Err(_) => {
                    skipped.push(SkippedRoot {
                        name: display,
                        reason: "目录不存在或无权访问".to_string(),
                    });
                    continue;
                }
            };
            if metadata.file_type().is_symlink() {
                skipped.push(SkippedRoot {
                    name: display,
                    reason: "符号链接目录不参与扫描".to_string(),
                });
                continue;
            }
            if !metadata.is_dir() {
                skipped.push(SkippedRoot {
                    name: display,
                    reason: "不是目录".to_string(),
                });
                continue;
            }
            let Ok(canonical) = path.canonicalize() else {
                skipped.push(SkippedRoot {
                    name: display,
                    reason: "无法解析目录路径".to_string(),
                });
                continue;
            };
            if !crate::safety::is_analysis_root_allowed(&canonical) {
                skipped.push(SkippedRoot {
                    name: display,
                    reason: "只允许扫描主目录或外接卷内的目录".to_string(),
                });
                continue;
            }
            if !roots.contains(&canonical) {
                roots.push(canonical);
            }
            continue;
        }

        return Err(format!("不支持的扫描目录：{name}"));
    }

    if roots.is_empty() {
        if skipped.is_empty() {
            Err("所选目录不存在或不可读取".to_string())
        } else {
            let detail = skipped
                .iter()
                .map(|item| format!("{}：{}", item.name, item.reason))
                .collect::<Vec<_>>()
                .join("；");
            Err(format!("所选目录均无法扫描（{detail}）"))
        }
    } else {
        Ok((roots, skipped))
    }
}

/// 清理类扫描的目录下钻规则：隐藏目录、符号链接、仓库根、应用包和构建目录都不进入。
pub fn should_descend(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }

    let file_type = entry.file_type();
    if file_type.is_symlink() {
        return false;
    }

    let name = entry.file_name().to_string_lossy();
    if name.starts_with('.') {
        return false;
    }

    if file_type.is_dir() {
        if is_package_dir(&name) || is_build_dir(&name) {
            return false;
        }
        // 包含 .git（目录或 worktree 文件）的目录视为仓库根，整棵子树不扫描。
        if entry.path().join(".git").symlink_metadata().is_ok() {
            return false;
        }
    }

    true
}

pub fn is_package_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let extension = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    matches!(
        extension,
        "app"
            | "photoslibrary"
            | "fcpbundle"
            | "imovielibrary"
            | "logicx"
            | "band"
            | "xcworkspace"
            | "xcodeproj"
    )
}

pub fn is_build_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "node_modules" | "target" | "build" | "deriveddata" | "pods" | "dist"
    )
}

pub fn is_installer(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(extension.as_str(), "dmg" | "pkg" | "zip")
}

pub fn human_size(bytes: u64) -> String {
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else {
        format!("{} MB", bytes.max(MB) / MB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    fn write_file(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn resolves_icloud_desktop_and_reports_skipped_roots() {
        let temp = TempDir::new().unwrap();
        let home = temp.path().join("home");
        let cloud_desktop = home
            .join(crate::safety::ICLOUD_DRIVE_RELATIVE)
            .join("Desktop");
        write_file(&cloud_desktop.join("photo.bin"), b"photo");
        fs::create_dir_all(home.join("Documents")).unwrap();
        symlink(&cloud_desktop, home.join("Desktop")).unwrap();

        let outside = temp.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, home.join("Downloads")).unwrap();

        let requested = vec![
            "Desktop".to_string(),
            "Documents".to_string(),
            "Downloads".to_string(),
        ];
        let (roots, skipped) = resolve_scan_roots(
            &home,
            Some(&requested),
            &["Desktop", "Documents", "Downloads"],
            true,
        )
        .unwrap();

        assert_eq!(roots.len(), 2);
        assert!(roots.contains(&cloud_desktop.canonicalize().unwrap()));
        assert!(roots.contains(&home.join("Documents").canonicalize().unwrap()));
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].name, "Downloads");
        assert!(skipped[0].reason.contains("符号链接"));
    }

    #[test]
    fn rejects_unknown_non_absolute_root() {
        let temp = TempDir::new().unwrap();
        let home = temp.path();
        let result = resolve_scan_roots(
            home,
            Some(&["UnknownDir".to_string()]),
            &["Downloads"],
            true,
        );
        assert!(result.is_err());
    }
}
