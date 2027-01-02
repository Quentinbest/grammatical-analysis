import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import {
  DEFAULT_FLASHCARD_SETTINGS,
  EMPTY_SESSION_STATS,
  type FlashcardEntry,
  type FlashcardQueueSummary,
  type FlashcardReviewItem,
  type FlashcardSettings,
  type ReviewReceipt,
  type ReviewStage,
  type SessionReviewStats,
  type SubmitFlashcardReviewResult,
  applyDemoFlashcardRate,
  buildDemoFlashcardQueue,
  createInitialReviewStage,
  recordSessionRating,
  revealReviewStage,
  setEditingMeaning,
  undoSessionRating,
} from "../../domain/flashcard.ts";
import { type CardTheme, isCardTheme } from "../../domain/types.ts";
import {
  THEME_STORAGE_KEY,
  WINDOW_MATERIAL_STORAGE_KEY,
  type WindowMaterial,
  applyDocumentTheme,
  applyDocumentWindowMaterial,
  isTauriRuntime,
  isWindowMaterial,
  readStoredTheme,
  readStoredWindowMaterial,
  syncNativeWindowMaterial,
  syncNativeWindowTheme,
} from "../../domain/windowAppearance.ts";
import type { FsrsRatingValue } from "../../domain/wordLookup.ts";
import { FlashcardCardStage } from "./FlashcardCardStage.tsx";
import { FlashcardCommandPalette } from "./FlashcardCommandPalette.tsx";
import { FlashcardRatingBar } from "./FlashcardRatingBar.tsx";
import { FsrsTelemetryDrawer } from "./FsrsTelemetryDrawer.tsx";
import "../../styles/tokens.css";
import "./FlashcardReviewWindow.css";

interface UndoEntry {
  readonly receipt: ReviewReceipt;
  readonly rating: FsrsRatingValue;
  readonly item: FlashcardReviewItem;
  readonly index: number;
}

const EMPTY_SUMMARY: FlashcardQueueSummary = {
  dueCount: 0,
  learningCount: 0,
  newAvailableToday: 0,
  newReviewedToday: 0,
  dailyNewLimit: 20,
  totalActive: 0,
  totalSuspended: 0,
};

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

function isInteractiveControl(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    Boolean(target.closest('button, a, [role="button"], [role="menuitem"], summary'))
  );
}

export function FlashcardReviewWindow() {
  const [theme, setTheme] = useState<CardTheme>(readStoredTheme);
  const [windowMaterial, setWindowMaterial] = useState<WindowMaterial>(readStoredWindowMaterial);
  const [settings, setSettings] = useState<FlashcardSettings>(DEFAULT_FLASHCARD_SETTINGS);
  const [summary, setSummary] = useState<FlashcardQueueSummary>(EMPTY_SUMMARY);
  const [queue, setQueue] = useState<readonly FlashcardReviewItem[]>([]);
  const [stage, setStage] = useState<ReviewStage>({ kind: "loading" });
  const [stats, setStats] = useState<SessionReviewStats>(EMPTY_SESSION_STATS);
  const [undoStack, setUndoStack] = useState<readonly UndoEntry[]>([]);
  const [telemetryOpen, setTelemetryOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const statsRef = useRef(stats);
  statsRef.current = stats;
  const stageRef = useRef(stage);
  stageRef.current = stage;
  const undoStackRef = useRef(undoStack);
  undoStackRef.current = undoStack;
  const busyRef = useRef(false);
  const selfMutationCountRef = useRef(0);

  useEffect(() => {
    applyDocumentTheme(theme);
    syncNativeWindowTheme(theme);
  }, [theme]);

  useEffect(() => {
    applyDocumentWindowMaterial(windowMaterial, { persist: false });
    syncNativeWindowMaterial(windowMaterial);
  }, [windowMaterial]);

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === THEME_STORAGE_KEY && isCardTheme(event.newValue)) {
        setTheme(event.newValue);
      } else if (event.key === WINDOW_MATERIAL_STORAGE_KEY && isWindowMaterial(event.newValue)) {
        setWindowMaterial(event.newValue);
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  const loadQueueAndSettings = useCallback(
    async (opts?: { preserveCompleted?: boolean; pruneUndoStack?: boolean }) => {
      setErrorMessage(null);
      if (!isTauriRuntime()) {
        const demo = buildDemoFlashcardQueue();
        setSettings(demo.settings);
        setSummary(demo.summary);
        setQueue(demo.queue);
        setStage(createInitialReviewStage(demo.queue, demo.summary));
        return;
      }
      try {
        const prunePromise =
          opts?.pruneUndoStack && undoStackRef.current.length > 0
            ? invoke<FlashcardEntry[]>("list_all_flashcards", { limit: 0 }).catch(() => null)
            : Promise.resolve(null);
        const [nextSettings, nextSummary, nextQueue, allCards] = await Promise.all([
          invoke<FlashcardSettings>("get_flashcard_settings"),
          invoke<FlashcardQueueSummary>("get_flashcard_queue_summary"),
          invoke<FlashcardReviewItem[]>("list_due_flashcard_queue", { limit: 100 }),
          prunePromise,
        ]);
        if (Array.isArray(allCards)) {
          const existingIds = new Set(allCards.map((c) => c.id));
          setUndoStack((prev) => prev.filter((entry) => existingIds.has(entry.item.card.id)));
        }
        setSettings(nextSettings);
        setSummary(nextSummary);
        setQueue(nextQueue);
        if (nextQueue.length === 0) {
          if (opts?.preserveCompleted && statsRef.current.reviewedCount > 0) {
            setStage({ kind: "completed", stats: statsRef.current, summary: nextSummary });
          } else {
            setStage({ kind: "empty", summary: nextSummary });
          }
        } else {
          setStage((prev) => {
            if (prev.kind === "front" || prev.kind === "revealed") {
              const matched = nextQueue.find((q) => q.card.id === prev.item.card.id);
              if (matched) {
                return prev.kind === "revealed"
                  ? { kind: "revealed", item: matched, editingMeaning: prev.editingMeaning }
                  : { kind: "front", item: matched };
              }
            }
            return { kind: "front", item: nextQueue[0]! };
          });
        }
      } catch (err) {
        setErrorMessage(err instanceof Error ? err.message : String(err));
        setStage({ kind: "empty", summary: EMPTY_SUMMARY });
      }
    },
    [],
  );

  useEffect(() => {
    void loadQueueAndSettings();
  }, [loadQueueAndSettings]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    let unlisten: (() => void) | null = null;

    void listen("flashcards://updated", () => {
      if (!active) return;
      if (selfMutationCountRef.current > 0) {
        selfMutationCountRef.current -= 1;
        return;
      }
      if (stageRef.current.kind === "revealed" && stageRef.current.editingMeaning) {
        return;
      }
      void loadQueueAndSettings({ preserveCompleted: true, pruneUndoStack: true });
    }).then((fn) => {
      if (active) {
        unlisten = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlisten?.();
    };
  }, [loadQueueAndSettings]);

  const currentItem =
    stage.kind === "front" || stage.kind === "revealed" ? stage.item : null;

  const currentIndex = currentItem
    ? queue.findIndex((q) => q.card.id === currentItem.card.id)
    : -1;
  const canPrev = !busy && currentIndex > 0;
  const canNext = !busy && currentIndex >= 0 && currentIndex < queue.length - 1;

  const handleStepCard = useCallback(
    (delta: -1 | 1) => {
      if (busy || currentIndex < 0) return;
      const nextIndex = currentIndex + delta;
      if (nextIndex < 0 || nextIndex >= queue.length) return;
      setStage({ kind: "front", item: queue[nextIndex]! });
    },
    [busy, currentIndex, queue],
  );

  const handleReveal = useCallback(() => {
    setStage((prev) => revealReviewStage(prev));
  }, []);

  const handleRate = useCallback(
    async (rating: FsrsRatingValue) => {
      if (busyRef.current) return;
      const activeStage = stageRef.current;
      if (activeStage.kind !== "revealed") return;
      busyRef.current = true;
      const item = activeStage.item;
      const itemIndex = Math.max(
        0,
        queue.findIndex((q) => q.card.id === item.card.id),
      );

      setBusy(true);
      setErrorMessage(null);
      try {
        const nextStats = recordSessionRating(statsRef.current, rating);
        if (!isTauriRuntime()) {
          const fakeReceipt: ReviewReceipt = {
            cardId: item.card.id,
            logId: Date.now(),
            prevFsrs: item.fsrs,
            prevLearningStep: item.card.learningStep,
          };
          setUndoStack((prev) => [
            ...prev,
            { receipt: fakeReceipt, rating, item, index: itemIndex },
          ]);
          setStats(nextStats);
          const { nextQueue: remaining, nextSummary } = applyDemoFlashcardRate(
            queue,
            summary,
            item,
            rating,
            settings.learningStepsEnabled,
          );
          setQueue(remaining);
          setSummary(nextSummary);
          setStage(
            remaining.length === 0
              ? { kind: "completed", stats: nextStats, summary: nextSummary }
              : { kind: "front", item: remaining[Math.min(itemIndex, remaining.length - 1)]! },
          );
          return;
        }

        selfMutationCountRef.current += 1;
        const result = await invoke<SubmitFlashcardReviewResult>("submit_flashcard_review", {
          id: item.card.id,
          rating,
        });
        setUndoStack((prev) => [
          ...prev,
          { receipt: result.receipt, rating, item, index: itemIndex },
        ]);
        setStats(nextStats);

        const [nextSummary, nextQueue] = await Promise.all([
          invoke<FlashcardQueueSummary>("get_flashcard_queue_summary"),
          invoke<FlashcardReviewItem[]>("list_due_flashcard_queue", { limit: 100 }),
        ]);
        setSummary(nextSummary);
        setQueue(nextQueue);
        if (nextQueue.length === 0) {
          setStage({ kind: "completed", stats: nextStats, summary: nextSummary });
        } else {
          const nextIdx = Math.min(itemIndex, nextQueue.length - 1);
          setStage({ kind: "front", item: nextQueue[nextIdx]! });
        }
      } catch (err) {
        selfMutationCountRef.current = Math.max(0, selfMutationCountRef.current - 1);
        setErrorMessage(err instanceof Error ? err.message : String(err));
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [queue, settings.learningStepsEnabled, summary],
  );

  const handleUndo = useCallback(async () => {
    if (busyRef.current || undoStackRef.current.length === 0) return;
    const last = undoStackRef.current[undoStackRef.current.length - 1]!;
    busyRef.current = true;
    setBusy(true);
    setErrorMessage(null);
    try {
      const nextStats = undoSessionRating(statsRef.current, last.rating);
      if (!isTauriRuntime()) {
        setUndoStack((prev) => prev.slice(0, -1));
        setStats(nextStats);
        const restoredQueue = [...queue];
        const insertAt = Math.min(Math.max(0, last.index), restoredQueue.length);
        restoredQueue.splice(insertAt, 0, last.item);
        setQueue(restoredQueue);
        setSummary((prev) => ({
          ...prev,
          learningCount: restoredQueue.filter((q) => q.card.learningStep !== null).length,
          dueCount: restoredQueue.filter(
            (q) => q.card.learningStep === null && q.fsrs !== null,
          ).length,
          newAvailableToday: restoredQueue.filter(
            (q) => q.card.learningStep === null && q.fsrs === null,
          ).length,
        }));
        setStage({ kind: "front", item: last.item });
        return;
      }

      selfMutationCountRef.current += 1;
      await invoke("undo_flashcard_review", { receipt: last.receipt });
      setUndoStack((prev) => prev.slice(0, -1));
      setStats(nextStats);

      const [nextSummary, nextQueue] = await Promise.all([
        invoke<FlashcardQueueSummary>("get_flashcard_queue_summary"),
        invoke<FlashcardReviewItem[]>("list_due_flashcard_queue", { limit: 100 }),
      ]);
      setSummary(nextSummary);
      setQueue(nextQueue);
      const matched = nextQueue.find((q) => q.card.id === last.item.card.id) ?? nextQueue[0];
      if (matched) {
        setStage({ kind: "front", item: matched });
      } else {
        setStage({ kind: "empty", summary: nextSummary });
      }
    } catch (err) {
      selfMutationCountRef.current = Math.max(0, selfMutationCountRef.current - 1);
      const message = err instanceof Error ? err.message : String(err);
      if (message.includes("no longer exists")) {
        setUndoStack((prev) => prev.filter((entry) => entry.item.card.id !== last.item.card.id));
      } else if (message.includes("receipt is stale")) {
        setUndoStack((prev) => prev.filter((entry) => entry.receipt !== last.receipt));
      }
      setErrorMessage(message);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [queue]);

  const handleSaveMeaning = useCallback(async (cardId: string, nextMeaning: string) => {
    setErrorMessage(null);
    try {
      let updatedCard: FlashcardEntry | null = null;
      if (isTauriRuntime()) {
        selfMutationCountRef.current += 1;
        updatedCard = await invoke<FlashcardEntry>("update_flashcard_content", {
          id: cardId,
          senseMeaning: nextMeaning,
        });
      }
      setQueue((prev) =>
        prev.map((q) =>
          q.card.id === cardId
            ? { ...q, card: updatedCard ?? { ...q.card, senseMeaning: nextMeaning } }
            : q,
        ),
      );
      setStage((prev) => {
        if (prev.kind !== "revealed" || prev.item.card.id !== cardId) {
          return prev;
        }
        return {
          kind: "revealed",
          editingMeaning: false,
          item: {
            ...prev.item,
            card: updatedCard ?? { ...prev.item.card, senseMeaning: nextMeaning },
          },
        };
      });
    } catch (err) {
      selfMutationCountRef.current = Math.max(0, selfMutationCountRef.current - 1);
      setErrorMessage(err instanceof Error ? err.message : String(err));
    }
  }, []);

  const handleSuspendCard = useCallback(async () => {
    if (busyRef.current || !currentItem) return;
    busyRef.current = true;
    setBusy(true);
    setErrorMessage(null);
    try {
      if (!isTauriRuntime()) {
        const itemIndex = Math.max(
          0,
          queue.findIndex((q) => q.card.id === currentItem.card.id),
        );
        const remaining = queue.filter((q) => q.card.id !== currentItem.card.id);
        setQueue(remaining);
        setStage(
          remaining.length > 0
            ? { kind: "front", item: remaining[Math.min(itemIndex, remaining.length - 1)]! }
            : { kind: "empty", summary },
        );
        return;
      }
      selfMutationCountRef.current += 1;
      await invoke<boolean>("set_flashcard_status", {
        id: currentItem.card.id,
        status: "suspended",
      });
      await loadQueueAndSettings({ preserveCompleted: true });
    } catch (err) {
      selfMutationCountRef.current = Math.max(0, selfMutationCountRef.current - 1);
      setErrorMessage(err instanceof Error ? err.message : String(err));
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [currentItem, loadQueueAndSettings, queue, summary]);

  const handleToggleRatingMode = useCallback(async () => {
    const nextSettings: FlashcardSettings = {
      ...settings,
      ratingMode: settings.ratingMode === "4-key" ? "2-key" : "4-key",
    };
    setSettings(nextSettings);
    if (!isTauriRuntime()) return;
    try {
      selfMutationCountRef.current += 1;
      const saved = await invoke<FlashcardSettings>("set_flashcard_settings", {
        settings: nextSettings,
      });
      setSettings(saved);
    } catch (err) {
      selfMutationCountRef.current = Math.max(0, selfMutationCountRef.current - 1);
      setErrorMessage(err instanceof Error ? err.message : String(err));
    }
  }, [settings]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setPaletteOpen((prev) => !prev);
        return;
      }

      if (event.key === "Escape") {
        if (paletteOpen) {
          event.preventDefault();
          setPaletteOpen(false);
          return;
        }
        if (stageRef.current.kind === "revealed" && stageRef.current.editingMeaning) {
          event.preventDefault();
          setStage((prev) => setEditingMeaning(prev, false));
          return;
        }
        return;
      }

      if (paletteOpen || isEditableElement(event.target)) {
        return;
      }

      if (event.metaKey || event.ctrlKey || event.altKey) {
        return;
      }

      const key = event.key.toLowerCase();
      const activeStage = stageRef.current;

      if (key === "i") {
        event.preventDefault();
        setTelemetryOpen((prev) => !prev);
        return;
      }
      if (key === "z" && undoStack.length > 0) {
        event.preventDefault();
        void handleUndo();
        return;
      }
      if (key === "s" && (activeStage.kind === "front" || activeStage.kind === "revealed")) {
        event.preventDefault();
        void handleSuspendCard();
        return;
      }

      if (activeStage.kind === "front" || activeStage.kind === "revealed") {
        if (event.key === "ArrowLeft" || event.key === "[") {
          event.preventDefault();
          handleStepCard(-1);
          return;
        }
        if (event.key === "ArrowRight" || event.key === "]") {
          event.preventDefault();
          handleStepCard(1);
          return;
        }
      }

      if (activeStage.kind === "front" && (event.key === " " || event.key === "Enter")) {
        if (isInteractiveControl(event.target)) {
          return;
        }
        event.preventDefault();
        handleReveal();
        return;
      }

      if (activeStage.kind === "revealed") {
        if (key === "e") {
          event.preventDefault();
          setStage((prev) => setEditingMeaning(prev, true));
          return;
        }
        if (settings.ratingMode === "2-key") {
          if (event.key === "1") {
            event.preventDefault();
            void handleRate(1);
          } else if (event.key === "2") {
            event.preventDefault();
            void handleRate(3);
          }
        } else if (
          event.key === "1" ||
          event.key === "2" ||
          event.key === "3" ||
          event.key === "4"
        ) {
          event.preventDefault();
          void handleRate(Number(event.key) as FsrsRatingValue);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    handleRate,
    handleReveal,
    handleStepCard,
    handleSuspendCard,
    handleUndo,
    paletteOpen,
    settings.ratingMode,
    undoStack.length,
  ]);

  const totalSessionCards = stats.reviewedCount + queue.length;
  const progressPercent =
    totalSessionCards > 0
      ? Math.min(100, Math.round((stats.reviewedCount / totalSessionCards) * 100))
      : stage.kind === "completed"
        ? 100
        : 0;

  return (
    <div className="fc-shell" data-card-theme={theme}>
      <header
        className="fc-titlebar"
        data-tauri-drag-region
        aria-label={UI_COPY.a11y.flashcardReviewToolbar}
      >
        <div
          className="fc-queue-pills"
          aria-label={UI_COPY.a11y.flashcardQueueCounts}
          data-tauri-drag-region
        >
          <span className="fc-q-pill tone-new">新 {summary.newAvailableToday}</span>
          <span className="fc-q-pill tone-learning">学 {summary.learningCount}</span>
          <span className="fc-q-pill tone-review">复 {summary.dueCount}</span>
          <span className="fc-daily-cap" title="今日已学新卡 / 每日新卡上限">
            今日新卡 {summary.newReviewedToday} / {summary.dailyNewLimit}
          </span>
        </div>

        <div className="fc-toolbar-actions">
          {currentIndex >= 0 && queue.length > 1 ? (
            <div className="fc-nav-group">
              <button
                type="button"
                className="fc-tool-btn"
                aria-label={UI_COPY.a11y.prevFlashcard}
                title="前一个词汇 (← 或 [)"
                disabled={!canPrev}
                onClick={() => handleStepCard(-1)}
              >
                ←
              </button>
              <span className="fc-nav-counter">
                {currentIndex + 1} / {queue.length}
              </span>
              <button
                type="button"
                className="fc-tool-btn"
                aria-label={UI_COPY.a11y.nextFlashcard}
                title="下一个词汇 (→ 或 ])"
                disabled={!canNext}
                onClick={() => handleStepCard(1)}
              >
                →
              </button>
            </div>
          ) : null}
          <button
            type="button"
            className={`fc-tool-btn${telemetryOpen ? " is-active" : ""}`}
            aria-pressed={telemetryOpen}
            aria-label={UI_COPY.a11y.toggleFsrsTelemetry}
            disabled={!currentItem}
            onClick={() => setTelemetryOpen((prev) => !prev)}
          >
            记忆状态 <kbd className="fc-kbd">I</kbd>
          </button>
          <button
            type="button"
            className="fc-tool-btn"
            aria-label={UI_COPY.a11y.undoLastReview}
            disabled={busy || undoStack.length === 0}
            onClick={() => void handleUndo()}
          >
            撤销 <kbd className="fc-kbd">Z</kbd>
          </button>
          <button
            type="button"
            className="fc-tool-btn"
            aria-label={UI_COPY.a11y.openCommandPalette}
            onClick={() => setPaletteOpen(true)}
          >
            ⌘K
          </button>
        </div>
      </header>

      <div
        className="fc-progress-track"
        role="progressbar"
        aria-label={UI_COPY.a11y.flashcardProgress}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={progressPercent}
      >
        <div className="fc-progress-fill" style={{ width: `${progressPercent}%` }} />
      </div>

      <main className="fc-stage">
        {errorMessage ? (
          <div className="fc-error-banner" role="alert">
            <span>{errorMessage}</span>
            <button type="button" className="fc-ghost-btn" onClick={() => setErrorMessage(null)}>
              关闭
            </button>
          </div>
        ) : null}

        {stage.kind === "loading" ? (
          <div className="fc-empty-card">正在加载复习队列…</div>
        ) : stage.kind === "empty" ? (
          <section className="fc-empty-card">
            <h2 className="fc-empty-title">当前没有到期的义项闪卡</h2>
            <p className="fc-empty-desc">
              在划词浮窗或词库页点击「加入闪卡」，将语境原句与固定释义沉淀为 FSRS-6 义项卡。
            </p>
            <div className="fc-empty-stats">
              <span>在学卡片 {stage.summary.totalActive}</span>
              <span>已暂停 {stage.summary.totalSuspended}</span>
              <span>
                今日新卡 {stage.summary.newReviewedToday} / {stage.summary.dailyNewLimit}
              </span>
            </div>
            <button
              type="button"
              className="fc-primary-sm-btn"
              onClick={() => void loadQueueAndSettings()}
            >
              重新检查队列
            </button>
          </section>
        ) : stage.kind === "completed" ? (
          <section className="fc-empty-card">
            <h2 className="fc-empty-title">本轮复习已完成</h2>
            <p className="fc-empty-desc">
              共复习 {stage.stats.reviewedCount} 张义项卡（良好 {stage.stats.goodCount} · 简单{" "}
              {stage.stats.easyCount} · 困难 {stage.stats.hardCount} · 忘记 {stage.stats.againCount}
              ）。
            </p>
            <div className="fc-empty-stats">
              <span>
                今日新卡 {stage.summary.newReviewedToday} / {stage.summary.dailyNewLimit}
              </span>
              <span>在学卡片 {stage.summary.totalActive}</span>
            </div>
            <div className="fc-complete-actions">
              {undoStack.length > 0 ? (
                <button
                  type="button"
                  className="fc-tool-btn"
                  onClick={() => void handleUndo()}
                >
                  撤销最后一张 (Z)
                </button>
              ) : null}
              <button
                type="button"
                className="fc-primary-sm-btn"
                onClick={() => void loadQueueAndSettings()}
              >
                刷新队列
              </button>
            </div>
          </section>
        ) : (
          <div className="fc-card-column">
            <FlashcardCardStage
              item={stage.item}
              revealed={stage.kind === "revealed"}
              editingMeaning={stage.kind === "revealed" && stage.editingMeaning}
              busy={busy}
              onReveal={handleReveal}
              onStartEditMeaning={() => setStage((prev) => setEditingMeaning(prev, true))}
              onCancelEditMeaning={() => setStage((prev) => setEditingMeaning(prev, false))}
              onSaveMeaning={handleSaveMeaning}
            />

            {telemetryOpen ? (
              <FsrsTelemetryDrawer
                item={stage.item}
                desiredRetention={settings.desiredRetention}
              />
            ) : null}

            {stage.kind === "revealed" ? (
              <FlashcardRatingBar
                ratingMode={settings.ratingMode}
                intervals={stage.item.intervals}
                busy={busy}
                onRate={(r) => void handleRate(r)}
              />
            ) : null}
          </div>
        )}
      </main>

      <FlashcardCommandPalette
        isOpen={paletteOpen}
        ratingMode={settings.ratingMode}
        telemetryOpen={telemetryOpen}
        canEditMeaning={stage.kind === "revealed"}
        canSuspend={Boolean(currentItem)}
        canUndo={undoStack.length > 0}
        canPrev={canPrev}
        canNext={canNext}
        onClose={() => setPaletteOpen(false)}
        onToggleTelemetry={() => setTelemetryOpen((prev) => !prev)}
        onEditMeaning={() => setStage((prev) => setEditingMeaning(prev, true))}
        onToggleRatingMode={() => void handleToggleRatingMode()}
        onSuspendCard={() => void handleSuspendCard()}
        onUndo={() => void handleUndo()}
        onPrevCard={() => handleStepCard(-1)}
        onNextCard={() => handleStepCard(1)}
      />
    </div>
  );
}
