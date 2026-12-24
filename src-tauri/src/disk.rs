//! 磁盘与废纸篓总览：只读查询，不执行任何删除。

use crate::fs_util::path_size;
use serde::Serialize;
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskOverview {
    /// 主目录所在卷的名称；系统卷显示为“启动磁盘”。
    pub volume_name: String,
    pub mount_path: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub trash_path: String,
    pub trash_bytes: u64,
    pub trash_item_count: u64,
}

pub fn disk_overview() -> Result<DiskOverview, String> {
    let home = dirs::home_dir().ok_or_else(|| "无法定位当前用户主目录".to_string())?;
    overview_for_home(&home)
}

fn overview_for_home(home: &Path) -> Result<DiskOverview, String> {
    let (mount_path, total_bytes, available_bytes, used_bytes) = volume_stats(home)?;
    let trash = home.join(".Trash");
    let (trash_bytes, trash_item_count) = trash_stats(&trash);

    let volume_name = if mount_path == "/" {
        "启动磁盘".to_string()
    } else {
        Path::new(&mount_path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "磁盘卷".to_string())
    };

    Ok(DiskOverview {
        volume_name,
        mount_path,
        total_bytes,
        available_bytes,
        used_bytes,
        trash_path: trash.to_string_lossy().into_owned(),
        trash_bytes,
        trash_item_count,
    })
}

fn volume_stats(path: &Path) -> Result<(String, u64, u64, u64), String> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| "路径包含非法字符，无法读取磁盘信息".to_string())?;
    let mut stats: libc::statfs = unsafe { std::mem::zeroed() };
    let code = unsafe { libc::statfs(c_path.as_ptr(), &mut stats) };
    if code != 0 {
        return Err(format!(
            "无法读取磁盘容量：{}",
            std::io::Error::last_os_error()
        ));
    }

    let block_size = stats.f_bsize as u64;
    let total = (stats.f_blocks as u64).saturating_mul(block_size);
    let free = (stats.f_bfree as u64).saturating_mul(block_size);
    let available = (stats.f_bavail as u64).saturating_mul(block_size);
    let used = total.saturating_sub(free);

    let mount_path = unsafe { CStr::from_ptr(stats.f_mntonname.as_ptr()) }
        .to_string_lossy()
        .into_owned();

    Ok((mount_path, total, available, used))
}

fn trash_stats(trash: &Path) -> (u64, u64) {
    let Ok(meta) = trash.symlink_metadata() else {
        return (0, 0);
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return (0, 0);
    }
    let item_count = std::fs::read_dir(trash)
        .map(|entries| entries.flatten().count() as u64)
        .unwrap_or(0);
    let bytes = path_size(trash).bytes;
    (bytes, item_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn overview_reports_volume_and_trash_usage() {
        let temp = tempfile::TempDir::new().unwrap();
        let trash = temp.path().join(".Trash");
        fs::create_dir_all(&trash).unwrap();
        fs::write(trash.join("a.bin"), vec![0u8; 8192]).unwrap();
        fs::create_dir_all(trash.join("folder")).unwrap();
        fs::write(trash.join("folder/b.bin"), vec![0u8; 4096]).unwrap();

        let overview = overview_for_home(temp.path()).unwrap();
        assert!(overview.total_bytes > 0);
        assert!(overview.available_bytes <= overview.total_bytes);
        assert!(overview.used_bytes <= overview.total_bytes);
        assert_eq!(overview.trash_item_count, 2);
        assert!(overview.trash_bytes >= 12 * 1024);
    }

    #[test]
    fn overview_tolerates_missing_trash() {
        let temp = tempfile::TempDir::new().unwrap();
        let overview = overview_for_home(temp.path()).unwrap();
        assert_eq!(overview.trash_item_count, 0);
        assert_eq!(overview.trash_bytes, 0);
    }
}
