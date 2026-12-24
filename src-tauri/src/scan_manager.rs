//! 扫描任务注册与取消。
//!
//! 前端生成 `scan_id`，后端注册一个 `AtomicBool` 取消令牌；扫描线程按固定间隔检查。
//! 同一时间只允许一个扫描任务，避免多个大目录扫描同时抢占磁盘 I/O。
//! 所有扫描入口（缓存、需确认区域、大文件、重复文件、空间分析、应用列表）都经过这里，
//! 这样全局「正在扫描」提示与「停止全部扫描」才能覆盖完整。

use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveScan {
    pub scan_id: String,
    pub label: String,
    pub started_at_ms: u64,
}

#[derive(Debug, Clone)]
struct Job {
    token: Arc<AtomicBool>,
    label: String,
    started_at_ms: u64,
}

#[derive(Debug, Default)]
pub struct ScanManager {
    jobs: Mutex<HashMap<String, Job>>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

impl ScanManager {
    pub fn begin(&self, scan_id: &str, label: &str) -> Result<Arc<AtomicBool>, String> {
        if scan_id.trim().is_empty() {
            return Err("扫描任务 ID 不能为空".to_string());
        }

        let mut jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if !jobs.is_empty() {
            return Err("已有扫描任务正在运行，请先取消或等待完成".to_string());
        }

        let token = Arc::new(AtomicBool::new(false));
        jobs.insert(
            scan_id.to_string(),
            Job {
                token: token.clone(),
                label: label.to_string(),
                started_at_ms: now_ms(),
            },
        );
        Ok(token)
    }

    pub fn cancel(&self, scan_id: &str) -> bool {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(job) = jobs.get(scan_id) {
            job.token.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    /// 请求取消当前正在运行的扫描（同一时间最多一个）。任务本身会在扫描线程返回后清理。
    pub fn cancel_all(&self) -> bool {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if jobs.is_empty() {
            return false;
        }
        for job in jobs.values() {
            job.token.store(true, Ordering::Relaxed);
        }
        true
    }

    pub fn active_scan(&self) -> Option<ActiveScan> {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        jobs.iter().next().map(|(scan_id, job)| ActiveScan {
            scan_id: scan_id.clone(),
            label: job.label.clone(),
            started_at_ms: job.started_at_ms,
        })
    }

    pub fn finish(&self, scan_id: &str) {
        let mut jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        jobs.remove(scan_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_scan_can_run_at_a_time() {
        let manager = ScanManager::default();
        let first = manager.begin("scan-1", "大文件").unwrap();
        assert!(!first.load(Ordering::Relaxed));

        assert!(manager.begin("scan-2", "重复文件").is_err());

        manager.finish("scan-1");
        assert!(manager.begin("scan-2", "重复文件").is_ok());
    }

    #[test]
    fn cancel_sets_token_and_unknown_id_returns_false() {
        let manager = ScanManager::default();
        let token = manager.begin("scan-1", "大文件").unwrap();

        assert!(manager.cancel("scan-1"));
        assert!(token.load(Ordering::Relaxed));
        assert!(!manager.cancel("missing"));

        manager.finish("scan-1");
        assert!(!manager.cancel("scan-1"));
    }

    #[test]
    fn active_scan_reports_label_and_cancel_all_signals_token() {
        let manager = ScanManager::default();
        assert!(manager.active_scan().is_none());
        assert!(!manager.cancel_all());

        let token = manager.begin("scan-1", "空间分析").unwrap();
        let active = manager.active_scan().unwrap();
        assert_eq!(active.scan_id, "scan-1");
        assert_eq!(active.label, "空间分析");
        assert!(active.started_at_ms > 0);

        assert!(manager.cancel_all());
        assert!(token.load(Ordering::Relaxed));

        manager.finish("scan-1");
        assert!(manager.active_scan().is_none());
    }
}
