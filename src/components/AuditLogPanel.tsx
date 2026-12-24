import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { AuditEntry } from "../types";
import { toErrorMessage } from "../lib/format";

const ACTION_LABELS: Record<string, string> = {
  TRASH_OK: "移入废纸篓",
  TRASH_FAIL: "移入失败",
  PERMANENT_DELETE: "永久删除",
  PERMANENT_FAIL: "永久删除失败",
  TRASH_EMPTY: "清空废纸篓",
  TRASH_EMPTY_FAIL: "清空失败",
};

function actionLabel(action: string): string {
  return ACTION_LABELS[action] ?? action;
}

function actionChipClass(action: string): string {
  return action.endsWith("_FAIL") ? "chip chip-ask" : "chip chip-safe";
}

function formatTimestamp(ms: number): string {
  if (!ms) return "—";
  return new Intl.DateTimeFormat("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  }).format(new Date(ms));
}

const ENTRY_LIMIT = 50;

export function AuditLogPanel() {
  const [entries, setEntries] = useState<AuditEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const result = await invoke<AuditEntry[]>("recent_audit_entries", {
        limit: ENTRY_LIMIT,
      });
      setEntries(result);
      setError(null);
    } catch (loadError) {
      setError(toErrorMessage(loadError));
    } finally {
      setLoading(false);
      setLoaded(true);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <section className="audit-panel" aria-label="清理记录">
      <div className="audit-head">
        <div>
          <p className="eyebrow">AUDIT LOG · 清理记录</p>
          <h2>最近删除与清空操作</h2>
          <p className="audit-sub">
            仅记录在本地 <code>~/Library/Logs/SpaceSweeper/audit.log</code>
            ，超过 1 MB 自动轮转一份旧日志，不会上传。
          </p>
        </div>
        <button
          type="button"
          className="btn ghost small"
          onClick={() => void load()}
          disabled={loading}
        >
          {loading ? "读取中…" : "刷新记录"}
        </button>
      </div>

      {error && (
        <p className="audit-error" role="alert">
          读取清理记录失败：{error}
        </p>
      )}

      {!error && loaded && entries.length === 0 && (
        <p className="audit-empty">
          还没有记录；执行删除或清空废纸篓后会出现在这里。
        </p>
      )}

      {entries.length > 0 && (
        <ul className="audit-list">
          {entries.map((entry, index) => (
            <li
              className="audit-row"
              key={`${entry.timestampMs}-${entry.action}-${index}`}
            >
              <time className="audit-time">
                {formatTimestamp(entry.timestampMs)}
              </time>
              <span className={actionChipClass(entry.action)}>
                {actionLabel(entry.action)}
              </span>
              <code className="audit-path" title={entry.path}>
                {entry.path}
              </code>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}