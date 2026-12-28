import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { UI_COPY } from "../../domain/copy.ts";

interface DiagnosticsExportResult {
  readonly zipPath: string;
  readonly includedLogFiles: number;
  readonly includedFailingSentence: boolean;
  readonly sizeBytes: number;
}

interface SnapshotTargetInfo {
  readonly icloudAvailable: boolean;
  readonly icloudSnapshotsDir: string | null;
  readonly defaultLocalDir: string;
  readonly configuredDir: string | null;
}

interface SnapshotCounts {
  readonly providers: number;
  readonly customActions: number;
  readonly preferences: number;
  readonly history: number;
  readonly wordLookups: number;
  readonly wordLookupContexts: number;
  readonly fsrsState: number;
  readonly reviewLogs: number;
}

interface SnapshotExportResult {
  readonly path: string;
  readonly usedIcloud: boolean;
  readonly counts: SnapshotCounts;
}

type SnapshotImportMode = "merge" | "replace";

interface SnapshotImportResult {
  readonly mode: SnapshotImportMode;
  readonly rollbackBackupPath: string | null;
  readonly applied: SnapshotCounts;
  readonly skipped: SnapshotCounts;
}

const LAST_FAILING_SENTENCE_STORAGE_KEY = "ga_last_failing_sentence";

function readStoredLastFailingSentence(): string | null {
  try {
    if (typeof window !== "undefined" && "localStorage" in window) {
      const saved = window.localStorage.getItem(LAST_FAILING_SENTENCE_STORAGE_KEY)?.trim();
      return saved ? saved : null;
    }
  } catch {
    // Ignore restricted storage.
  }
  return null;
}

export interface DataMaintenanceSectionProps {
  readonly busy: boolean;
  readonly onBusyChange: (busy: boolean) => void;
  readonly onStatusChange: (status: string | null) => void;
  readonly lastFailingSentence?: string | null;
}

export function DataMaintenanceSection({
  busy,
  onBusyChange,
  onStatusChange,
  lastFailingSentence,
}: DataMaintenanceSectionProps) {
  const [includeFailingSentence, setIncludeFailingSentence] = useState(false);
  const [restorePath, setRestorePath] = useState("");
  const [snapshotPath, setSnapshotPath] = useState("");
  const [importMode, setImportMode] = useState<SnapshotImportMode>("merge");
  const [useIcloud, setUseIcloud] = useState(false);
  const [snapshotTarget, setSnapshotTarget] = useState<SnapshotTargetInfo | null>(null);

  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
      return;
    }
    void invoke<SnapshotTargetInfo>("get_snapshot_target_info")
      .then((info) => {
        setSnapshotTarget(info);
        if (info.icloudAvailable) {
          setUseIcloud(true);
        }
      })
      .catch(() => {});
  }, []);

  const handleExportJsonSnapshot = async () => {
    onBusyChange(true);
    onStatusChange(null);
    try {
      const result = await invoke<SnapshotExportResult>("export_json_snapshot", {
        destDir: null,
        useIcloud: Boolean(snapshotTarget?.icloudAvailable && useIcloud),
      });
      onStatusChange(
        `已导出 JSON 快照：${result.path}（${result.counts.wordLookups} 个生词，${result.counts.history} 条历史，不含 API 密钥）`,
      );
    } catch (err) {
      onStatusChange(`导出 JSON 快照失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      onBusyChange(false);
    }
  };

  const handleImportJsonSnapshot = async () => {
    const trimmed = snapshotPath.trim();
    if (!trimmed) {
      onStatusChange("请先输入 JSON 快照文件路径 (.json)");
      return;
    }
    onBusyChange(true);
    onStatusChange(null);
    try {
      const result = await invoke<SnapshotImportResult>("import_json_snapshot", {
        sourcePath: trimmed,
        mode: importMode,
      });
      const modeLabel = result.mode === "merge" ? "合并" : "覆盖";
      onStatusChange(
        `已完成 JSON 快照${modeLabel}导入（新增/更新 ${result.applied.wordLookups} 个生词、${result.applied.history} 条历史；API 密钥需在本机单独配置）。`,
      );
    } catch (err) {
      onStatusChange(`导入 JSON 快照失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      onBusyChange(false);
    }
  };

  const handleBackupDatabase = async () => {
    onBusyChange(true);
    onStatusChange(null);
    try {
      const savedPath = await invoke<string>("backup_database", { destPath: null });
      onStatusChange(`已备份至：${savedPath}`);
    } catch (err) {
      onStatusChange(`备份失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      onBusyChange(false);
    }
  };

  const handleRestoreDatabase = async () => {
    const trimmed = restorePath.trim();
    if (!trimmed) {
      onStatusChange("请先输入备份文件路径 (.db)");
      return;
    }
    onBusyChange(true);
    onStatusChange(null);
    try {
      await invoke("restore_database", { sourcePath: trimmed });
      onStatusChange("数据库已恢复，重启或刷新视图后生效。");
    } catch (err) {
      onStatusChange(`恢复失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      onBusyChange(false);
    }
  };

  const handleExportDiagnostics = async () => {
    onBusyChange(true);
    onStatusChange(null);
    const resolvedFailingSentence = includeFailingSentence
      ? lastFailingSentence?.trim() || readStoredLastFailingSentence()
      : null;
    try {
      const result = await invoke<DiagnosticsExportResult>("export_diagnostics_bundle", {
        request: {
          includeLastFailingSentence: includeFailingSentence,
          lastFailingSentence: resolvedFailingSentence,
        },
      });
      onStatusChange(
        `已导出诊断包：${result.zipPath}（含 ${result.includedLogFiles} 个日志，已脱敏）`,
      );
    } catch (err) {
      onStatusChange(`导出失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      onBusyChange(false);
    }
  };

  return (
    <>
      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">JSON 便携快照（跨设备 / iCloud）</span>
          <span className="drawer-assistant-desc">
            导出版本化 JSON 快照（含生词、语境、FSRS、历史与配置，不含 API 密钥）；活库绝不直接放进 iCloud Drive
          </span>
          <label className="drawer-assistant-desc" style={{ display: "flex", gap: 6, marginTop: 4 }}>
            <input
              type="checkbox"
              aria-label={UI_COPY.a11y.useIcloudSnapshotDir}
              disabled={!snapshotTarget?.icloudAvailable}
              checked={Boolean(snapshotTarget?.icloudAvailable && useIcloud)}
              onChange={(event) => setUseIcloud(event.target.checked)}
            />
            {snapshotTarget?.icloudAvailable
              ? "保存到 iCloud Drive 快照文件夹（Grammatical Analysis/Snapshots）"
              : "未检测到 iCloud Drive，将导出到本地默认目录"}
          </label>
        </div>
        <button
          type="button"
          className="app-btn"
          aria-label={UI_COPY.a11y.exportJsonSnapshot}
          disabled={busy}
          onClick={() => void handleExportJsonSnapshot()}
        >
          导出 JSON 快照
        </button>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">导入 JSON 便携快照</span>
          <input
            type="text"
            aria-label={UI_COPY.a11y.snapshotFilePath}
            className="topbar-select"
            placeholder="输入 .json 快照文件路径"
            value={snapshotPath}
            onChange={(event) => setSnapshotPath(event.target.value)}
          />
        </div>
        <div className="drawer-appearance-controls">
          <select
            aria-label={UI_COPY.a11y.snapshotImportMode}
            className="topbar-select"
            value={importMode}
            onChange={(event) => {
              if (event.target.value === "merge" || event.target.value === "replace") {
                setImportMode(event.target.value);
              }
            }}
          >
            <option value="merge">合并导入（默认）</option>
            <option value="replace">覆盖导入</option>
          </select>
          <button
            type="button"
            className="app-btn"
            aria-label={UI_COPY.a11y.importJsonSnapshot}
            disabled={busy}
            onClick={() => void handleImportJsonSnapshot()}
          >
            导入快照
          </button>
        </div>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">数据备份与恢复（SQLite .db）</span>
          <span className="drawer-assistant-desc">
            使用 SQLite 在线备份 API 生成独立快照，适合本机整库灾备与快速恢复
          </span>
        </div>
        <div className="drawer-appearance-controls">
          <button
            type="button"
            className="app-btn"
            disabled={busy}
            onClick={() => void handleBackupDatabase()}
          >
            立即备份
          </button>
        </div>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">从 .db 快照恢复</span>
          <input
            type="text"
            aria-label={UI_COPY.a11y.backupFilePath}
            className="topbar-select"
            placeholder="输入 .db 备份文件路径"
            value={restorePath}
            onChange={(event) => setRestorePath(event.target.value)}
          />
        </div>
        <button
          type="button"
          className="app-btn"
          disabled={busy}
          onClick={() => void handleRestoreDatabase()}
        >
          恢复数据库
        </button>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">导出脱敏诊断包</span>
          <span className="drawer-assistant-desc">
            默认不含 API 密钥与用户句子，包含轮转日志与数据库健康摘要
          </span>
          <label className="drawer-assistant-desc" style={{ display: "flex", gap: 6, marginTop: 4 }}>
            <input
              type="checkbox"
              checked={includeFailingSentence}
              onChange={(event) => setIncludeFailingSentence(event.target.checked)}
            />
            附带最近一次失败的句子（可选）
          </label>
        </div>
        <button
          type="button"
          className="app-btn"
          disabled={busy}
          onClick={() => void handleExportDiagnostics()}
        >
          导出诊断
        </button>
      </div>
    </>
  );
}
