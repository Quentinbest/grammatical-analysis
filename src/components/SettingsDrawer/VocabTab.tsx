import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  formatWordLookupsAsAnkiTsv,
  formatWordLookupsAsMarkdown,
} from "../../domain/exportWordLookups.ts";
import { handleRovingKeyDown } from "../../domain/rovingFocus.ts";
import type { ProviderConfig, ProviderId } from "../../domain/types.ts";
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

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function formatNextDueLabel(fsrs: FsrsCardState | null, rating: FsrsRatingValue): string {
  if (!fsrs) {
    return rating === 3 ? "已掌握" : "仍模糊";
  }
  const deltaDays = Math.max(0, (fsrs.dueAt - fsrs.updatedAt) / MS_PER_DAY);
  if (rating === 1) {
    return "仍模糊 · 稍后复习";
  }
  const roundedDays = Math.max(1, Math.round(deltaDays));
  return `已掌握 · ${roundedDays}天后复习`;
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
  const [backendBlindspots, setBackendBlindspots] = useState<readonly WordLookupEntry[] | null>(
    null,
  );
  const [backendWeekly, setBackendWeekly] = useState<readonly WordLookupEntry[] | null>(null);
  const [dueWordSet, setDueWordSet] = useState<ReadonlySet<string>>(() => new Set());
  const [ratingByWord, setRatingByWord] = useState<Readonly<Record<string, ReviewFeedback>>>({});
  const [ratingPendingWord, setRatingPendingWord] = useState<string | null>(null);
  const [reviewError, setReviewError] = useState<string | null>(null);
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

  useEffect(() => {
    return () => {
      if (deleteTimerRef.current !== null) {
        clearTimeout(deleteTimerRef.current);
        deleteTimerRef.current = null;
      }
      const current = pendingDeleteRef.current;
      if (current !== null) {
        pendingDeleteRef.current = null;
        void onDeleteWordLookupRef.current?.(current.entryId);
      }
    };
  }, []);

  const storyReview = useVocabStoryReview({ transport: storyTransport });
  const storyProviderId = selectedProviderId ?? providers[0]?.id ?? null;

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    void invoke<DueReviewWord[]>("list_due_review_words", { limit: 100 })
      .then((rows) => {
        if (active && Array.isArray(rows)) {
          setDueWordSet(new Set(rows.map((r) => r.wordLower)));
        }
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
          if (active && Array.isArray(rows)) {
            setBackendBlindspots(rows);
          }
        })
        .catch(() => {
          if (active) {
            setBackendBlindspots(null);
          }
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
                if (
                  row.contexts &&
                  row.contexts.length > 0 &&
                  !fullContextsLoadedRef.current.has(row.wordLower)
                ) {
                  next[row.wordLower] = row.contexts;
                }
              }
              return next;
            });
          }
        })
        .catch(() => {
          if (active) {
            setBackendWeekly(null);
          }
        });
    }
    return () => {
      active = false;
    };
  }, [filterMode, wordLookups]);

  const loadContextsForWord = useCallback(async (wordLower: string) => {
    if (fullContextsLoadedRef.current.has(wordLower)) {
      return;
    }
    if (!isTauriRuntime()) {
      return;
    }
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
      if (backendBlindspots !== null) {
        return backendBlindspots;
      }
      return [...wordLookups]
        .filter((item) => item.lookupCount >= BLINDSPOT_MIN_COUNT)
        .sort(
          (a, b) => b.lookupCount - a.lookupCount || b.lastLookedUpAt - a.lastLookedUpAt,
        );
    }
    if (filterMode === "weekly") {
      if (backendWeekly !== null) {
        return backendWeekly;
      }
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
    if (words.length === 0) {
      return;
    }
    void storyReview.start({ words, providerId: storyProviderId });
  };

  const handleClickStoryWord = (highlightText: string) => {
    const match =
      findMatchingWordLookup(highlightText, filtered) ??
      findMatchingWordLookup(highlightText, wordLookups);
    if (!match) {
      return;
    }
    setFocusedWordLower(match.wordLower);
    setExpandedWord(match.wordLower);
    void loadContextsForWord(match.wordLower);
    const el = document.querySelector(`[data-vocab-word="${CSS.escape(match.wordLower)}"]`);
    if (el && typeof el.scrollIntoView === "function") {
      el.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  };

  const handleSubmitRating = async (entry: WordLookupEntry, rating: FsrsRatingValue) => {
    setReviewError(null);
    setRatingPendingWord(entry.wordLower);
    try {
      let updated: FsrsCardState | null = null;
      if (isTauriRuntime()) {
        updated = await invoke<FsrsCardState>("submit_word_review_rating", {
          word: entry.wordLower,
          rating,
        });
      }
      setRatingByWord((prev) => ({
        ...prev,
        [entry.wordLower]: { rating, fsrs: updated },
      }));
      setDueWordSet((prev) => {
        const next = new Set(prev);
        if (rating === 3 || rating === 4) {
          next.delete(entry.wordLower);
        } else {
          next.add(entry.wordLower);
        }
        return next;
      });
    } catch (err) {
      setReviewError(err instanceof Error ? err.message : String(err));
    } finally {
      setRatingPendingWord(null);
    }
  };

  const triggerExport = async (format: "tsv" | "md") => {
    if (filtered.length === 0) {
      return;
    }
    setExportStatus(null);
    setExportError(null);
    const content =
      format === "tsv"
        ? formatWordLookupsAsAnkiTsv(filtered)
        : formatWordLookupsAsMarkdown(filtered);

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
        format === "tsv"
          ? "text/tab-separated-values;charset=utf-8"
          : "text/markdown;charset=utf-8";
      const blob = new Blob([content], { type: mime });
      const url = URL.createObjectURL(blob);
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
    if (copied && downloaded) {
      setExportStatus(`已导出并复制 ${filtered.length} 条 ${label}`);
    } else if (copied) {
      setExportStatus(`已复制 ${filtered.length} 条 ${label} 到剪贴板`);
    } else if (downloaded) {
      setExportStatus(`已触发下载 ${filtered.length} 条 ${label}`);
    } else {
      setExportError(`导出 ${label} 失败，请检查剪贴板权限。`);
    }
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
        aria-label="Vocab review filters"
        onKeyDown={(e) => handleRovingKeyDown(e.currentTarget, e, '[role="tab"]:not(:disabled)', "horizontal", true)}
      >
        <button
          type="button"
          role="tab"
          aria-selected={filterMode === "all"}
          className={`vocab-filter-pill${filterMode === "all" ? " active" : ""}`}
          data-vocab-filter="all"
          onClick={() => setFilterMode("all")}
        >
          全部词库 ({wordLookups.length})
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={filterMode === "blindspot"}
          className={`vocab-filter-pill${filterMode === "blindspot" ? " active" : ""}`}
          data-vocab-filter="blindspot"
          onClick={() => setFilterMode("blindspot")}
        >
          高频盲区 ≥3 ({blindspotCount})
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={filterMode === "weekly"}
          className={`vocab-filter-pill${filterMode === "weekly" ? " active" : ""}`}
          data-vocab-filter="weekly"
          onClick={() => setFilterMode("weekly")}
        >
          本周生词 7天 ({weeklyCount})
        </button>
      </div>

      <div className="vocab-toolbar">
        <input
          type="text"
          className="sentence-input"
          value={vocabFilter}
          onChange={(e) => setVocabFilter(e.target.value)}
          placeholder="筛选单词、原型或释义..."
          aria-label="Filter word lookups"
        />
        <div className="vocab-export-actions">
          {storyReview.state.kind === "streaming" ? (
            <button
              type="button"
              className="app-btn"
              onClick={() => void storyReview.cancel()}
            >
              取消生成
            </button>
          ) : (
            <button
              type="button"
              className="app-btn primary"
              disabled={filtered.length === 0}
              onClick={handleGenerateStory}
            >
              生成语境复习短文
            </button>
          )}
          <button
            type="button"
            className="app-btn"
            disabled={filtered.length === 0}
            onClick={() => void triggerExport("tsv")}
          >
            导出 Anki TSV
          </button>
          <button
            type="button"
            className="app-btn"
            disabled={filtered.length === 0}
            onClick={() => void triggerExport("md")}
          >
            导出 Markdown
          </button>
        </div>
      </div>

      {storyReview.state.kind !== "idle" ? (
        <section className="vocab-story-panel" aria-label="Contextual review story">
          <div className="vocab-story-header">
            <span className="vocab-story-title">
              语境复习短文
              {storyReview.state.kind === "streaming" ? " · 生成中…" : ""}
              {storyReview.state.kind === "ready" && storyReview.state.modelLabel
                ? ` · ${storyReview.state.modelLabel}`
                : ""}
            </span>
            <button
              type="button"
              className="vocab-story-dismiss"
              aria-label="Close review story"
              onClick={() => {
                if (storyReview.state.kind === "streaming") {
                  void storyReview.cancel();
                } else {
                  storyReview.reset();
                }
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
                      key={`${seg.normalized}-${idx}`}
                      type="button"
                      className="vocab-story-highlight"
                      data-story-word={seg.normalized}
                      onClick={() => handleClickStoryWord(seg.text)}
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
                    type="button"
                    className="drawer-item vocab-item-main"
                    onClick={() => {
                      onSelectWordLookup?.(entry);
                      onClose();
                    }}
                  >
                    <span className="drawer-item-title">
                      <span>
                        {entry.word}
                        {entry.lemma && entry.lemma.toLowerCase() !== entry.wordLower
                          ? ` → ${entry.lemma}`
                          : ""}
                      </span>
                      <span className="vocab-badges">
                        {isDue && !feedback ? (
                          <span className="vocab-due-badge">待复习</span>
                        ) : null}
                        {feedback ? (
                          <span className="vocab-review-badge">
                            {formatNextDueLabel(feedback.fsrs, feedback.rating)}
                          </span>
                        ) : null}
                        <span className="vocab-count-pill">×{entry.lookupCount}</span>
                      </span>
                    </span>
                    {entry.contextNote ? (
                      <span className="vocab-item-note">{entry.contextNote}</span>
                    ) : null}
                    <span className="drawer-item-meta">
                      {entry.sourceApp ? `${entry.sourceApp} · ` : ""}
                      {formatTimestamp(entry.lastLookedUpAt)}
                    </span>
                  </button>
                  {entry.lookupCount > 1 || entry.sourceSentence ? (
                    <button
                      type="button"
                      className="vocab-expand-btn"
                      aria-label={`Contexts for ${entry.word}`}
                      title="查看多语境原句"
                      onClick={() => void toggleContexts(entry.wordLower)}
                    >
                      {isExpanded ? "▾" : "▸"}
                    </button>
                  ) : null}
                  {onDeleteWordLookup ? (
                    <button
                      type="button"
                      className="vocab-delete-btn"
                      aria-label={`Delete ${entry.word}`}
                      title="删除记录"
                      onClick={() => scheduleDelete(entry)}
                    >
                      ×
                    </button>
                  ) : null}
                </div>

                <div className="vocab-review-actions">
                  <button
                    type="button"
                    className={`vocab-rate-btn vocab-rate-good${
                      feedback?.rating === 3 ? " is-selected" : ""
                    }`}
                    disabled={isRatingBusy}
                    aria-label={`已掌握 ${entry.word}`}
                    onClick={() => void handleSubmitRating(entry, 3)}
                  >
                    已掌握
                  </button>
                  <button
                    type="button"
                    className={`vocab-rate-btn vocab-rate-again${
                      feedback?.rating === 1 ? " is-selected" : ""
                    }`}
                    disabled={isRatingBusy}
                    aria-label={`仍模糊 ${entry.word}`}
                    onClick={() => void handleSubmitRating(entry, 1)}
                  >
                    仍模糊
                  </button>
                </div>

                {isExpanded ? (
                  <div className="vocab-contexts-list">
                    {!contexts ? (
                      entry.sourceSentence ? (
                        <div className="vocab-context-item">
                          <div className="vocab-context-sent">{entry.sourceSentence}</div>
                        </div>
                      ) : (
                        <div className="drawer-item-meta">加载语境历史…</div>
                      )
                    ) : contexts.length === 0 ? (
                      entry.sourceSentence ? (
                        <div className="vocab-context-item">
                          <div className="vocab-context-sent">{entry.sourceSentence}</div>
                        </div>
                      ) : (
                        <div className="drawer-item-meta">暂无历史原句</div>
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
          <button type="button" className="vocab-undo-btn" onClick={cancelPendingDelete}>
            撤销
          </button>
        </div>
      ) : null}
    </div>
  );
}
