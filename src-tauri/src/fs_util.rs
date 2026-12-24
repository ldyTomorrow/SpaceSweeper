//! 文件系统尺寸计算。统一使用"实际占用磁盘块"而非逻辑长度，
//! 这样用户看到的可释放空间与 Finder 的"大小"更接近（稀疏文件不会虚高）。

use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use walkdir::WalkDir;

/// 每遍历多少个条目检查一次取消令牌，避免高频原子读取拖慢常规扫描。
const CANCEL_CHECK_INTERVAL: usize = 256;

static NEVER_CANCEL: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Default, Clone, Copy)]
pub struct PathSize {
    pub bytes: u64,
    pub files: u64,
    pub skipped: u64,
}

pub fn bytes_on_disk(metadata: &Metadata) -> u64 {
    let blocks = metadata.blocks();
    if blocks > 0 {
        blocks * 512
    } else {
        metadata.len()
    }
}

/// 不跟随符号链接，避免把链接指向的外部内容计入大小。
pub fn path_size(path: &Path) -> PathSize {
    path_size_with_cancel(path, &NEVER_CANCEL)
}

/// 可取消的目录大小统计：大目录（如 `.app`、照片库）遍历期间允许用户中断。
/// 取消后返回已统计到的部分结果，调用方通过 `cancel` 自行判断是否完整。
pub fn path_size_with_cancel(path: &Path, cancel: &AtomicBool) -> PathSize {
    let Ok(meta) = path.symlink_metadata() else {
        return PathSize {
            skipped: 1,
            ..PathSize::default()
        };
    };

    if meta.file_type().is_symlink() {
        return PathSize {
            skipped: 1,
            ..PathSize::default()
        };
    }

    if meta.is_file() {
        return PathSize {
            bytes: bytes_on_disk(&meta),
            files: 1,
            skipped: 0,
        };
    }

    let mut size = PathSize::default();
    for (index, entry) in WalkDir::new(path)
        .follow_links(false)
        .min_depth(1)
        .into_iter()
        .enumerate()
    {
        if index % CANCEL_CHECK_INTERVAL == 0 && cancel.load(Ordering::Relaxed) {
            break;
        }
        match entry {
            Ok(entry) => {
                let file_type = entry.file_type();
                if file_type.is_symlink() {
                    continue;
                }
                if file_type.is_file() {
                    match entry.metadata() {
                        Ok(metadata) => {
                            size.bytes = size.bytes.saturating_add(bytes_on_disk(&metadata));
                            size.files += 1;
                        }
                        Err(_) => size.skipped += 1,
                    }
                }
            }
            Err(_) => size.skipped += 1,
        }
    }

    size
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn cancelled_path_size_stops_early() {
        let temp = tempfile::TempDir::new().unwrap();
        let nested = temp.path().join("nested");
        fs::create_dir_all(&nested).unwrap();
        for index in 0..512 {
            fs::write(nested.join(format!("file-{index}.bin")), b"x").unwrap();
        }

        let cancel = AtomicBool::new(true);
        let size = path_size_with_cancel(temp.path(), &cancel);
        assert_eq!(size.files, 0);
    }

    #[test]
    fn uncancelled_path_size_counts_all_files() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("a.bin"), b"a").unwrap();
        fs::write(temp.path().join("b.bin"), b"b").unwrap();

        let cancel = AtomicBool::new(false);
        let size = path_size_with_cancel(temp.path(), &cancel);
        assert_eq!(size.files, 2);
    }
}
