//! 删除执行器：默认废纸篓，永久删除必须持有后端签发的一次性令牌。
//!
//! 安全要点：
//! - 每一项在真正调用删除 API 之前都会重新跑一遍 `SafetyPolicy`，不信任扫描阶段的结论；
//! - 永久删除不接受前端自造的"确认"布尔值：必须先调用 prepare 获得令牌，
//!   令牌与路径清单绑定、5 分钟过期、只能消费一次；
//! - 永久删除整批先校验再执行，任何一项不合法则整批拒绝，避免删到一半才发现越界；
//! - 日志逐项打印完整路径，事后可审计。

use crate::fs_util::path_size;
use crate::safety::{SafetyPolicy, SafetyTier};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub const PERMANENT_TOKEN_TTL: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeleteMode {
    #[default]
    Trash,
    Permanent,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedEntry {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedEntry {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteReport {
    pub mode: DeleteMode,
    pub removed: Vec<RemovedEntry>,
    pub skipped: Vec<SkippedEntry>,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermanentTicket {
    pub token: String,
    pub expires_in_secs: u64,
}

#[derive(Debug)]
struct Ticket {
    paths: Vec<PathBuf>,
    issued_at: Instant,
}

/// 令牌表需要跨命令共享，放在 Tauri 的 managed state 中。
#[derive(Debug, Default)]
pub struct PermanentDeleteSession {
    tickets: Mutex<HashMap<String, Ticket>>,
}

impl PermanentDeleteSession {
    pub fn issue(&self, paths: Vec<PathBuf>) -> PermanentTicket {
        let token = Uuid::new_v4().to_string();
        let mut guard = self
            .tickets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        // 顺手清理过期令牌，避免长期驻留。
        guard.retain(|_, ticket| ticket.issued_at.elapsed() < PERMANENT_TOKEN_TTL);
        guard.insert(
            token.clone(),
            Ticket {
                paths,
                issued_at: Instant::now(),
            },
        );

        PermanentTicket {
            token,
            expires_in_secs: PERMANENT_TOKEN_TTL.as_secs(),
        }
    }

    pub fn execute(
        &self,
        policy: &SafetyPolicy,
        token: &str,
        paths: &[PathBuf],
        allow_ask: bool,
    ) -> Result<DeleteReport, String> {
        let ticket = {
            let mut guard = self
                .tickets
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(token)
        }
        .ok_or_else(|| "确认令牌无效或已被使用，请重新发起删除".to_string())?;

        if ticket.issued_at.elapsed() >= PERMANENT_TOKEN_TTL {
            return Err("确认令牌已过期，请重新发起删除".to_string());
        }
        if !same_path_set(&ticket.paths, paths) {
            return Err("确认令牌与待删除清单不一致，已拒绝执行".to_string());
        }

        // 永久删除是不可逆操作：整批先校验，任何一项失败都不执行。
        let running_bundles = running_cache_bundle_ids();
        let caches_root = dirs::home_dir().map(|home| home.join("Library/Caches"));

        for path in paths {
            let tier = policy
                .validate_for_deletion(path, allow_ask)
                .map_err(|reason| format!("{}：{}", path.display(), reason))?;
            if let Some(root) = caches_root.as_deref() {
                if let Some(reason) = running_cache_guard(path, &running_bundles, root) {
                    return Err(format!("{}：{}", path.display(), reason));
                }
            }
            if tier == SafetyTier::Ask {
                if let Some(reason) = ask_tier_running_guard(path) {
                    return Err(format!("{}：{}", path.display(), reason));
                }
            }
        }

        let mut report = DeleteReport {
            mode: DeleteMode::Permanent,
            ..DeleteReport::default()
        };

        for path in paths {
            let size = path_size(path).bytes;

            let result = match path.symlink_metadata() {
                // 防御 TOCTOU：校验后目标被替换成符号链接时仍然跳过。
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    Err("目标在校验后变为符号链接，已跳过".to_string())
                }
                Ok(metadata) if metadata.is_dir() => {
                    fs::remove_dir_all(path).map_err(|error| error.to_string())
                }
                Ok(_) => fs::remove_file(path).map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };

            match result {
                Ok(()) => {
                    audit("PERMANENT_DELETE", path);
                    report.freed_bytes = report.freed_bytes.saturating_add(size);
                    report.removed.push(RemovedEntry {
                        path: path.to_string_lossy().into_owned(),
                        size,
                    });
                }
                Err(reason) => {
                    audit("PERMANENT_FAIL", path);
                    report.skipped.push(SkippedEntry {
                        path: path.to_string_lossy().into_owned(),
                        reason,
                    });
                }
            }
        }

        Ok(report)
    }
}

/// ask 档显式确认票据：与完整待删路径清单绑定、5 分钟过期、只能消费一次。
/// 用它替代前端单方面传入的 `allowAsk` 布尔值，避免 UI 计算错误或伪造 IPC 越权删除 ask 档内容。
#[derive(Debug, Default)]
pub struct AskConfirmSession {
    tickets: Mutex<HashMap<String, Ticket>>,
}

impl AskConfirmSession {
    pub fn issue(&self, paths: Vec<PathBuf>) -> PermanentTicket {
        let token = Uuid::new_v4().to_string();
        let mut guard = self
            .tickets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.retain(|_, ticket| ticket.issued_at.elapsed() < PERMANENT_TOKEN_TTL);
        guard.insert(
            token.clone(),
            Ticket {
                paths,
                issued_at: Instant::now(),
            },
        );
        PermanentTicket {
            token,
            expires_in_secs: PERMANENT_TOKEN_TTL.as_secs(),
        }
    }

    pub fn verify_and_consume(&self, token: &str, paths: &[PathBuf]) -> Result<(), String> {
        let ticket = {
            let mut guard = self
                .tickets
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(token)
        }
        .ok_or_else(|| "确认票据无效或已被使用，请重新确认".to_string())?;

        if ticket.issued_at.elapsed() >= PERMANENT_TOKEN_TTL {
            return Err("确认票据已过期，请重新确认".to_string());
        }
        if !same_path_set(&ticket.paths, paths) {
            return Err("确认票据与待删除清单不一致，已拒绝执行".to_string());
        }
        Ok(())
    }
}

/// 当 `allow_ask` 为真时必须携带与路径清单一致的 ask 确认票据。
pub fn verify_ask_ticket(
    session: &AskConfirmSession,
    allow_ask: bool,
    token: Option<&str>,
    paths: &[PathBuf],
) -> Result<(), String> {
    if !allow_ask {
        return Ok(());
    }
    let token = token.ok_or_else(|| "需确认档必须提供确认票据".to_string())?;
    session.verify_and_consume(token, paths)
}

/// 清空废纸篓的一次性确认票据：5 分钟过期，只能消费一次。
#[derive(Debug, Default)]
pub struct TrashEmptySession {
    ticket: Mutex<Option<(String, Instant)>>,
}

impl TrashEmptySession {
    pub fn issue(&self) -> PermanentTicket {
        let token = Uuid::new_v4().to_string();
        let mut guard = self
            .ticket
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some((token.clone(), Instant::now()));
        PermanentTicket {
            token,
            expires_in_secs: PERMANENT_TOKEN_TTL.as_secs(),
        }
    }

    pub fn verify_and_consume(&self, token: &str) -> Result<(), String> {
        let mut guard = self
            .ticket
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some((expected, issued_at)) = guard.as_ref() else {
            return Err("确认令牌无效或已被使用，请重新确认".to_string());
        };
        if issued_at.elapsed() >= PERMANENT_TOKEN_TTL {
            *guard = None;
            return Err("确认令牌已过期，请重新确认".to_string());
        }
        if expected != token {
            return Err("确认令牌无效，已拒绝执行".to_string());
        }
        // 只有校验通过才消费票据，避免一次错误请求让合法票据失效。
        *guard = None;
        Ok(())
    }
}

/// 清空当前用户 `~/.Trash` 的全部普通条目。不可恢复，必须持有一次性确认票据。
pub fn empty_trash() -> Result<DeleteReport, String> {
    let home = dirs::home_dir().ok_or_else(|| "无法定位当前用户主目录".to_string())?;
    empty_trash_at(&home)
}

fn empty_trash_at(home: &Path) -> Result<DeleteReport, String> {
    let trash = home.join(".Trash");
    let meta =
        fs::symlink_metadata(&trash).map_err(|_| "废纸篓目录不存在或无法访问".to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("废纸篓目录校验失败，已拒绝清空".to_string());
    }
    let home_canonical = home
        .canonicalize()
        .map_err(|_| "无法解析主目录路径".to_string())?;
    let trash_canonical = trash
        .canonicalize()
        .map_err(|_| "无法解析废纸篓路径".to_string())?;
    if trash_canonical != home_canonical.join(".Trash") {
        return Err("废纸篓路径校验失败，已拒绝清空".to_string());
    }

    let entries =
        fs::read_dir(&trash_canonical).map_err(|error| format!("无法读取废纸篓：{error}"))?;
    let mut report = DeleteReport {
        mode: DeleteMode::Permanent,
        ..DeleteReport::default()
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                report.skipped.push(SkippedEntry {
                    path: trash_canonical.to_string_lossy().into_owned(),
                    reason: error.to_string(),
                });
                continue;
            }
        };
        let path = entry.path();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                report.skipped.push(SkippedEntry {
                    path: path.to_string_lossy().into_owned(),
                    reason: error.to_string(),
                });
                continue;
            }
        };
        if metadata.file_type().is_symlink() {
            report.skipped.push(SkippedEntry {
                path: path.to_string_lossy().into_owned(),
                reason: "符号链接不自动清空，请在 Finder 中确认后单独处理".to_string(),
            });
            continue;
        }

        let size = path_size(&path).bytes;
        let result = if metadata.is_dir() {
            fs::remove_dir_all(&path).map_err(|error| error.to_string())
        } else {
            fs::remove_file(&path).map_err(|error| error.to_string())
        };

        match result {
            Ok(()) => {
                audit("TRASH_EMPTY", &path);
                report.freed_bytes = report.freed_bytes.saturating_add(size);
                report.removed.push(RemovedEntry {
                    path: path.to_string_lossy().into_owned(),
                    size,
                });
            }
            Err(reason) => {
                audit("TRASH_EMPTY_FAIL", &path);
                report.skipped.push(SkippedEntry {
                    path: path.to_string_lossy().into_owned(),
                    reason,
                });
            }
        }
    }

    Ok(report)
}

/// 使用 AppState 中的会话级白名单执行删除（包含用户授权的自定义目录）。
/// `trash` 在 macOS 上调用 NSFileManager.trashItemAtURL，文件会保留原始路径信息，
/// Finder 废纸篓里的「放回原处」因此可用。
pub fn move_to_trash_with_policy(
    paths: &[PathBuf],
    allow_ask: bool,
    policy: &SafetyPolicy,
) -> DeleteReport {
    move_to_trash_with(paths, allow_ask, policy, |path| match trash::delete(path) {
        Ok(()) => {
            audit("TRASH_OK", path);
            Ok(())
        }
        Err(error) => {
            audit("TRASH_FAIL", path);
            Err(error.to_string())
        }
    })
}

/// 可注入删除动作的版本，便于单元测试验证"什么路径根本不会走到删除 API"。
pub fn move_to_trash_with<F>(
    paths: &[PathBuf],
    allow_ask: bool,
    policy: &SafetyPolicy,
    mut trash_fn: F,
) -> DeleteReport
where
    F: FnMut(&Path) -> Result<(), String>,
{
    let mut report = DeleteReport {
        mode: DeleteMode::Trash,
        ..DeleteReport::default()
    };

    // lsappinfo 每次批量删除只调用一次；拿不到运行列表时降级为空集合，
    // 不影响白名单这条底线。
    let running_bundles = running_cache_bundle_ids();
    let caches_root = dirs::home_dir().map(|home| home.join("Library/Caches"));

    for path in paths {
        let tier = match policy.validate_for_deletion(path, allow_ask) {
            Ok(tier) => tier,
            Err(reason) => {
                report.skipped.push(SkippedEntry {
                    path: path.to_string_lossy().into_owned(),
                    reason: reason.to_string(),
                });
                continue;
            }
        };

        if let Some(root) = caches_root.as_deref() {
            if let Some(reason) = running_cache_guard(path, &running_bundles, root) {
                report.skipped.push(SkippedEntry {
                    path: path.to_string_lossy().into_owned(),
                    reason,
                });
                continue;
            }
        }

        if tier == SafetyTier::Ask {
            if let Some(reason) = ask_tier_running_guard(path) {
                report.skipped.push(SkippedEntry {
                    path: path.to_string_lossy().into_owned(),
                    reason,
                });
                continue;
            }
        }

        let size = path_size(path).bytes;
        match trash_fn(path) {
            Ok(()) => {
                report.freed_bytes = report.freed_bytes.saturating_add(size);
                report.removed.push(RemovedEntry {
                    path: path.to_string_lossy().into_owned(),
                    size,
                });
            }
            Err(reason) => report.skipped.push(SkippedEntry {
                path: path.to_string_lossy().into_owned(),
                reason,
            }),
        }
    }

    report
}

/// 正在运行的 App 持有 ask 档数据时跳过，避免 Docker / 模拟器数据损坏。
fn ask_tier_running_guard(path: &Path) -> Option<String> {
    let home = dirs::home_dir()?;

    let checks: [(&str, &[&str]); 3] = [
        (
            "Library/Containers/com.docker.docker",
            &["Docker", "Docker Desktop"],
        ),
        ("Library/Developer/Xcode/iOS DeviceSupport", &["Xcode"]),
        ("Library/Developer/CoreSimulator/Devices", &["Simulator"]),
    ];

    for (relative, processes) in checks {
        if path.starts_with(home.join(relative))
            && processes.iter().any(|process| process_is_running(process))
        {
            return Some("相关应用正在运行，已跳过。请先退出应用再重试".to_string());
        }
    }

    None
}

/// `~/Library/Caches/<BundleID>` 对应的 App 正在运行时不清理该缓存，
/// 避免应用正在读写缓存时被删除。只对一级缓存目录生效，精确匹配 bundle id。
fn running_cache_guard(
    path: &Path,
    running_bundles: &HashSet<String>,
    caches_root: &Path,
) -> Option<String> {
    if path.parent() != Some(caches_root) {
        return None;
    }

    let name = path.file_name()?.to_string_lossy();
    if running_bundles.contains(name.as_ref()) {
        return Some(format!(
            "{name} 对应的应用正在运行，已跳过。请退出应用后重试"
        ));
    }

    None
}

/// 某个 Bundle ID 对应的应用当前是否在运行（用于卸载器保护）。
pub(crate) fn bundle_is_running(bundle_id: &str) -> bool {
    running_cache_bundle_ids()
        .iter()
        .any(|running| running.eq_ignore_ascii_case(bundle_id))
}

pub(crate) fn running_cache_bundle_ids() -> HashSet<String> {
    let Ok(output) = Command::new("lsappinfo").arg("list").output() else {
        return HashSet::new();
    };
    if !output.status.success() {
        return HashSet::new();
    }

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let value = line
                .trim()
                .strip_prefix("bundleID=")?
                .trim()
                .trim_matches('"');
            if value.is_empty() || value == "[ NULL ]" {
                None
            } else {
                Some(value.to_string())
            }
        })
        .collect()
}

fn process_is_running(name: &str) -> bool {
    Command::new("pgrep")
        .args(["-x", name])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// 单个审计日志文件的最大体积：超过后轮转为 `audit.log.1`（保留一份旧日志）。
const MAX_AUDIT_LOG_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuditEntry {
    pub timestamp_ms: u64,
    pub action: String,
    pub path: String,
}

/// 删除审计：控制台 + `~/Library/Logs/SpaceSweeper/audit.log`。
/// 单元测试不写用户主目录，避免测试产生副作用。
pub(crate) fn audit(action: &str, path: &Path) {
    eprintln!("[{action}] {}", path.display());
    if cfg!(test) {
        return;
    }

    let Some(home) = dirs::home_dir() else {
        return;
    };
    audit_at(&home, action, path);
}

/// 写入一条审计记录；日志超过上限时先轮转为 `audit.log.1`。
pub(crate) fn audit_at(home: &Path, action: &str, path: &Path) {
    let log_dir = home.join("Library/Logs/SpaceSweeper");
    if fs::create_dir_all(&log_dir).is_err() {
        return;
    }
    let log_path = log_dir.join("audit.log");

    if let Ok(metadata) = fs::metadata(&log_path) {
        if metadata.len() >= MAX_AUDIT_LOG_BYTES {
            let rotated = log_dir.join("audit.log.1");
            let _ = fs::remove_file(&rotated);
            let _ = fs::rename(&log_path, &rotated);
        }
    }

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    else {
        return;
    };

    use std::io::Write as _;
    let _ = writeln!(file, "{timestamp}\t{action}\t{}", path.display());
}

/// 读取最近的审计记录（按时间升序返回最后 `limit` 条）。
pub(crate) fn read_audit_entries_at(home: &Path, limit: usize) -> Vec<AuditEntry> {
    let log_path = home.join("Library/Logs/SpaceSweeper/audit.log");
    let Ok(content) = fs::read_to_string(log_path) else {
        return Vec::new();
    };
    let mut entries: Vec<AuditEntry> = content
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let timestamp_ms = parts.next()?.parse::<u64>().ok()?;
            let action = parts.next()?.to_string();
            let path = parts.next()?.to_string();
            if action.is_empty() {
                return None;
            }
            Some(AuditEntry {
                timestamp_ms,
                action,
                path,
            })
        })
        .collect();
    entries.reverse();
    entries.truncate(limit);
    entries.reverse();
    entries
}

pub(crate) fn recent_audit_entries(limit: usize) -> Vec<AuditEntry> {
    if cfg!(test) {
        return Vec::new();
    }
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    read_audit_entries_at(&home, limit.clamp(1, 200))
}

fn same_path_set(left: &[PathBuf], right: &[PathBuf]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    let mut left: Vec<String> = left
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let mut right: Vec<String> = right
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    left.sort();
    right.sort();
    left == right
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    struct Fixture {
        _temp: TempDir,
        policy: SafetyPolicy,
        safe_root: PathBuf,
        ask_root: PathBuf,
    }

    fn fixture() -> Fixture {
        let temp = TempDir::new().unwrap();
        let safe_root = temp.path().join("Library/Caches");
        let ask_root = temp.path().join("Developer/Devices");
        fs::create_dir_all(&safe_root).unwrap();
        fs::create_dir_all(&ask_root).unwrap();

        let policy = SafetyPolicy::new(vec![safe_root.clone()], vec![ask_root.clone()]);
        Fixture {
            _temp: temp,
            policy,
            safe_root,
            ask_root,
        }
    }

    fn write_file(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn trashes_valid_child_through_injected_trash() {
        let f = fixture();
        let file = f.safe_root.join("app/cache.bin");
        write_file(&file, 4096);

        let calls = Cell::new(0);
        let report = move_to_trash_with(std::slice::from_ref(&file), false, &f.policy, |_| {
            calls.set(calls.get() + 1);
            Ok(())
        });

        assert_eq!(calls.get(), 1);
        assert_eq!(report.removed.len(), 1);
        assert!(report.skipped.is_empty());
        assert!(report.freed_bytes >= 4096);
    }

    #[test]
    fn rejects_outside_whitelist_before_calling_trash() {
        let f = fixture();
        let outside = f._temp.path().join("Documents/keep.txt");
        write_file(&outside, 128);

        let calls = Cell::new(0);
        let report = move_to_trash_with(&[outside], false, &f.policy, |_| {
            calls.set(calls.get() + 1);
            Ok(())
        });

        assert_eq!(calls.get(), 0);
        assert!(report.removed.is_empty());
        assert_eq!(report.skipped.len(), 1);
    }

    #[test]
    fn rejects_whitelist_root_itself() {
        let f = fixture();
        let calls = Cell::new(0);
        let report =
            move_to_trash_with(std::slice::from_ref(&f.safe_root), false, &f.policy, |_| {
                calls.set(calls.get() + 1);
                Ok(())
            });

        assert_eq!(calls.get(), 0);
        assert!(report.skipped[0].reason.contains("根目录"));
    }

    #[test]
    fn ask_tier_requires_explicit_allow() {
        let f = fixture();
        let file = f.ask_root.join("device/symbols.bin");
        write_file(&file, 1024);

        let denied = move_to_trash_with(std::slice::from_ref(&file), false, &f.policy, |_| Ok(()));
        assert!(denied.removed.is_empty());
        assert!(denied.skipped[0].reason.contains("确认"));

        let allowed = move_to_trash_with(&[file], true, &f.policy, |_| Ok(()));
        assert_eq!(allowed.removed.len(), 1);
    }

    #[test]
    fn never_trashes_symlink() {
        let f = fixture();
        let outside = f._temp.path().join("Documents/secret.txt");
        write_file(&outside, 128);
        let link = f.safe_root.join("link");
        symlink(&outside, &link).unwrap();

        let calls = Cell::new(0);
        let report = move_to_trash_with(&[link], false, &f.policy, |_| {
            calls.set(calls.get() + 1);
            Ok(())
        });

        assert_eq!(calls.get(), 0);
        assert!(report.removed.is_empty());
        assert!(report.skipped[0].reason.contains("符号链接"));
    }

    #[test]
    fn skips_direct_cache_of_running_bundle() {
        let caches_root = PathBuf::from("/Users/example/Library/Caches");
        let item = caches_root.join("com.apple.Safari");
        let nested = caches_root.join("Google/Chrome");

        let running: HashSet<String> = ["com.apple.Safari".to_string()].into_iter().collect();
        assert!(running_cache_guard(&item, &running, &caches_root).is_some());
        assert!(running_cache_guard(&item, &HashSet::new(), &caches_root).is_none());
        // 只对一级 bundle id 目录生效，嵌套缓存交给路径白名单兜底。
        assert!(running_cache_guard(&nested, &running, &caches_root).is_none());
    }

    #[test]
    fn permanent_delete_requires_matching_single_use_token() {
        let f = fixture();
        let first = f.safe_root.join("app/one.bin");
        let second = f.safe_root.join("app/two.bin");
        write_file(&first, 2048);
        write_file(&second, 2048);

        let session = PermanentDeleteSession::default();
        let ticket = session.issue(vec![first.clone()]);

        assert!(session
            .execute(
                &f.policy,
                "forged-token",
                std::slice::from_ref(&first),
                false
            )
            .is_err());

        let ticket2 = session.issue(vec![first.clone()]);
        assert!(session
            .execute(
                &f.policy,
                &ticket2.token,
                std::slice::from_ref(&second),
                false
            )
            .is_err());

        let report = session
            .execute(
                &f.policy,
                &ticket.token,
                std::slice::from_ref(&first),
                false,
            )
            .unwrap();
        assert_eq!(report.removed.len(), 1);
        assert!(!first.exists());

        // 令牌只能消费一次。
        assert!(session
            .execute(&f.policy, &ticket.token, &[first], false)
            .is_err());
    }

    #[test]
    fn ask_confirmation_ticket_is_path_bound_and_single_use() {
        let session = AskConfirmSession::default();
        let first = PathBuf::from("/Users/example/Library/Developer/Xcode/iOS DeviceSupport/17.0");
        let second =
            PathBuf::from("/Users/example/Library/Contains/com.example.app/Data/Library/Caches");

        let ticket = session.issue(vec![first.clone()]);
        assert!(session
            .verify_and_consume("forged", std::slice::from_ref(&first))
            .is_err());
        assert!(session
            .verify_and_consume(&ticket.token, std::slice::from_ref(&second))
            .is_err());

        let ticket = session.issue(vec![first.clone()]);
        assert!(verify_ask_ticket(&session, false, None, std::slice::from_ref(&first)).is_ok());
        assert!(verify_ask_ticket(&session, true, None, std::slice::from_ref(&first)).is_err());
        assert!(verify_ask_ticket(
            &session,
            true,
            Some(ticket.token.as_str()),
            std::slice::from_ref(&first)
        )
        .is_ok());
        // 一次性消费。
        assert!(verify_ask_ticket(&session, true, Some(ticket.token.as_str()), &[first]).is_err());
    }

    #[test]
    fn permanent_delete_rejects_unsafe_batch_without_deleting_anything() {
        let f = fixture();
        let safe_file = f.safe_root.join("app/cache.bin");
        let outside = f._temp.path().join("Documents/keep.txt");
        write_file(&safe_file, 1024);
        write_file(&outside, 1024);

        let session = PermanentDeleteSession::default();
        let ticket = session.issue(vec![safe_file.clone(), outside.clone()]);

        assert!(session
            .execute(
                &f.policy,
                &ticket.token,
                &[safe_file.clone(), outside.clone()],
                false
            )
            .is_err());
        assert!(safe_file.exists());
        assert!(outside.exists());
    }

    #[test]
    fn empty_trash_removes_entries_and_skips_symlinks() {
        let temp = tempfile::TempDir::new().unwrap();
        let home = temp.path();
        let trash = home.join(".Trash");
        fs::create_dir_all(trash.join("folder")).unwrap();
        fs::write(trash.join("a.bin"), vec![0u8; 4096]).unwrap();
        fs::write(trash.join("folder/b.bin"), vec![0u8; 2048]).unwrap();
        let outside = home.join("keep.txt");
        fs::write(&outside, b"keep").unwrap();
        symlink(&outside, trash.join("link")).unwrap();

        let report = empty_trash_at(home).unwrap();
        assert_eq!(report.removed.len(), 2);
        assert_eq!(report.skipped.len(), 1);
        assert!(report.skipped[0].reason.contains("符号链接"));
        assert!(trash.is_dir());
        assert!(!trash.join("a.bin").exists());
        assert!(!trash.join("folder").exists());
        assert!(trash.join("link").symlink_metadata().is_ok());
        assert!(outside.exists());
    }

    #[test]
    fn trash_empty_ticket_is_single_use() {
        let session = TrashEmptySession::default();
        assert!(session.verify_and_consume("anything").is_err());

        let first = session.issue();
        let second = session.issue();
        // 重新签发后旧票据失效。
        assert!(session.verify_and_consume(&first.token).is_err());
        assert!(session.verify_and_consume(&second.token).is_ok());
        // 只能消费一次。
        assert!(session.verify_and_consume(&second.token).is_err());
    }

    #[test]
    fn audit_at_rotates_oversized_log_and_keeps_old_entries() {
        let temp = tempfile::TempDir::new().unwrap();
        let home = temp.path();
        let log_dir = home.join("Library/Logs/SpaceSweeper");
        fs::create_dir_all(&log_dir).unwrap();
        let log_path = log_dir.join("audit.log");
        // 构造一个超过 1 MiB 的旧日志。
        let old_line = "1700000000000\tTRASH_OK\t/old/path\n";
        let mut content = String::new();
        while content.len() as u64 <= MAX_AUDIT_LOG_BYTES {
            content.push_str(old_line);
        }
        fs::write(&log_path, &content).unwrap();

        audit_at(home, "TRASH_OK", Path::new("/new/path"));

        let rotated = log_dir.join("audit.log.1");
        assert!(rotated.exists());
        assert_eq!(fs::read_to_string(&rotated).unwrap(), content);
        let current = fs::read_to_string(&log_path).unwrap();
        assert_eq!(current.lines().count(), 1);
        assert!(current.contains("/new/path"));
    }

    #[test]
    fn audit_entries_are_parsed_and_limited_in_order() {
        let temp = tempfile::TempDir::new().unwrap();
        let home = temp.path();
        audit_at(home, "TRASH_OK", Path::new("/a"));
        audit_at(home, "TRASH_FAIL", Path::new("/b"));
        audit_at(home, "PERMANENT_DELETE", Path::new("/c"));

        let entries = read_audit_entries_at(home, 2);
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.action.as_str(), entry.path.as_str()))
                .collect::<Vec<_>>(),
            vec![("TRASH_FAIL", "/b"), ("PERMANENT_DELETE", "/c")]
        );
        assert!(entries.iter().all(|entry| entry.timestamp_ms > 0));

        assert_eq!(read_audit_entries_at(home, 10).len(), 3);
        assert!(read_audit_entries_at(&home.join("missing"), 10).is_empty());
    }
}
