import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import {
  formatWordLookupsAsAnkiTsv,
  formatWordLookupsAsMarkdown,
} from "../../domain/exportWordLookups.ts";
import { handleRovingKeyDown } from "../../domain/rovingFocus.ts";
import type { ProviderConfig, ProviderId } from "../../domain/types.ts";
import { isTauriRuntime, prefersReducedMotion } from "../../domain/windowAppearance.ts";
import type {
  DueReviewWord,
  FsrsCardState,
  FsrsRatingValue,
  WordLookupContextEntry,
  WordLookupEntry,
  WordLookupWithContexts,
} from "../../domain/wordLookup.ts";
import {
  type VocabStoryTransport,
  findMatchingWordLookup,
  parseStoryHighlights,
  useVocabStoryReview,
} from "../../hooks/useVocabStoryReview.ts";

export type VocabFilterMode = "all" | "blindspot" | "weekly";

const BLINDSPOT_MIN_COUNT = 3;
const WEEKLY_WINDOW_MS = 7 * 86_400_000;
const MS_PER_DAY = 86_400_000;
const STORY_WORD_LIMIT = 10;
const UNDO_DELETE_DELAY_MS = 5_000;
const DEFAULT_RETENTION = 0.9;

const FSRS_RATINGS: readonly {
  readonly rating: FsrsRatingValue;
  readonly label: string;
  readonly className: string;
}[] = [
  { rating: 1, label: "忘记", className: "vocab-rate-again" },
  { rating: 2, label: "困难", className: "vocab-rate-again" },
  { rating: 3, label: "良好", className: "vocab-rate-good" },
  { rating: 4, label: "简单", className: "vocab-rate-good" },
];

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

interface AnkiSyncSummary {
  readonly added: number;
  readonly updated: number;
  readonly skipped: number;
}

export interface VocabTabProps {
  readonly wordLookups: readonly WordLookupEntry[];
  readonly providers?: readonly ProviderConfig[];
  readonly selectedProviderId?: ProviderId | null;
  readonly formatTimestamp: (ms: number) => string;
  readonly onSelectWordLookup?: (entry: WordLookupEntry) => void;
  readonly onDeleteWordLookup?: (id: string) => Promise<void>;
  readonly onClose: () => void;
  readonly storyTransport?: VocabStoryTransport;
}

interface ReviewFeedback {
  readonly rating: FsrsRatingValue;
  readonly fsrs: FsrsCardState | null;
}

interface PendingVocabDelete {
  readonly entryId: string;
  readonly word: string;
}

function formatNextDueLabel(fsrs: FsrsCardState | null, rating: FsrsRatingValue): string {
  const label = FSRS_RATINGS.find((r) => r.rating === rating)?.label ?? "良好";
  if (rating === 1) return `${label} · 稍后复习`;
  if (!fsrs) return label;
  const roundedDays = Math.max(1, Math.round(Math.max(0, (fsrs.dueAt - fsrs.updatedAt) / MS_PER_DAY)));
  return `${label} · ${roundedDays}天后复习`;
}

async function exportEntriesToFileAndClipboard(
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

export function VocabTab({
  wordLookups,
  providers = [],
  selectedProviderId = null,
  formatTimestamp,
  onSelectWordLookup,
  onDeleteWordLookup,
  onClose,
  storyTransport,
}: VocabTabProps) {
  const [filterMode, setFilterMode] = useState<VocabFilterMode>("all");
  const [vocabFilter, setVocabFilter] = useState("");
  const [exportStatus, setExportStatus] = useState<string | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [expandedWord, setExpandedWord] = useState<string | null>(null);
  const [focusedWordLower, setFocusedWordLower] = useState<string | null>(null);
  const [contextsByWord, setContextsByWord] = useState<
    Readonly<Record<string, readonly WordLookupContextEntry[]>>
  >({});
  const fullContextsLoadedRef = useRef<Set<string>>(new Set());
  const [backendBlindspots, setBackendBlindspots] = useState<readonly WordLookupEntry[] | null>(null);
  const [backendWeekly, setBackendWeekly] = useState<readonly WordLookupEntry[] | null>(null);
  const [dueWordSet, setDueWordSet] = useState<ReadonlySet<string>>(() => new Set());
  const [ratingByWord, setRatingByWord] = useState<Readonly<Record<string, ReviewFeedback>>>({});
  const [ratingPendingWord, setRatingPendingWord] = useState<string | null>(null);
  const [reviewError, setReviewError] = useState<string | null>(null);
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
  const [pendingDelete, setPendingDelete] = useState<PendingVocabDelete | null>(null);
  const pendingDeleteRef = useRef<PendingVocabDelete | null>(null);
  const deleteTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onDeleteWordLookupRef = useRef(onDeleteWordLookup);
  onDeleteWordLookupRef.current = onDeleteWordLookup;

  const flushPendingDelete = useCallback(() => {
    if (deleteTimerRef.current !== null) {
      clearTimeout(deleteTimerRef.current);
      deleteTimerRef.current = null;
    }
    const current = pendingDeleteRef.current;
    if (current !== null) {
      pendingDeleteRef.current = null;
      setPendingDelete(null);
      void onDeleteWordLookupRef.current?.(current.entryId);
    }
  }, []);

  const scheduleDelete = useCallback(
    (entry: WordLookupEntry) => {
      flushPendingDelete();
      const next: PendingVocabDelete = { entryId: entry.id, word: entry.word };
      pendingDeleteRef.current = next;
      setPendingDelete(next);
      deleteTimerRef.current = setTimeout(() => {
        deleteTimerRef.current = null;
        if (pendingDeleteRef.current?.entryId === next.entryId) {
          pendingDeleteRef.current = null;
          setPendingDelete(null);
          void onDeleteWordLookupRef.current?.(next.entryId);
        }
      }, UNDO_DELETE_DELAY_MS);
    },
    [flushPendingDelete],
  );

  const cancelPendingDelete = useCallback(() => {
    if (deleteTimerRef.current !== null) {
      clearTimeout(deleteTimerRef.current);
      deleteTimerRef.current = null;
    }
    pendingDeleteRef.current = null;
    setPendingDelete(null);
  }, []);

  useEffect(() => () => flushPendingDelete(), [flushPendingDelete]);

  const storyReview = useVocabStoryReview({ transport: storyTransport });
  const storyProviderId = selectedProviderId ?? providers[0]?.id ?? null;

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

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    void invoke<DueReviewWord[]>("list_due_review_words", { limit: 100 })
      .then((rows) => {
        if (active && Array.isArray(rows)) setDueWordSet(new Set(rows.map((r) => r.wordLower)));
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [wordLookups]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      setBackendBlindspots(null);
      setBackendWeekly(null);
      return;
    }
    let active = true;
    if (filterMode === "blindspot") {
      void invoke<WordLookupEntry[]>("list_blindspot_word_lookups", {
        minCount: BLINDSPOT_MIN_COUNT,
        limit: 100,
      })
        .then((rows) => {
          if (active && Array.isArray(rows)) setBackendBlindspots(rows);
        })
        .catch(() => {
          if (active) setBackendBlindspots(null);
        });
    } else if (filterMode === "weekly") {
      void invoke<WordLookupWithContexts[]>("list_recent_word_lookups_with_contexts", {
        days: 7,
        limit: 50,
      })
        .then((rows) => {
          if (active && Array.isArray(rows)) {
            setBackendWeekly(rows);
            setContextsByWord((prev) => {
              const next = { ...prev };
              for (const row of rows) {
                if (row.contexts?.length && !fullContextsLoadedRef.current.has(row.wordLower)) {
                  next[row.wordLower] = row.contexts;
                }
              }
              return next;
            });
          }
        })
        .catch(() => {
          if (active) setBackendWeekly(null);
        });
    }
    return () => {
      active = false;
    };
  }, [filterMode, wordLookups]);

  const loadContextsForWord = useCallback(async (wordLower: string) => {
    if (fullContextsLoadedRef.current.has(wordLower) || !isTauriRuntime()) return;
    try {
      const rows = await invoke<WordLookupContextEntry[]>("list_word_lookup_contexts", {
        word: wordLower,
      });
      fullContextsLoadedRef.current.add(wordLower);
      setContextsByWord((prev) => ({ ...prev, [wordLower]: Array.isArray(rows) ? rows : [] }));
    } catch {
      setContextsByWord((prev) => (prev[wordLower] ? prev : { ...prev, [wordLower]: [] }));
    }
  }, []);

  const toggleContexts = async (wordLower: string) => {
    if (expandedWord === wordLower) {
      setExpandedWord(null);
      return;
    }
    setExpandedWord(wordLower);
    await loadContextsForWord(wordLower);
  };

  const blindspotCount = useMemo(
    () => wordLookups.filter((item) => item.lookupCount >= BLINDSPOT_MIN_COUNT).length,
    [wordLookups],
  );
  const weeklyCount = useMemo(() => {
    const cutoff = Date.now() - WEEKLY_WINDOW_MS;
    return wordLookups.filter((item) => item.lastLookedUpAt >= cutoff).length;
  }, [wordLookups]);

  const modeFiltered = useMemo(() => {
    if (filterMode === "blindspot") {
      if (backendBlindspots !== null) return backendBlindspots;
      return [...wordLookups]
        .filter((item) => item.lookupCount >= BLINDSPOT_MIN_COUNT)
        .sort((a, b) => b.lookupCount - a.lookupCount || b.lastLookedUpAt - a.lastLookedUpAt);
    }
    if (filterMode === "weekly") {
      if (backendWeekly !== null) return backendWeekly;
      const cutoff = Date.now() - WEEKLY_WINDOW_MS;
      return [...wordLookups]
        .filter((item) => item.lastLookedUpAt >= cutoff)
        .sort((a, b) => b.lastLookedUpAt - a.lastLookedUpAt);
    }
    return wordLookups;
  }, [filterMode, wordLookups, backendBlindspots, backendWeekly]);

  const needle = vocabFilter.trim().toLowerCase();
  const needleFiltered = needle
    ? modeFiltered.filter(
        (item) =>
          item.wordLower.includes(needle) ||
          item.lemma.toLowerCase().includes(needle) ||
          item.contextNote.toLowerCase().includes(needle),
      )
    : modeFiltered;
  const filtered = pendingDelete
    ? needleFiltered.filter((item) => item.id !== pendingDelete.entryId)
    : needleFiltered;

  const handleGenerateStory = () => {
    setReviewError(null);
    const words = filtered.slice(0, STORY_WORD_LIMIT).map((item) => ({
      word: item.word,
      lemma: item.lemma,
      contextNote: item.contextNote,
      sourceSentence: item.sourceSentence,
    }));
    if (words.length > 0) void storyReview.start({ words, providerId: storyProviderId });
  };

  const handleClickStoryWord = (highlightText: string) => {
    const match =
      findMatchingWordLookup(highlightText, filtered) ??
      findMatchingWordLookup(highlightText, wordLookups);
    if (!match) return;
    setFocusedWordLower(match.wordLower);
    setExpandedWord(match.wordLower);
    void loadContextsForWord(match.wordLower);
    const el = document.querySelector(`[data-vocab-word="${CSS.escape(match.wordLower)}"]`);
    if (el && typeof el.scrollIntoView === "function") {
      el.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "nearest" });
    }
  };

  const handleRetentionChange = async (nextVal: number) => {
    const clamped = Math.min(0.95, Math.max(0.8, Number(nextVal.toFixed(2))));
    setDesiredRetention(clamped);
    if (!isTauriRuntime()) return;
    try {
      const saved = await invoke<number>("set_fsrs_desired_retention", { retention: clamped });
      if (typeof saved === "number" && Number.isFinite(saved)) setDesiredRetention(saved);
    } catch (err) {
      setReviewError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSubmitRating = async (entry: WordLookupEntry, rating: FsrsRatingValue) => {
    setReviewError(null);
    setRatingPendingWord(entry.wordLower);
    try {
      const updated = isTauriRuntime()
        ? await invoke<FsrsCardState>("submit_word_review_rating", { word: entry.wordLower, rating })
        : null;
      setRatingByWord((prev) => ({ ...prev, [entry.wordLower]: { rating, fsrs: updated } }));
      setDueWordSet((prev) => {
        const next = new Set(prev);
        if (rating === 3 || rating === 4) next.delete(entry.wordLower);
        else next.add(entry.wordLower);
        return next;
      });
    } catch (err) {
      setReviewError(err instanceof Error ? err.message : String(err));
    } finally {
      setRatingPendingWord(null);
    }
  };

  const handleTestAnkiConnect = async () => {
    setAnkiBusy("test");
    setAnkiMessage(null);
    setAnkiError(null);
    try {
      const status = await invoke<AnkiConnectStatus>("check_ankiconnect_status", { config: ankiConfig });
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
      const summary = await invoke<AnkiSyncSummary>("sync_words_to_ankiconnect", {
        config: ankiConfig,
        limit: 500,
      });
      setAnkiMessage(
        `已同步到 Anki：新增 ${summary.added} · 更新 ${summary.updated} · 跳过 ${summary.skipped}`,
      );
    } catch (err) {
      setAnkiError(err instanceof Error ? err.message : String(err));
    } finally {
      setAnkiBusy(null);
    }
  };

  const triggerExport = async (format: "tsv" | "md") => {
    if (filtered.length === 0) return;
    setExportStatus(null);
    setExportError(null);
    const res = await exportEntriesToFileAndClipboard(filtered, format);
    setExportStatus(res.status);
    setExportError(res.error);
  };

  const storyText =
    storyReview.state.kind === "streaming"
      ? storyReview.state.streamedText
      : storyReview.state.kind === "ready"
        ? storyReview.state.story
        : "";
  const storySegments = useMemo(() => parseStoryHighlights(storyText), [storyText]);

  return (
    <div className="vocab-tab-body">
      <div
        className="vocab-filter-pills"
        role="tablist"
        aria-label={UI_COPY.a11y.vocabReviewFilters}
        onKeyDown={(e) =>
          handleRovingKeyDown(e.currentTarget, e, '[role="tab"]:not(:disabled)', "horizontal", true)
        }
      >
        <button
          type="button" role="tab" aria-selected={filterMode === "all"}
          className={`vocab-filter-pill${filterMode === "all" ? " active" : ""}`}
          data-vocab-filter="all" onClick={() => setFilterMode("all")}
        >
          全部词库 ({wordLookups.length})
        </button>
        <button
          type="button" role="tab" aria-selected={filterMode === "blindspot"}
          className={`vocab-filter-pill${filterMode === "blindspot" ? " active" : ""}`}
          data-vocab-filter="blindspot" onClick={() => setFilterMode("blindspot")}
        >
          高频盲区 ≥3 ({blindspotCount})
        </button>
        <button
          type="button" role="tab" aria-selected={filterMode === "weekly"}
          className={`vocab-filter-pill${filterMode === "weekly" ? " active" : ""}`}
          data-vocab-filter="weekly" onClick={() => setFilterMode("weekly")}
        >
          本周生词 7天 ({weeklyCount})
        </button>
      </div>

      <div className="vocab-toolbar">
        <input
          type="text" className="sentence-input" value={vocabFilter}
          onChange={(e) => setVocabFilter(e.target.value)}
          placeholder="筛选单词、原型或释义..."
          aria-label={UI_COPY.a11y.filterWordLookups}
        />
        <div className="vocab-export-actions">
          {storyReview.state.kind === "streaming" ? (
            <button type="button" className="app-btn" onClick={() => void storyReview.cancel()}>
              取消生成
            </button>
          ) : (
            <button type="button" className="app-btn primary" disabled={filtered.length === 0} onClick={handleGenerateStory}>
              生成语境复习短文
            </button>
          )}
          <button type="button" className="app-btn" disabled={filtered.length === 0} onClick={() => void triggerExport("tsv")}>
            导出 Anki TSV
          </button>
          <button type="button" className="app-btn" disabled={filtered.length === 0} onClick={() => void triggerExport("md")}>
            导出 Markdown
          </button>
        </div>
      </div>

      <section className="vocab-story-panel" aria-label="FSRS-6 与 AnkiConnect 同步设置">
        <div className="vocab-story-header">
          <label className="vocab-story-title" htmlFor="fsrs-desired-retention">
            目标记忆保留率：{Math.round(desiredRetention * 100)}% ({desiredRetention.toFixed(2)})
          </label>
          <input
            id="fsrs-desired-retention" type="range" min={0.8} max={0.95} step={0.01}
            value={desiredRetention} aria-label="目标记忆保留率"
            onChange={(e) => void handleRetentionChange(Number(e.target.value))}
          />
        </div>
        <div className="vocab-toolbar">
          <input
            type="text" className="sentence-input" value={ankiConfig.url}
            onChange={(e) => setAnkiConfig((prev) => ({ ...prev, url: e.target.value }))}
            placeholder="http://127.0.0.1:8765" aria-label="AnkiConnect 地址"
          />
          <input
            type="text" className="sentence-input" value={ankiConfig.deck}
            onChange={(e) => setAnkiConfig((prev) => ({ ...prev, deck: e.target.value }))}
            placeholder="Default" aria-label="Anki 牌组名称"
          />
          <input
            type="text" className="sentence-input" value={ankiConfig.model}
            onChange={(e) => setAnkiConfig((prev) => ({ ...prev, model: e.target.value }))}
            placeholder="Basic" aria-label="Anki 笔记模板"
          />
          <div className="vocab-export-actions">
            <button type="button" className="app-btn" disabled={ankiBusy !== null} onClick={() => void handleTestAnkiConnect()}>
              {ankiBusy === "test" ? "检测中…" : "测试连接"}
            </button>
            <button
              type="button" className="app-btn"
              disabled={ankiBusy !== null || wordLookups.length === 0}
              onClick={() => void handleSyncAnkiConnect()}
            >
              {ankiBusy === "sync" ? "同步中…" : "同步到 Anki"}
            </button>
          </div>
        </div>
        {ankiStatus?.connected && ankiStatus.decks.length > 0 ? (
          <div className="drawer-item-meta">可用牌组：{ankiStatus.decks.slice(0, 6).join("、")}</div>
        ) : null}
        {ankiMessage ? <div className="drawer-status">{ankiMessage}</div> : null}
        {ankiError ? <div className="drawer-error">{ankiError}</div> : null}
      </section>

      {storyReview.state.kind !== "idle" ? (
        <section className="vocab-story-panel" aria-label={UI_COPY.a11y.contextualReviewStory}>
          <div className="vocab-story-header">
            <span className="vocab-story-title">
              语境复习短文
              {storyReview.state.kind === "streaming" ? " · 生成中…" : ""}
              {storyReview.state.kind === "ready" && storyReview.state.modelLabel
                ? ` · ${storyReview.state.modelLabel}`
                : ""}
            </span>
            <button
              type="button" className="vocab-story-dismiss" aria-label={UI_COPY.a11y.closeReviewStory}
              onClick={() => {
                if (storyReview.state.kind === "streaming") void storyReview.cancel();
                else storyReview.reset();
              }}
            >
              ×
            </button>
          </div>
          {storyReview.state.kind === "error" ? (
            <div className="drawer-error">{storyReview.state.message}</div>
          ) : (
            <p className="vocab-story-body">
              {storySegments.length === 0 ? (
                <span className="drawer-item-meta">正在编织语境短文…</span>
              ) : (
                storySegments.map((seg, idx) =>
                  seg.kind === "word" ? (
                    <button
                      key={`${seg.normalized}-${idx}`} type="button" className="vocab-story-highlight"
                      data-story-word={seg.normalized} onClick={() => handleClickStoryWord(seg.text)}
                    >
                      {seg.text}
                    </button>
                  ) : (
                    <span key={idx}>{seg.text}</span>
                  ),
                )
              )}
            </p>
          )}
        </section>
      ) : null}

      {exportStatus ? <div className="drawer-status">{exportStatus}</div> : null}
      {exportError ? <div className="drawer-error">{exportError}</div> : null}
      {reviewError ? <div className="drawer-error">{reviewError}</div> : null}

      <div className="drawer-list">
        {filtered.length === 0 ? (
          <div className="empty-state">
            {filterMode === "blindspot"
              ? "暂无查词 ≥3 次的高频盲区词。"
              : filterMode === "weekly"
                ? "近 7 天暂无生词记录。"
                : "暂无查词记录。"}
          </div>
        ) : (
          filtered.map((entry) => {
            const isExpanded = expandedWord === entry.wordLower;
            const isFocused = focusedWordLower === entry.wordLower;
            const contexts = contextsByWord[entry.wordLower];
            const feedback = ratingByWord[entry.wordLower];
            const isDue = dueWordSet.has(entry.wordLower);
            const isRatingBusy = ratingPendingWord === entry.wordLower;

            return (
              <div
                key={entry.id}
                className={`vocab-item-block${isFocused ? " is-focused" : ""}`}
                data-vocab-word={entry.wordLower}
              >
                <div className="vocab-item-row">
                  <button
                    type="button" className="drawer-item vocab-item-main"
                    onClick={() => {
                      onSelectWordLookup?.(entry);
                      onClose();
                    }}
                  >
                    <span className="drawer-item-title">
                      <span>
                        {entry.word}
                        {entry.lemma && entry.lemma.toLowerCase() !== entry.wordLower ? ` → ${entry.lemma}` : ""}
                      </span>
                      <span className="vocab-badges">
                        {isDue && !feedback ? <span className="vocab-due-badge">待复习</span> : null}
                        {feedback ? (
                          <span className="vocab-review-badge">
                            {formatNextDueLabel(feedback.fsrs, feedback.rating)}
                          </span>
                        ) : null}
                        <span className="vocab-count-pill">×{entry.lookupCount}</span>
                      </span>
                    </span>
                    {entry.contextNote ? <span className="vocab-item-note">{entry.contextNote}</span> : null}
                    <span className="drawer-item-meta">
                      {entry.sourceApp ? `${entry.sourceApp} · ` : ""}
                      {formatTimestamp(entry.lastLookedUpAt)}
                    </span>
                  </button>
                  {entry.lookupCount > 1 || entry.sourceSentence ? (
                    <button
                      type="button" className="vocab-expand-btn"
                      aria-label={UI_COPY.a11y.wordContexts(entry.word)} title="查看多语境原句"
                      onClick={() => void toggleContexts(entry.wordLower)}
                    >
                      {isExpanded ? "▾" : "▸"}
                    </button>
                  ) : null}
                  {onDeleteWordLookup ? (
                    <button
                      type="button" className="vocab-delete-btn"
                      aria-label={UI_COPY.a11y.deleteWord(entry.word)} title="删除记录"
                      onClick={() => scheduleDelete(entry)}
                    >
                      ×
                    </button>
                  ) : null}
                </div>

                <div className="vocab-review-actions">
                  {FSRS_RATINGS.map((btn) => (
                    <button
                      key={btn.rating} type="button"
                      className={`vocab-rate-btn ${btn.className}${feedback?.rating === btn.rating ? " is-selected" : ""}`}
                      disabled={isRatingBusy} aria-label={`${btn.label} ${entry.word}`}
                      onClick={() => void handleSubmitRating(entry, btn.rating)}
                    >
                      {btn.label}
                    </button>
                  ))}
                </div>

                {isExpanded ? (
                  <div className="vocab-contexts-list">
                    {!contexts || contexts.length === 0 ? (
                      entry.sourceSentence ? (
                        <div className="vocab-context-item">
                          <div className="vocab-context-sent">{entry.sourceSentence}</div>
                        </div>
                      ) : (
                        <div className="drawer-item-meta">{!contexts ? "加载语境历史…" : "暂无历史原句"}</div>
                      )
                    ) : (
                      contexts.map((ctx) => (
                        <div key={ctx.id} className="vocab-context-item">
                          <div className="vocab-context-sent">{ctx.sourceSentence}</div>
                          <div className="drawer-item-meta">
                            {ctx.contextNote ? `${ctx.contextNote} · ` : ""}
                            {ctx.sourceApp ? `${ctx.sourceApp} · ` : ""}
                            {formatTimestamp(ctx.lastSeenAt)}
                          </div>
                        </div>
                      ))
                    )}
                  </div>
                ) : null}
              </div>
            );
          })
        )}
      </div>

      {pendingDelete ? (
        <div className="vocab-undo-toast" role="status">
          <span>已移除「{pendingDelete.word}」</span>
          <button type="button" className="vocab-undo-btn" onClick={cancelPendingDelete}>撤销</button>
        </div>
      ) : null}
    </div>
  );
}
