//! 应用卸载：发现 `.app`、读取 Bundle ID、匹配 Library 残留、移入废纸篓。
//!
//! 安全边界：
//! - 系统应用（`/System/Applications` 与 `com.apple.*`）只展示，不提供删除；
//! - 只允许删除 `/Applications` 或 `~/Applications` 下的 `.app` 包；
//! - 残留只允许来自固定的 Library 子目录，且必须匹配 Bundle ID 或应用名；
//! - 个人数据残留默认不勾选，必须显式授权；
//! - 所有删除动作在 Rust 侧二次校验，并写入审计日志。

use crate::cleaner::{self, DeleteMode, DeleteReport, RemovedEntry, SkippedEntry};
use crate::fs_util::path_size;
use crate::safety::{SafetyPolicy, SafetyTier};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tauri::ipc::Channel;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub id: String,
    pub path: String,
    pub name: String,
    /// 中文界面下用户更熟悉的应用名（来自 zh-Hans/zh_CN 本地化资源或中文 .app 文件名）。
    pub localized_name: Option<String>,
    pub bundle_id: Option<String>,
    pub version: Option<String>,
    pub size: u64,
    pub modified_ms: Option<u64>,
    pub is_system: bool,
    pub deletable: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppResidual {
    pub id: String,
    pub path: String,
    pub name: String,
    pub size: u64,
    pub category: String,
    pub safety_tier: SafetyTier,
    pub default_selected: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppScanSummary {
    pub roots: Vec<String>,
    pub apps_scanned: u64,
    pub total_bytes: u64,
    pub skipped_entries: u64,
    pub duration_ms: u64,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AppScanEvent {
    Started {
        roots: Vec<String>,
    },
    Item {
        app: InstalledApp,
    },
    Progress {
        apps_scanned: u64,
        total_bytes: u64,
        skipped_entries: u64,
        elapsed_ms: u64,
    },
    Finished {
        cancelled: bool,
        apps: Vec<InstalledApp>,
        summary: AppScanSummary,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppIconData {
    /// 调用方传入的原始路径，供前端匹配应用列表。
    pub path: String,
    /// 64px PNG 的 data URL；读取失败的应用不会出现在结果里。
    pub data_url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallRequest {
    pub app_path: String,
    pub bundle_id: Option<String>,
    pub app_name: String,
    pub residual_paths: Vec<String>,
    pub allow_ask: bool,
    /// false 表示只清理勾选的残留、保留应用包；旧请求缺省为 true。
    #[serde(default = "default_remove_app")]
    pub remove_app: bool,
}

fn default_remove_app() -> bool {
    true
}

#[derive(Debug, Default)]
struct ScanStats {
    apps_scanned: AtomicU64,
    total_bytes: AtomicU64,
    skipped_entries: AtomicU64,
}

#[derive(Debug, Clone)]
struct AppCandidate {
    path: PathBuf,
    is_system: bool,
}

const RESIDUAL_ROOTS: &[(&str, &str)] = &[
    ("Library/Caches", "缓存"),
    ("Library/Logs", "日志"),
    ("Library/HTTPStorages", "网络存储"),
    ("Library/WebKit", "WebKit 数据"),
    ("Library/Cookies", "Cookies"),
    ("Library/Application Support", "应用支持"),
    ("Library/Containers", "应用容器"),
    ("Library/Group Containers", "共享容器"),
    ("Library/Application Scripts", "应用脚本"),
    ("Library/Preferences", "偏好设置"),
    ("Library/Preferences/ByHost", "偏好设置（按主机）"),
    ("Library/Saved Application State", "窗口保存状态"),
    ("Library/LaunchAgents", "启动代理"),
];

pub fn scan_applications(
    channel: &Channel<AppScanEvent>,
    cancel: Arc<AtomicBool>,
) -> Result<AppScanSummary, String> {
    let started = Instant::now();
    let roots = app_roots()?;
    let root_strings: Vec<String> = roots
        .iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect();

    channel
        .send(AppScanEvent::Started {
            roots: root_strings.clone(),
        })
        .map_err(|error| format!("无法建立应用扫描流：{error}"))?;

    let candidates = collect_app_candidates(&roots);
    let stats = Arc::new(ScanStats::default());
    let stop_reporter = Arc::new(AtomicBool::new(false));
    let reporter = spawn_reporter(
        channel.clone(),
        stop_reporter.clone(),
        stats.clone(),
        started,
    );

    let done = AtomicUsize::new(0);
    let apps: Vec<InstalledApp> = candidates
        .par_iter()
        .filter_map(|candidate| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let app = build_app(candidate, &stats);
            done.fetch_add(1, Ordering::Relaxed);
            let _ = channel.send(AppScanEvent::Item { app: app.clone() });
            Some(app)
        })
        .collect();

    stop_reporter.store(true, Ordering::Relaxed);
    let _ = reporter.join();

    let mut apps = apps;
    apps.sort_by(|left, right| {
        right
            .size
            .cmp(&left.size)
            .then_with(|| display_name(left).cmp(display_name(right)))
    });

    let cancelled = cancel.load(Ordering::Relaxed);
    let summary = AppScanSummary {
        roots: root_strings,
        apps_scanned: done.load(Ordering::Relaxed) as u64,
        total_bytes: stats.total_bytes.load(Ordering::Relaxed),
        skipped_entries: stats.skipped_entries.load(Ordering::Relaxed),
        duration_ms: started.elapsed().as_millis() as u64,
        cancelled,
    };

    channel
        .send(AppScanEvent::Finished {
            cancelled,
            apps: apps.clone(),
            summary: summary.clone(),
        })
        .map_err(|error| format!("扫描完成但无法发送应用列表：{error}"))?;

    Ok(summary)
}

pub fn find_app_residuals(bundle_id: Option<&str>, app_name: &str) -> Vec<AppResidual> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let policy = SafetyPolicy::macos_default();
    let bundle_id = bundle_id.unwrap_or("");
    let mut residuals: Vec<AppResidual> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for (relative, category) in RESIDUAL_ROOTS {
        let root = home.join(relative);
        let Ok(read_dir) = fs::read_dir(&root) else {
            continue;
        };

        for entry in read_dir {
            let Ok(entry) = entry else { continue };
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            let Ok(tier) = policy.validate_app_residual(&path, bundle_id, app_name, true) else {
                continue;
            };
            let Ok(canonical) = path.canonicalize() else {
                continue;
            };
            if !seen.insert(canonical.clone()) {
                continue;
            }
            let size = path_size(&canonical);
            let name = canonical
                .file_name()
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_else(|| canonical.to_string_lossy().into_owned());

            residuals.push(AppResidual {
                id: canonical.to_string_lossy().into_owned(),
                path: canonical.to_string_lossy().into_owned(),
                name,
                size: size.bytes,
                category: category.to_string(),
                safety_tier: tier,
                default_selected: tier == SafetyTier::Safe,
                reason: if tier == SafetyTier::Safe {
                    "可再生缓存或日志；默认勾选，可在废纸篓恢复".to_string()
                } else {
                    "个人数据或应用设置；默认不勾选，必须显式确认".to_string()
                },
            });
        }
    }

    residuals.sort_by(|left, right| {
        let left_rank = if left.safety_tier == SafetyTier::Safe {
            0
        } else {
            1
        };
        let right_rank = if right.safety_tier == SafetyTier::Safe {
            0
        } else {
            1
        };
        left_rank
            .cmp(&right_rank)
            .then_with(|| right.size.cmp(&left.size))
            .then_with(|| left.name.cmp(&right.name))
    });
    residuals
}

pub fn uninstall_app(
    request: &UninstallRequest,
    policy: &SafetyPolicy,
) -> Result<DeleteReport, String> {
    let app_path = PathBuf::from(&request.app_path);
    let metadata = app_path
        .symlink_metadata()
        .map_err(|_| format!("应用不存在或无权访问：{}", app_path.display()))?;
    if metadata.file_type().is_symlink() {
        return Err("应用包是符号链接，已拒绝".to_string());
    }

    // 以应用包内 Info.plist 为准，防止前端伪造 Bundle ID 绕过系统应用保护。
    let info = read_app_info(&app_path);
    let Some(actual_bundle_id) = info.bundle_id.clone() else {
        return Err("无法读取应用 Bundle ID，已拒绝卸载".to_string());
    };
    if let Some(requested) = &request.bundle_id {
        if requested != &actual_bundle_id {
            return Err("Bundle ID 与应用包不一致，已拒绝".to_string());
        }
    }
    let bundle_id = Some(actual_bundle_id);
    if bundle_id
        .as_deref()
        .map(cleaner::bundle_is_running)
        .unwrap_or(false)
    {
        return Err("应用正在运行，请先退出后再卸载".to_string());
    }
    let app_name = info
        .name
        .clone()
        .unwrap_or_else(|| request.app_name.clone());
    if !request.remove_app && request.residual_paths.is_empty() {
        return Err("没有勾选任何残留，无需清理".to_string());
    }

    SafetyPolicy::validate_application(&app_path, bundle_id.as_deref())
        .map_err(|reason| format!("{}：{}", app_path.display(), reason))?;

    let known = find_app_residuals(bundle_id.as_deref(), &app_name);
    let known_map: HashMap<String, &AppResidual> = known
        .iter()
        .map(|residual| (residual.path.clone(), residual))
        .collect();

    let mut residual_paths: Vec<PathBuf> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for raw in &request.residual_paths {
        let path = PathBuf::from(raw);
        let metadata = path
            .symlink_metadata()
            .map_err(|_| format!("残留路径不存在：{raw}"))?;
        if metadata.file_type().is_symlink() {
            return Err(format!("残留路径是符号链接，已拒绝：{raw}"));
        }
        let canonical = path
            .canonicalize()
            .map_err(|_| format!("残留路径不存在：{raw}"))?;
        let key = canonical.to_string_lossy().into_owned();
        let residual = known_map
            .get(&key)
            .ok_or_else(|| format!("残留路径不在可识别清单内：{raw}"))?;
        if residual.safety_tier == SafetyTier::Ask && !request.allow_ask {
            return Err(format!("{}：该残留属于需确认档，未获得显式授权", raw));
        }
        policy
            .validate_app_residual(
                &canonical,
                bundle_id.as_deref().unwrap_or(""),
                &app_name,
                request.allow_ask,
            )
            .map_err(|reason| format!("{raw}：{reason}"))?;
        if seen.insert(canonical.clone()) {
            residual_paths.push(canonical);
        }
    }

    let mut report = DeleteReport {
        mode: DeleteMode::Trash,
        ..DeleteReport::default()
    };

    if request.remove_app {
        trash_one(&app_path, "UNINSTALL_APP", &mut report);
    }
    for path in residual_paths {
        trash_one(&path, "UNINSTALL_RESIDUAL", &mut report);
    }

    Ok(report)
}

fn trash_one(path: &Path, action: &str, report: &mut DeleteReport) {
    let size = path_size(path).bytes;
    match trash::delete(path) {
        Ok(()) => {
            cleaner::audit(action, path);
            report.freed_bytes = report.freed_bytes.saturating_add(size);
            report.removed.push(RemovedEntry {
                path: path.to_string_lossy().into_owned(),
                size,
            });
        }
        Err(error) => {
            cleaner::audit(&format!("{action}_FAIL"), path);
            report.skipped.push(SkippedEntry {
                path: path.to_string_lossy().into_owned(),
                reason: error.to_string(),
            });
        }
    }
}

fn app_roots() -> Result<Vec<PathBuf>, String> {
    let home = dirs::home_dir().ok_or_else(|| "无法定位当前用户主目录".to_string())?;
    let candidates = [
        PathBuf::from("/Applications"),
        home.join("Applications"),
        PathBuf::from("/System/Applications"),
    ];
    let roots: Vec<PathBuf> = candidates
        .into_iter()
        .filter(|path| path.is_dir())
        .filter_map(|path| path.canonicalize().ok())
        .collect();

    if roots.is_empty() {
        Err("没有找到应用目录".to_string())
    } else {
        Ok(roots)
    }
}

fn collect_app_candidates(roots: &[PathBuf]) -> Vec<AppCandidate> {
    let mut candidates = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for root in roots {
        let is_system_root = root.starts_with("/System/Applications");
        for entry in WalkDir::new(root)
            .max_depth(2)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            if entry.depth() == 0 {
                continue;
            }
            let file_type = entry.file_type();
            if file_type.is_symlink() || !file_type.is_dir() {
                continue;
            }
            let path = entry.path();
            if !is_app_bundle(path) {
                continue;
            }
            let Ok(canonical) = path.canonicalize() else {
                continue;
            };
            if seen.insert(canonical.clone()) {
                candidates.push(AppCandidate {
                    path: canonical,
                    is_system: is_system_root,
                });
            }
        }
    }

    candidates
}

fn build_app(candidate: &AppCandidate, stats: &ScanStats) -> InstalledApp {
    let info = read_app_info(&candidate.path);
    let size = path_size(&candidate.path);
    stats.apps_scanned.fetch_add(1, Ordering::Relaxed);
    stats.total_bytes.fetch_add(size.bytes, Ordering::Relaxed);
    stats
        .skipped_entries
        .fetch_add(size.skipped, Ordering::Relaxed);

    let bundle_id = info.bundle_id;
    let is_system = candidate.is_system
        || bundle_id
            .as_deref()
            .map(|id| id.to_ascii_lowercase().starts_with("com.apple."))
            .unwrap_or(false);

    let validation = SafetyPolicy::validate_application(&candidate.path, bundle_id.as_deref());
    let has_bundle_id = bundle_id.is_some();
    let deletable = validation.is_ok() && !is_system && has_bundle_id;
    let reason = if is_system {
        "系统应用或 Apple 应用，只展示，不提供卸载入口".to_string()
    } else if !has_bundle_id {
        "无法读取 Bundle ID，不能安全匹配残留，已禁止卸载".to_string()
    } else if let Err(reason) = validation {
        reason.to_string()
    } else {
        "用户安装的应用；卸载会将应用与勾选的残留一起移入废纸篓".to_string()
    };

    let name = info.name.unwrap_or_else(|| {
        candidate
            .path
            .file_stem()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_else(|| candidate.path.to_string_lossy().into_owned())
    });
    let localized_name = info.localized_name.filter(|value| value != &name);

    InstalledApp {
        id: candidate.path.to_string_lossy().into_owned(),
        path: candidate.path.to_string_lossy().into_owned(),
        name,
        localized_name,
        bundle_id,
        version: info.version,
        size: size.bytes,
        modified_ms: fs::symlink_metadata(&candidate.path)
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64),
        is_system,
        deletable,
        reason,
    }
}

fn display_name(app: &InstalledApp) -> &str {
    app.localized_name.as_deref().unwrap_or(&app.name)
}

static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
static ICON_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 批量读取应用图标：只接受应用目录内的 `.app`，返回 64px PNG 的 data URL。
/// 读不到图标的条目直接省略，前端回退到通用图标。
pub fn load_app_icons(app_paths: &[String]) -> Vec<AppIconData> {
    let roots = app_roots().unwrap_or_default();
    if roots.is_empty() {
        return Vec::new();
    }

    let mut seen = std::collections::HashSet::new();
    let mut targets: Vec<(String, PathBuf)> = Vec::new();
    for raw in app_paths {
        let Ok(path) = PathBuf::from(raw).canonicalize() else {
            continue;
        };
        if !is_app_bundle(&path) || !roots.iter().any(|root| path.starts_with(root)) {
            continue;
        }
        let key = path.to_string_lossy().into_owned();
        if seen.insert(key) {
            targets.push((raw.clone(), path));
        }
    }
    if targets.is_empty() {
        return Vec::new();
    }

    let results: Vec<Option<String>> = match rayon::ThreadPoolBuilder::new().num_threads(6).build()
    {
        Ok(pool) => pool.install(|| {
            targets
                .par_iter()
                .map(|(_, path)| cached_icon(path))
                .collect()
        }),
        Err(_) => targets.iter().map(|(_, path)| cached_icon(path)).collect(),
    };

    targets
        .into_iter()
        .zip(results)
        .filter_map(|((raw, _), data_url)| {
            data_url.map(|data_url| AppIconData {
                path: raw,
                data_url,
            })
        })
        .collect()
}

fn cached_icon(app_path: &Path) -> Option<String> {
    let key = app_path.to_string_lossy().into_owned();
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(hit) = map.get(&key) {
            return hit.clone();
        }
    }

    let data = resolve_icon_file(app_path).and_then(|icon| icon_data_url(&icon));
    if let Ok(mut map) = cache.lock() {
        if map.len() >= 2048 {
            map.clear();
        }
        map.insert(key, data.clone());
    }
    data
}

/// 解析应用的 `.icns` 图标文件：优先 Info.plist 声明的图标，再回退到 Resources 顶层。
fn resolve_icon_file(app_path: &Path) -> Option<PathBuf> {
    let app_canonical = app_path.canonicalize().ok()?;
    let resources = app_canonical.join("Contents/Resources");
    let resources_canonical = resources.canonicalize().ok()?;
    if !resources_canonical.starts_with(&app_canonical) {
        return None;
    }

    let mut names: Vec<String> = Vec::new();
    if let Some(value) = read_plist_json(&app_canonical.join("Contents/Info.plist")) {
        for key in ["CFBundleIconFile", "CFBundleIconName"] {
            if let Some(name) = value.get(key).and_then(|item| item.as_str()) {
                names.push(name.to_string());
            }
        }
        for pointer in [
            "/CFBundleIcons/CFBundlePrimaryIcon/CFBundleIconFiles",
            "/CFBundleIconFiles",
        ] {
            if let Some(items) = value.pointer(pointer).and_then(|item| item.as_array()) {
                for name in items.iter().rev().filter_map(|item| item.as_str()) {
                    names.push(name.to_string());
                }
            }
        }
    }
    names.push("AppIcon.icns".to_string());

    let mut tried = std::collections::HashSet::new();
    for name in names {
        for variant in icon_candidate_names(&name) {
            if !tried.insert(variant.clone()) {
                continue;
            }
            let Ok(canonical) = resources.join(&variant).canonicalize() else {
                continue;
            };
            // 防止应用包里的 Info.plist 用相对路径或符号链接指向包外文件。
            if !canonical.starts_with(&resources_canonical) || !canonical.is_file() {
                continue;
            }
            if canonical
                .extension()
                .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("icns"))
            {
                return Some(canonical);
            }
        }
    }

    let mut fallback: Vec<PathBuf> = fs::read_dir(&resources_canonical)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("icns"))
        })
        .collect();
    fallback.sort();
    fallback.into_iter().next()
}

fn icon_candidate_names(name: &str) -> Vec<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return Vec::new();
    }
    let mut names = vec![trimmed.to_string()];
    if !trimmed.to_ascii_lowercase().ends_with(".icns") {
        names.push(format!("{trimmed}.icns"));
    }
    names
}

/// 用系统自带的 `sips` 把 `.icns` 缩到 64px PNG，临时文件读完即删。
fn icon_data_url(icon_path: &Path) -> Option<String> {
    let counter = ICON_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let output = std::env::temp_dir().join(format!(
        "spacesweeper-icon-{}-{counter}.png",
        std::process::id()
    ));
    let status = Command::new("sips")
        .args(["-s", "format", "png", "-Z", "64"])
        .arg(icon_path)
        .arg("--out")
        .arg(&output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if !status.success() {
        let _ = fs::remove_file(&output);
        return None;
    }
    let bytes = fs::read(&output).ok();
    let _ = fs::remove_file(&output);
    let bytes = bytes?;
    if bytes.is_empty() || bytes.len() > 512 * 1024 {
        return None;
    }
    Some(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(bytes)
    ))
}

struct AppInfo {
    name: Option<String>,
    localized_name: Option<String>,
    bundle_id: Option<String>,
    version: Option<String>,
}

fn read_app_info(app_path: &Path) -> AppInfo {
    let plist = app_path.join("Contents/Info.plist");
    let mut info = AppInfo {
        name: None,
        localized_name: None,
        bundle_id: None,
        version: None,
    };
    let Some(value) = read_plist_json(&plist) else {
        return info;
    };

    info.name = extract_display_name(&value);
    info.bundle_id = value
        .get("CFBundleIdentifier")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string());
    info.version = value
        .get("CFBundleShortVersionString")
        .or_else(|| value.get("CFBundleVersion"))
        .and_then(|value| value.as_str())
        .map(|value| value.to_string());
    info.localized_name = resolve_chinese_name(app_path, info.name.as_deref());
    info
}

fn read_plist_json(path: &Path) -> Option<serde_json::Value> {
    if !path.is_file() {
        return None;
    }
    let output = Command::new("plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

fn extract_display_name(value: &serde_json::Value) -> Option<String> {
    for key in ["CFBundleDisplayName", "CFBundleName"] {
        if let Some(name) = value
            .get(key)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            return Some(name.to_string());
        }
    }
    None
}

/// 判断字符串是否包含中日韩统一表意文字（用于只接受真正的中文显示名）。
fn contains_cjk(value: &str) -> bool {
    value.chars().any(|ch| {
        matches!(
            ch as u32,
            0x3007 | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2A6DF
        )
    })
}

/// 中文地区语言优先级：简体优先，其次繁体；只接受中文 locale。
fn chinese_locale_rank(locale: &str) -> Option<u8> {
    match locale {
        "zh_cn" | "zh-hans" | "zh-hans-cn" => Some(0),
        _ if locale == "zh" || locale.starts_with("zh-hans") || locale.starts_with("zh_cn") => {
            Some(1)
        }
        "zh_tw" | "zh_hk" | "zh-hant" => Some(2),
        _ if locale.starts_with("zh-hant")
            || locale.starts_with("zh_tw")
            || locale.starts_with("zh_hk") =>
        {
            Some(3)
        }
        _ => None,
    }
}

fn resolve_chinese_name(app_path: &Path, base_name: Option<&str>) -> Option<String> {
    if let Some(candidate) = localized_name_from_lproj(app_path) {
        if let Some(name) = accept_chinese_name(candidate, base_name) {
            return Some(name);
        }
    }
    if let Some(candidate) = localized_name_from_loctable(app_path) {
        if let Some(name) = accept_chinese_name(candidate, base_name) {
            return Some(name);
        }
    }
    let stem = app_path.file_stem()?.to_string_lossy().into_owned();
    accept_chinese_name(stem, base_name)
}

fn accept_chinese_name(candidate: String, base_name: Option<&str>) -> Option<String> {
    if !contains_cjk(&candidate) {
        return None;
    }
    if base_name.is_some_and(|base| base == candidate) {
        return None;
    }
    Some(candidate)
}

/// 传统应用的本地化名称：`Contents/Resources/zh-Hans.lproj/InfoPlist.strings` 等。
fn localized_name_from_lproj(app_path: &Path) -> Option<String> {
    let resources = app_path.join("Contents/Resources");
    for file in chinese_lproj_files(&resources) {
        let Some(value) = read_plist_json(&file) else {
            continue;
        };
        if let Some(name) = extract_display_name(&value) {
            if contains_cjk(&name) {
                return Some(name);
            }
        }
    }
    None
}

fn chinese_lproj_files(resources: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(resources) else {
        return Vec::new();
    };
    let mut files: Vec<(u8, String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let Some(stem) = dir_name.strip_suffix(".lproj") else {
            continue;
        };
        let Some(rank) = chinese_locale_rank(stem) else {
            continue;
        };
        files.push((rank, dir_name, entry.path().join("InfoPlist.strings")));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    files
        .into_iter()
        .map(|(_, _, path)| path)
        .filter(|path| path.is_file())
        .collect()
}

/// 系统应用常见的本地化名称：`Contents/Resources/InfoPlist.loctable`。
fn localized_name_from_loctable(app_path: &Path) -> Option<String> {
    let candidates = [
        app_path.join("Contents/Resources/InfoPlist.loctable"),
        app_path.join("Contents/InfoPlist.loctable"),
    ];
    for path in candidates {
        let Some(value) = read_plist_json(&path) else {
            continue;
        };
        let Some(locales) = value.as_object() else {
            continue;
        };
        let mut matched: Option<(u8, String)> = None;
        for (locale, table) in locales {
            let Some(rank) = chinese_locale_rank(&locale.to_ascii_lowercase()) else {
                continue;
            };
            let Some(name) = extract_display_name(table) else {
                continue;
            };
            if !contains_cjk(&name) {
                continue;
            }
            if matched
                .as_ref()
                .is_none_or(|(best_rank, _)| rank < *best_rank)
            {
                matched = Some((rank, name));
            }
        }
        if let Some((_, name)) = matched {
            return Some(name);
        }
    }
    None
}

fn is_app_bundle(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.to_string_lossy().eq_ignore_ascii_case("app"))
        .unwrap_or(false)
}

fn spawn_reporter(
    channel: Channel<AppScanEvent>,
    stop: Arc<AtomicBool>,
    stats: Arc<ScanStats>,
    started: Instant,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(150));
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let _ = channel.send(AppScanEvent::Progress {
                apps_scanned: stats.apps_scanned.load(Ordering::Relaxed),
                total_bytes: stats.total_bytes.load(Ordering::Relaxed),
                skipped_entries: stats.skipped_entries.load(Ordering::Relaxed),
                elapsed_ms: started.elapsed().as_millis() as u64,
            });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bundle_metadata_from_info_plist() {
        let temp = tempfile::TempDir::new().unwrap();
        let app = temp.path().join("Foo.app");
        fs::create_dir_all(app.join("Contents")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>com.example.foo</string>
  <key>CFBundleName</key><string>Foo</string>
  <key>CFBundleShortVersionString</key><string>1.2.3</string>
</dict>
</plist>"#,
        )
        .unwrap();

        let info = read_app_info(&app);
        assert_eq!(info.bundle_id.as_deref(), Some("com.example.foo"));
        assert_eq!(info.name.as_deref(), Some("Foo"));
        assert_eq!(info.version.as_deref(), Some("1.2.3"));
        assert_eq!(info.localized_name, None);
    }

    fn write_info_plist(app: &Path, name: &str, bundle_id: &str) {
        fs::create_dir_all(app.join("Contents")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>{bundle_id}</string>
  <key>CFBundleName</key><string>{name}</string>
</dict>
</plist>"#
            ),
        )
        .unwrap();
    }

    fn write_localized_name(app: &Path, lproj: &str, key: &str, name: &str) {
        let dir = app.join("Contents/Resources").join(lproj);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("InfoPlist.strings"),
            format!("\"{key}\" = \"{name}\";\n"),
        )
        .unwrap();
    }

    #[test]
    fn reads_chinese_name_from_lproj_preferring_simplified() {
        let temp = tempfile::TempDir::new().unwrap();
        let app = temp.path().join("WeChat.app");
        write_info_plist(&app, "WeChat", "com.tencent.xinWeChat");
        write_localized_name(&app, "zh-Hans.lproj", "CFBundleDisplayName", "微信");
        write_localized_name(&app, "zh-Hant.lproj", "CFBundleDisplayName", "微信（繁體）");

        let info = read_app_info(&app);
        assert_eq!(info.name.as_deref(), Some("WeChat"));
        assert_eq!(info.localized_name.as_deref(), Some("微信"));

        let installed = build_app(
            &AppCandidate {
                path: app,
                is_system: false,
            },
            &ScanStats::default(),
        );
        assert_eq!(installed.localized_name.as_deref(), Some("微信"));
        let value = serde_json::to_value(&installed).unwrap();
        assert_eq!(value["localizedName"], "微信");
    }

    #[test]
    fn reads_chinese_name_from_info_plist_loctable() {
        let temp = tempfile::TempDir::new().unwrap();
        let app = temp.path().join("Mail.app");
        write_info_plist(&app, "Mail", "com.apple.mail");
        let resources = app.join("Contents/Resources");
        fs::create_dir_all(&resources).unwrap();
        fs::write(
            resources.join("InfoPlist.loctable"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>en</key>
  <dict><key>CFBundleName</key><string>Mail</string></dict>
  <key>zh_TW</key>
  <dict><key>CFBundleName</key><string>郵件</string></dict>
  <key>zh_CN</key>
  <dict><key>CFBundleName</key><string>邮件</string></dict>
</dict>
</plist>"#,
        )
        .unwrap();

        let info = read_app_info(&app);
        assert_eq!(info.name.as_deref(), Some("Mail"));
        assert_eq!(info.localized_name.as_deref(), Some("邮件"));
    }

    #[test]
    fn ignores_english_localized_name_and_falls_back_to_cjk_filename() {
        let temp = tempfile::TempDir::new().unwrap();
        let english_only = temp.path().join("Foo.app");
        write_info_plist(&english_only, "Foo", "com.example.foo");
        write_localized_name(&english_only, "zh-Hans.lproj", "CFBundleDisplayName", "Foo");
        assert_eq!(read_app_info(&english_only).localized_name, None);

        let chinese_file = temp.path().join("微信.app");
        write_info_plist(&chinese_file, "WeChat", "com.tencent.xinWeChat");
        assert_eq!(
            read_app_info(&chinese_file).localized_name.as_deref(),
            Some("微信")
        );

        let same_name = temp.path().join("同名.app");
        write_info_plist(&same_name, "同名", "com.example.same");
        assert_eq!(read_app_info(&same_name).localized_name, None);
    }

    #[test]
    fn system_roots_are_recognized() {
        let roots = vec![PathBuf::from("/System/Applications")];
        let candidates = collect_app_candidates(&roots);
        assert!(candidates.iter().all(|candidate| candidate.is_system));
    }

    #[test]
    fn uninstall_request_defaults_to_removing_app_and_accepts_residual_only() {
        let with_default: UninstallRequest = serde_json::from_value(serde_json::json!({
            "appPath": "/Applications/Foo.app",
            "bundleId": "com.example.foo",
            "appName": "Foo",
            "residualPaths": [],
            "allowAsk": false
        }))
        .unwrap();
        assert!(with_default.remove_app);

        let residual_only: UninstallRequest = serde_json::from_value(serde_json::json!({
            "appPath": "/Applications/Foo.app",
            "bundleId": "com.example.foo",
            "appName": "Foo",
            "residualPaths": ["/Users/alice/Library/Caches/com.example.foo"],
            "allowAsk": false,
            "removeApp": false
        }))
        .unwrap();
        assert!(!residual_only.remove_app);
    }

    #[test]
    fn resolves_icon_from_plist_and_falls_back_to_resources_icns() {
        let temp = tempfile::TempDir::new().unwrap();
        let app = temp.path().join("Demo.app");
        fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIconFile</key><string>demo-icon</string>
</dict>
</plist>"#,
        )
        .unwrap();
        let icon = app.join("Contents/Resources/demo-icon.icns");
        fs::write(&icon, b"fake icns").unwrap();
        assert_eq!(resolve_icon_file(&app), Some(icon.canonicalize().unwrap()));

        let fallback_app = temp.path().join("Fallback.app");
        fs::create_dir_all(fallback_app.join("Contents/Resources")).unwrap();
        let fallback_icon = fallback_app.join("Contents/Resources/AppIcon.icns");
        fs::write(&fallback_icon, b"fake icns").unwrap();
        assert_eq!(
            resolve_icon_file(&fallback_app),
            Some(fallback_icon.canonicalize().unwrap())
        );
    }

    #[test]
    fn rejects_icon_paths_outside_the_app_resources() {
        let temp = tempfile::TempDir::new().unwrap();
        let app = temp.path().join("Escape.app");
        fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIconFile</key><string>../evil</string>
</dict>
</plist>"#,
        )
        .unwrap();
        fs::write(app.join("Contents/evil.icns"), b"fake icns").unwrap();
        assert_eq!(resolve_icon_file(&app), None);
        assert!(load_app_icons(&[app.to_string_lossy().into_owned()]).is_empty());
    }

    #[test]
    fn residual_only_request_requires_at_least_one_residual() {
        let temp = tempfile::TempDir::new().unwrap();
        let app = temp.path().join("Foo.app");
        write_info_plist(&app, "Foo", "com.example.foo");
        let request = UninstallRequest {
            app_path: app.to_string_lossy().into_owned(),
            bundle_id: Some("com.example.foo".to_string()),
            app_name: "Foo".to_string(),
            residual_paths: Vec::new(),
            allow_ask: false,
            remove_app: false,
        };
        let error = uninstall_app(&request, &SafetyPolicy::macos_default()).unwrap_err();
        assert!(error.contains("没有勾选任何残留"));
    }

    #[test]
    fn loads_real_system_icon_when_available() {
        let calculator = Path::new("/System/Applications/Calculator.app");
        if !calculator.is_dir() {
            return;
        }
        let icons = load_app_icons(&[calculator.to_string_lossy().into_owned()]);
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].path, calculator.to_string_lossy());
        assert!(icons[0].data_url.starts_with("data:image/png;base64,"));
        assert!(icons[0].data_url.len() < 512 * 1024);
    }

    #[test]
    fn app_scan_events_serialize_with_camel_case_fields() {
        let event = AppScanEvent::Progress {
            apps_scanned: 3,
            total_bytes: 4096,
            skipped_entries: 1,
            elapsed_ms: 220,
        };
        let value = serde_json::to_value(event).unwrap();
        assert_eq!(value["type"], "progress");
        assert_eq!(value["appsScanned"].as_u64(), Some(3));
        assert_eq!(value["totalBytes"].as_u64(), Some(4096));
    }
}
