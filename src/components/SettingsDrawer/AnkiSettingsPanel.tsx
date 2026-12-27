import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import {
  formatWordLookupsAsAnkiTsv,
  formatWordLookupsAsMarkdown,
} from "../../domain/exportWordLookups.ts";
import { isTauriRuntime } from "../../domain/windowAppearance.ts";
import type { FsrsCardState, FsrsRatingValue, WordLookupEntry } from "../../domain/wordLookup.ts";
import type { AnkiSyncScope, AnkiSyncSummary } from "../../hooks/useAnkiQuickSync.ts";

const DEFAULT_RETENTION = 0.9;
const MS_PER_DAY = 86_400_000;

export const FSRS_RATINGS: readonly {
  readonly rating: FsrsRatingValue;
  readonly label: string;
  readonly className: string;
}[] = [
  { rating: 1, label: "忘记", className: "vocab-rate-again" },
  { rating: 2, label: "困难", className: "vocab-rate-again" },
  { rating: 3, label: "良好", className: "vocab-rate-good" },
  { rating: 4, label: "简单", className: "vocab-rate-good" },
];

export function formatNextDueLabel(fsrs: FsrsCardState | null, rating: FsrsRatingValue): string {
  const label = FSRS_RATINGS.find((r) => r.rating === rating)?.label ?? "良好";
  if (rating === 1) return `${label} · 稍后复习`;
  if (!fsrs) return label;
  const roundedDays = Math.max(
    1,
    Math.round(Math.max(0, (fsrs.dueAt - fsrs.updatedAt) / MS_PER_DAY)),
  );
  return `${label} · ${roundedDays}天后复习`;
}

export async function exportEntriesToFileAndClipboard(
  entries: readonly WordLookupEntry[],
  format: "tsv" | "md",
): Promise<{ status: string | null; error: string | null }> {
  const content =
    format === "tsv" ? formatWordLookupsAsAnkiTsv(entries) : formatWordLookupsAsMarkdown(entries);
  let copied = false;
  try {
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(content);
      copied = true;
    }
  } catch {
    copied = false;
  }
  let downloaded = false;
  try {
    const mime =
      format === "tsv" ? "text/tab-separated-values;charset=utf-8" : "text/markdown;charset=utf-8";
    const url = URL.createObjectURL(new Blob([content], { type: mime }));
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = format === "tsv" ? "word-lookups-anki.tsv" : "word-lookups.md";
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    downloaded = true;
  } catch {
    downloaded = false;
  }
  const label = format === "tsv" ? "Anki TSV" : "Markdown";
  if (copied && downloaded) return { status: `已导出并复制 ${entries.length} 条 ${label}`, error: null };
  if (copied) return { status: `已复制 ${entries.length} 条 ${label} 到剪贴板`, error: null };
  if (downloaded) return { status: `已触发下载 ${entries.length} 条 ${label}`, error: null };
  return { status: null, error: `导出 ${label} 失败，请检查剪贴板权限。` };
}

export interface AnkiConnectConfig {
  readonly url: string;
  readonly deck: string;
  readonly model: string;
}

interface AnkiConnectStatus {
  readonly connected: boolean;
  readonly version: number | null;
  readonly decks: readonly string[];
  readonly models: readonly string[];
  readonly error: string | null;
}

export interface AnkiSettingsPanelProps {
  readonly hasWords: boolean;
  readonly syncScope?: AnkiSyncScope;
  readonly syncButtonLabel?: string;
  readonly onReviewError: (message: string) => void;
}

export function AnkiSettingsPanel({
  hasWords,
  syncScope,
  syncButtonLabel = "同步到 Anki",
  onReviewError,
}: AnkiSettingsPanelProps) {
  const [desiredRetention, setDesiredRetention] = useState<number>(DEFAULT_RETENTION);
  const [ankiConfig, setAnkiConfig] = useState<AnkiConnectConfig>({
    url: "http://127.0.0.1:8765",
    deck: "Default",
    model: "Basic",
  });
  const [ankiStatus, setAnkiStatus] = useState<AnkiConnectStatus | null>(null);
  const [ankiBusy, setAnkiBusy] = useState<"test" | "sync" | null>(null);
  const [ankiMessage, setAnkiMessage] = useState<string | null>(null);
  const [ankiError, setAnkiError] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    void invoke<number>("get_fsrs_desired_retention")
      .then((val) => {
        if (active && typeof val === "number" && Number.isFinite(val)) setDesiredRetention(val);
      })
      .catch(() => {});
    void invoke<AnkiConnectConfig>("get_ankiconnect_config")
      .then((cfg) => {
        if (active && cfg && typeof cfg.url === "string") setAnkiConfig(cfg);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const handleRetentionChange = async (nextVal: number) => {
    const clamped = Math.min(0.95, Math.max(0.8, Number(nextVal.toFixed(2))));
    setDesiredRetention(clamped);
    if (!isTauriRuntime()) return;
    try {
      const saved = await invoke<number>("set_fsrs_desired_retention", { retention: clamped });
      if (typeof saved === "number" && Number.isFinite(saved)) setDesiredRetention(saved);
    } catch (err) {
      onReviewError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleTestAnkiConnect = async () => {
    setAnkiBusy("test");
    setAnkiMessage(null);
    setAnkiError(null);
    try {
      const status = await invoke<AnkiConnectStatus>("check_ankiconnect_status", {
        config: ankiConfig,
      });
      setAnkiStatus(status);
      if (status.connected) setAnkiMessage(`已连接 AnkiConnect v${status.version ?? 6}`);
      else setAnkiError(status.error ?? "无法连接到本地 AnkiConnect。");
    } catch (err) {
      setAnkiStatus(null);
      setAnkiError(err instanceof Error ? err.message : String(err));
    } finally {
      setAnkiBusy(null);
    }
  };

  const handleSyncAnkiConnect = async () => {
    setAnkiBusy("sync");
    setAnkiMessage(null);
    setAnkiError(null);
    try {
      const payload: { config: AnkiConnectConfig; scope?: AnkiSyncScope } = {
        config: ankiConfig,
      };
      if (syncScope) {
        payload.scope = syncScope;
      }
      const summary = await invoke<AnkiSyncSummary>("sync_words_to_ankiconnect", payload);
      const failedCount = summary.failed ?? 0;
      const failedSuffix = failedCount > 0 ? ` · 失败 ${failedCount}` : "";
      setAnkiMessage(
        `已同步到 Anki：新增 ${summary.added} · 更新 ${summary.updated} · 跳过 ${summary.skipped}${failedSuffix}`,
      );
      if (failedCount > 0 && summary.errors && summary.errors.length > 0) {
        setAnkiError(summary.errors[0] ?? null);
      }
    } catch (err) {
      setAnkiError(err instanceof Error ? err.message : String(err));
    } finally {
      setAnkiBusy(null);
    }
  };

  return (
    <section className="vocab-story-panel" aria-label="FSRS-6 与 AnkiConnect 同步设置">
      <div className="vocab-story-header">
        <label className="vocab-story-title" htmlFor="fsrs-desired-retention">
          目标记忆保留率：{Math.round(desiredRetention * 100)}% ({desiredRetention.toFixed(2)})
        </label>
        <input
          id="fsrs-desired-retention"
          type="range"
          min={0.8}
          max={0.95}
          step={0.01}
          value={desiredRetention}
          aria-label="目标记忆保留率"
          onChange={(e) => void handleRetentionChange(Number(e.target.value))}
        />
      </div>
      <div className="vocab-toolbar">
        <input
          type="text"
          className="sentence-input"
          value={ankiConfig.url}
          onChange={(e) => setAnkiConfig((prev) => ({ ...prev, url: e.target.value }))}
          placeholder="http://127.0.0.1:8765"
          aria-label="AnkiConnect 地址"
        />
        <input
          type="text"
          className="sentence-input"
          value={ankiConfig.deck}
          onChange={(e) => setAnkiConfig((prev) => ({ ...prev, deck: e.target.value }))}
          placeholder="Default"
          aria-label="Anki 牌组名称"
        />
        <input
          type="text"
          className="sentence-input"
          value={ankiConfig.model}
          onChange={(e) => setAnkiConfig((prev) => ({ ...prev, model: e.target.value }))}
          placeholder="Basic"
          aria-label="Anki 笔记模板"
        />
        <div className="vocab-export-actions">
          <button
            type="button"
            className="app-btn"
            disabled={ankiBusy !== null}
            onClick={() => void handleTestAnkiConnect()}
          >
            {ankiBusy === "test" ? "检测中…" : "测试连接"}
          </button>
          <button
            type="button"
            className="app-btn"
            disabled={ankiBusy !== null || !hasWords}
            onClick={() => void handleSyncAnkiConnect()}
          >
            {ankiBusy === "sync" ? "同步中…" : syncButtonLabel}
          </button>
        </div>
      </div>
      {ankiStatus?.connected && ankiStatus.decks.length > 0 ? (
        <div className="drawer-item-meta">可用牌组：{ankiStatus.decks.slice(0, 6).join("、")}</div>
      ) : null}
      {ankiMessage ? <div className="drawer-status">{ankiMessage}</div> : null}
      {ankiError ? <div className="drawer-error">{ankiError}</div> : null}
    </section>
  );
}
