import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import type {
  BulkCreateFlashcardsResult,
  QuickCreateFlashcardInput,
  QuickCreateFlashcardResult,
} from "../../domain/flashcard.ts";
import { handleRovingKeyDown } from "../../domain/rovingFocus.ts";
import type { ProviderConfig, ProviderId } from "../../domain/types.ts";
import { isTauriRuntime } from "../../domain/windowAppearance.ts";
import type {
  DueReviewWord,
  WordLookupContextEntry,
  WordLookupEntry,
  WordLookupWithContexts,
} from "../../domain/wordLookup.ts";
import {
  type VocabStoryTransport,
  useVocabStoryReview,
} from "../../hooks/useVocabStoryReview.ts";
import type { AnkiSyncScope } from "../../hooks/useAnkiQuickSync.ts";
import { AnkiSyncButton } from "../AnkiSyncButton.tsx";
import { FlashcardBulkImportSheet } from "../FlashcardCreateSheet/index.ts";
import { WordEncounterTimeline } from "../WordEncounterTimeline/WordEncounterTimeline.tsx";
import {
  type AnkiConnectConfig,
  AnkiSettingsPanel,
  exportEntriesToFileAndClipboard,
} from "./AnkiSettingsPanel.tsx";
import { FlashcardSettingsPanel } from "./FlashcardSettingsPanel.tsx";
import {
  VocabStoryPanel,
  buildStoryWordInputs,
  resolveAndScrollStoryWord,
} from "./VocabStoryPanel.tsx";

export type { AnkiConnectConfig };
export type VocabFilterMode = "all" | "due" | "blindspot" | "weekly";

const BLINDSPOT_MIN_COUNT = 3;
const WEEKLY_WINDOW_MS = 7 * 86_400_000;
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

interface PendingVocabDelete {
  readonly entryId: string;
  readonly word: string;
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
  const [dueReviewWords, setDueReviewWords] = useState<readonly DueReviewWord[]>([]);
  const [quickAddStatus, setQuickAddStatus] = useState<
    Readonly<Record<string, "saving" | "saved" | "generated" | "existed">>
  >({});
  const [bulkAdding, setBulkAdding] = useState(false);
  const [bulkImportOpen, setBulkImportOpen] = useState(false);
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

  useEffect(() => () => flushPendingDelete(), [flushPendingDelete]);

  const storyReview = useVocabStoryReview({ transport: storyTransport });
  const storyProviderId = selectedProviderId ?? providers[0]?.id ?? null;

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    void invoke<DueReviewWord[]>("list_due_review_words", { limit: 100 })
      .then((rows) => {
        if (active && Array.isArray(rows)) setDueReviewWords(rows);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [wordLookups]);

  const dueWordSet = useMemo(
    () => new Set(dueReviewWords.map((r) => r.wordLower)),
    [dueReviewWords],
  );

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
    if (filterMode === "due") {
      const dueFromBackend = dueReviewWords.filter((item) => dueWordSet.has(item.wordLower));
      const seen = new Set(dueFromBackend.map((item) => item.wordLower));
      const extraDue = wordLookups.filter(
        (item) => dueWordSet.has(item.wordLower) && !seen.has(item.wordLower),
      );
      return [...dueFromBackend, ...extraDue];
    }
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
  }, [filterMode, wordLookups, dueReviewWords, dueWordSet, backendBlindspots, backendWeekly]);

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

  const ankiSyncScope = useMemo<AnkiSyncScope>(() => {
    if (needle.length > 0) {
      return { kind: "words", words: filtered.map((item) => item.wordLower) };
    }
    if (filterMode === "due") return { kind: "due" };
    if (filterMode === "blindspot") {
      return { kind: "blindspot", minCount: BLINDSPOT_MIN_COUNT };
    }
    if (filterMode === "weekly") {
      return { kind: "words", words: filtered.map((item) => item.wordLower) };
    }
    return { kind: "all" };
  }, [filterMode, needle, filtered]);

  const handleGenerateStory = () => {
    setReviewError(null);
    const words = buildStoryWordInputs(filtered, dueWordSet);
    if (words.length > 0) void storyReview.start({ words, providerId: storyProviderId });
  };

  const handleClickStoryWord = (highlightText: string) => {
    const match = resolveAndScrollStoryWord(highlightText, filtered, wordLookups);
    if (!match) return;
    setFocusedWordLower(match.wordLower);
    setExpandedWord(match.wordLower);
    void loadContextsForWord(match.wordLower);
  };

  const handleOpenFlashcardReview = () => {
    setReviewError(null);
    if (!isTauriRuntime()) return;
    void invoke("open_flashcard_review_window").catch((err) => {
      setReviewError(err instanceof Error ? err.message : String(err));
    });
  };

  const handleQuickAddRowFlashcard = async (entry: WordLookupEntry) => {
    const existingStatus = quickAddStatus[entry.wordLower];
    if (
      existingStatus === "saving" ||
      existingStatus === "saved" ||
      existingStatus === "generated" ||
      existingStatus === "existed"
    ) {
      return;
    }
    setReviewError(null);
    setExportError(null);
    setQuickAddStatus((prev) => ({ ...prev, [entry.wordLower]: "saving" }));
    const input: QuickCreateFlashcardInput = {
      word: entry.word,
      lemma: entry.lemma,
      sourceSentence: entry.sourceSentence ?? "",
      senseMeaning: entry.contextNote,
      sourceApp: entry.sourceApp,
    };
    try {
      const res: QuickCreateFlashcardResult = isTauriRuntime()
        ? await invoke<QuickCreateFlashcardResult>("quick_create_flashcard", { input })
        : {
            card: {
              id: `local-fc-${Date.now()}`,
              word: entry.word,
              wordLower: entry.wordLower,
              lemma: entry.lemma,
              pos: "",
              phonetic: "",
              sourceSentence: entry.sourceSentence || `Example with ${entry.word}.`,
              contextHash: "local",
              senseMeaning: entry.contextNote || entry.word,
              dictGloss: "",
              sourceApp: entry.sourceApp,
              status: "active",
              learningStep: null,
              createdAt: Date.now(),
              updatedAt: Date.now(),
            },
            generatedExample: !(entry.sourceSentence ?? "").trim(),
          };
      setQuickAddStatus((prev) => ({
        ...prev,
        [entry.wordLower]: res.alreadyExisted
          ? "existed"
          : res.generatedExample
            ? "generated"
            : "saved",
      }));
      setExportStatus(
        res.alreadyExisted
          ? `「${entry.word}」已在闪卡中`
          : res.generatedExample
            ? `已加入「${entry.word}」到闪卡（已自动生成示例句）`
            : `已加入「${entry.word}」到闪卡`,
      );
    } catch (err) {
      setQuickAddStatus((prev) => {
        const next = { ...prev };
        delete next[entry.wordLower];
        return next;
      });
      setReviewError(err instanceof Error ? err.message : String(err));
    }
  };

  const formatBulkImportSummary = (res: BulkCreateFlashcardsResult): string =>
    `已导入 ${res.createdCount} 张闪卡（自动生成 ${res.generatedExamplesCount} 条例句，跳过 ${res.skippedCount} 张重复）`;

  const handleBulkAddFilteredToFlashcards = async () => {
    if (filtered.length === 0 || bulkAdding) return;
    setReviewError(null);
    setExportError(null);
    setBulkAdding(true);
    const items: QuickCreateFlashcardInput[] = filtered.map((entry) => ({
      word: entry.word,
      lemma: entry.lemma,
      sourceSentence: entry.sourceSentence ?? "",
      senseMeaning: entry.contextNote,
      sourceApp: entry.sourceApp,
    }));
    try {
      let res: BulkCreateFlashcardsResult;
      if (isTauriRuntime()) {
        const CHUNK_SIZE = 200;
        const totals = {
          createdCount: 0,
          skippedCount: 0,
          generatedExamplesCount: 0,
          failedCount: 0,
        };
        for (let offset = 0; offset < items.length; offset += CHUNK_SIZE) {
          const chunk = items.slice(offset, offset + CHUNK_SIZE);
          const part = await invoke<BulkCreateFlashcardsResult>("bulk_create_flashcards", {
            items: chunk,
            generateMissingExamples: true,
          });
          totals.createdCount += part.createdCount;
          totals.skippedCount += part.skippedCount;
          totals.generatedExamplesCount += part.generatedExamplesCount;
          totals.failedCount += part.failedCount;
        }
        res = totals;
      } else {
        res = {
          createdCount: items.length,
          skippedCount: 0,
          generatedExamplesCount: items.filter((item) => !(item.sourceSentence ?? "").trim())
            .length,
          failedCount: 0,
        };
      }
      setExportStatus(formatBulkImportSummary(res));
    } catch (err) {
      setReviewError(err instanceof Error ? err.message : String(err));
    } finally {
      setBulkAdding(false);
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
          type="button" role="tab" aria-selected={filterMode === "due"}
          className={`vocab-filter-pill${filterMode === "due" ? " active" : ""}`}
          data-vocab-filter="due" onClick={() => setFilterMode("due")}
        >
          待复习 ({dueWordSet.size})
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
          <button
            type="button"
            className="app-btn primary"
            onClick={handleOpenFlashcardReview}
          >
            打开闪卡复习
          </button>
          <button
            type="button"
            className="app-btn"
            disabled={filtered.length === 0 || bulkAdding}
            aria-label={UI_COPY.a11y.bulkAddVocabToFlashcard}
            onClick={() => void handleBulkAddFilteredToFlashcards()}
          >
            {bulkAdding ? "批量加入中..." : "批量加入闪卡"}
          </button>
          <button
            type="button"
            className="app-btn"
            aria-expanded={bulkImportOpen}
            aria-label={UI_COPY.a11y.toggleBulkFlashcardImport}
            onClick={() => setBulkImportOpen((prev) => !prev)}
          >
            批量导入文本
          </button>
          {storyReview.state.kind === "streaming" ? (
            <button type="button" className="app-btn" onClick={() => void storyReview.cancel()}>
              取消生成
            </button>
          ) : (
            <button type="button" className="app-btn" disabled={filtered.length === 0} onClick={handleGenerateStory}>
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

      {bulkImportOpen ? (
        <FlashcardBulkImportSheet
          onImported={(res) => setExportStatus(formatBulkImportSummary(res))}
          onClose={() => setBulkImportOpen(false)}
        />
      ) : null}

      <FlashcardSettingsPanel onError={setReviewError} />

      <AnkiSettingsPanel
        hasWords={filtered.length > 0}
        syncScope={ankiSyncScope}
        onReviewError={setReviewError}
      />

      <VocabStoryPanel
        state={storyReview.state}
        onCancel={() => void storyReview.cancel()}
        onReset={storyReview.reset}
        onClickWord={handleClickStoryWord}
      />

      {exportStatus ? <div className="drawer-status">{exportStatus}</div> : null}
      {exportError ? <div className="drawer-error">{exportError}</div> : null}
      {reviewError ? <div className="drawer-error">{reviewError}</div> : null}

      <div className="drawer-list">
        {filtered.length === 0 ? (
          <div className="empty-state">
            {filterMode === "due"
              ? "当前暂无待复习生词。"
              : filterMode === "blindspot"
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
            const isDue = dueWordSet.has(entry.wordLower);
            const rowAddState = quickAddStatus[entry.wordLower];
            const isRowBusy = rowAddState === "saving";
            const isRowSaved =
              rowAddState === "saved" || rowAddState === "generated" || rowAddState === "existed";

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
                        {isDue ? <span className="vocab-due-badge">待复习</span> : null}
                        <span className="vocab-count-pill">×{entry.lookupCount}</span>
                      </span>
                    </span>
                    {entry.contextNote ? <span className="vocab-item-note">{entry.contextNote}</span> : null}
                    <span className="drawer-item-meta">
                      {entry.sourceApp ? `${entry.sourceApp} · ` : ""}
                      {formatTimestamp(entry.lastLookedUpAt)}
                    </span>
                  </button>
                  <button
                    type="button"
                    className={`vocab-flashcard-btn${isRowSaved ? " is-active" : ""}`}
                    disabled={isRowBusy || isRowSaved}
                    aria-label={UI_COPY.a11y.addWordToFlashcard(entry.word)}
                    title={rowAddState === "existed" ? "该词汇已在闪卡中" : "一键保存为 FSRS-6 义项闪卡"}
                    onClick={() => void handleQuickAddRowFlashcard(entry)}
                  >
                    {isRowBusy
                      ? "加入中..."
                      : rowAddState === "existed"
                        ? "已在闪卡中"
                        : isRowSaved
                          ? "已加入 ✓"
                          : "加入闪卡"}
                  </button>
                  <AnkiSyncButton
                    word={entry.word}
                    scopeKey={`${entry.wordLower}:${entry.lookupCount}`}
                    compact
                  />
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

                {isExpanded ? (
                  <WordEncounterTimeline
                    word={entry.word}
                    lookupCount={entry.lookupCount}
                    scopeKey={`${entry.wordLower}:${entry.lookupCount}`}
                    expanded={isExpanded}
                    hideToggle
                    skipAutoFetch
                    initialContexts={contexts}
                    fallbackSentence={entry.sourceSentence}
                    dismissPopoverOnHandoff={false}
                    formatTimestamp={formatTimestamp}
                  />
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
