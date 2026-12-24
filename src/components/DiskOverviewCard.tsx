import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DeleteReport, DiskOverview, PermanentTicket } from "../types";
import { formatBytes, formatCount, toErrorMessage } from "../lib/format";
import { DeleteConfirmDialog } from "./DeleteConfirmDialog";
import { AlertIcon, CheckIcon, CloseIcon, TrashIcon } from "./Icons";

interface DiskOverviewCardProps {
  /** 其它操作完成后递增该值可让卡片重新读取磁盘信息。 */
  refreshKey?: number;
}

const TRASH_NOTES = [
  "清空后，废纸篓中的项目会被永久删除，无法使用「放回原处」恢复，也无法通过本应用找回。",
  "只清空当前用户主目录下的 .Trash；符号链接会被跳过并列出，不会跟随到其它位置。",
  "正在被其它程序占用的项目可能无法删除，会保留在废纸篓中并给出原因。",
];

export function DiskOverviewCard({ refreshKey = 0 }: DiskOverviewCardProps) {
  const [overview, setOverview] = useState<DiskOverview | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [emptying, setEmptying] = useState(false);
  const [report, setReport] = useState<DeleteReport | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const result = await invoke<DiskOverview>("disk_overview");
      setOverview(result);
      setError(null);
    } catch (loadError) {
      setError(toErrorMessage(loadError));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load, refreshKey]);

  const emptyTrash = async () => {
    if (emptying) return;
    setEmptying(true);
    try {
      const ticket = await invoke<PermanentTicket>("prepare_empty_trash");
      const result = await invoke<DeleteReport>("empty_trash", {
        token: ticket.token,
      });
      setReport(result);
      setConfirmOpen(false);
      await load();
    } catch (emptyError) {
      setError(toErrorMessage(emptyError));
      setConfirmOpen(false);
    } finally {
      setEmptying(false);
    }
  };

  const usedPercent =
    overview && overview.totalBytes > 0
      ? Math.min(100, (overview.usedBytes / overview.totalBytes) * 100)
      : 0;
  const lowSpace =
    overview !== null &&
    overview.totalBytes > 0 &&
    (overview.availableBytes < 10 * 1024 ** 3 ||
      overview.availableBytes / overview.totalBytes < 0.08);
  const canEmptyTrash =
    overview !== null && overview.trashItemCount > 0 && !loading && !emptying;

  return (
    <section className="disk-overview" aria-label="磁盘总览">
      <div className="disk-overview-head">
        <div>
          <p className="eyebrow">DISK OVERVIEW · 磁盘总览</p>
          <h2>{overview ? overview.volumeName : "正在读取磁盘信息"}</h2>
          {overview && (
            <p className="disk-mount">
              挂载于 <code>{overview.mountPath}</code>
            </p>
          )}
        </div>
        <div className="disk-actions">
          <button
            type="button"
            className="btn ghost small"
            onClick={() => void load()}
            disabled={loading}
          >
            {loading ? "读取中…" : "刷新"}
          </button>
          <button
            type="button"
            className="btn danger small"
            onClick={() => setConfirmOpen(true)}
            disabled={!canEmptyTrash}
            title={
              canEmptyTrash
                ? "永久清空当前用户的废纸篓"
                : "废纸篓为空或尚未读取完成"
            }
          >
            <TrashIcon size={14} />
            清空废纸篓
          </button>
        </div>
      </div>

      {overview && (
        <>
          <div className="disk-capacity">
            <div
              className={`disk-bar${lowSpace ? " is-warn" : ""}`}
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(usedPercent)}
              aria-label="磁盘已用空间比例"
            >
              <span style={{ width: `${usedPercent}%` }} />
            </div>
            <span className="disk-percent">
              已用 {usedPercent.toFixed(0)}%
            </span>
          </div>

          <div className="disk-metrics">
            <div className="disk-metric">
              <span>总容量</span>
              <strong>{formatBytes(overview.totalBytes)}</strong>
            </div>
            <div className="disk-metric">
              <span>可用空间</span>
              <strong className={lowSpace ? "is-warn" : ""}>
                {formatBytes(overview.availableBytes)}
              </strong>
            </div>
            <div className="disk-metric">
              <span>已使用</span>
              <strong>{formatBytes(overview.usedBytes)}</strong>
            </div>
            <div className="disk-metric">
              <span>废纸篓待清空</span>
              <strong>
                {formatBytes(overview.trashBytes)}
                <small>
                  {" "}
                  · {formatCount(overview.trashItemCount)} 项
                </small>
              </strong>
            </div>
          </div>

          {lowSpace && (
            <p className="disk-warning">
              可用空间偏低：可先清空废纸篓，或到各页面把可回收内容移入废纸篓后再清空。
            </p>
          )}

          {overview.trashItemCount > 0 && !report && (
            <p className="disk-hint">
              移到废纸篓的项目仍占用磁盘空间；确认不再需要后，点击「清空废纸篓」才会真正释放。
            </p>
          )}
        </>
      )}

      {error && (
        <div className="notice is-error">
          <span className="notice-icon">
            <AlertIcon size={20} />
          </span>
          <div className="notice-copy">
            <strong>磁盘信息读取失败</strong>
            <p>{error}</p>
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={() => setError(null)}
            aria-label="关闭错误提示"
          >
            <CloseIcon />
          </button>
        </div>
      )}

      {report && (
        <div className="notice is-success">
          <span className="notice-icon">
            <CheckIcon size={20} />
          </span>
          <div className="notice-copy">
            <strong>
              {report.removed.length > 0
                ? `已清空废纸篓，释放 ${formatBytes(report.freedBytes)}`
                : "废纸篓没有可清空的项目"}
            </strong>
            <p>
              {report.removed.length > 0
                ? `${formatCount(report.removed.length)} 项已永久删除，无法恢复。`
                : "所选项目均被跳过，未发生删除。"}
            </p>
            {report.skipped.length > 0 && (
              <details className="report-details">
                <summary>
                  {formatCount(report.skipped.length)} 项未清空，查看原因
                </summary>
                <ul>
                  {report.skipped.map((entry) => (
                    <li key={entry.path}>
                      <code>{entry.path}</code>
                      <span>{entry.reason}</span>
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </div>
          <button
            type="button"
            className="icon-btn"
            onClick={() => setReport(null)}
            aria-label="关闭清空结果"
          >
            <CloseIcon />
          </button>
        </div>
      )}

      <DeleteConfirmDialog
        open={confirmOpen}
        count={overview?.trashItemCount ?? 0}
        totalBytes={overview?.trashBytes ?? 0}
        busy={emptying}
        title="确认清空废纸篓？"
        notes={TRASH_NOTES}
        confirmLabel="清空废纸篓"
        requireAcknowledgement
        acknowledgementLabel="我了解清空后无法恢复这些文件。"
        danger
        onCancel={() => setConfirmOpen(false)}
        onConfirm={() => void emptyTrash()}
      />
    </section>
  );
}