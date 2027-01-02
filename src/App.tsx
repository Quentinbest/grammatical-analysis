import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { AppFooterBar } from "./components/AppFooterBar.tsx";
import { AppTopbar } from "./components/AppTopbar.tsx";
import { GrammarStage } from "./components/GrammarStage.tsx";
import { type HistoryEntry, SettingsDrawer } from "./components/SettingsDrawer/index.ts";
import { WordLookupCard } from "./components/WordLookupCard/index.ts";
import { UI_COPY } from "./domain/copy.ts";
import { type FlashcardQueueSummary, getTotalDueCount } from "./domain/flashcard.ts";
import type { CardTheme } from "./domain/types.ts";
import {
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
} from "./domain/windowAppearance.ts";
import type { SelectionMode, WordLookupEntry } from "./domain/wordLookup.ts";
import { useAnalysisStream } from "./hooks/useAnalysisStream.ts";
import { OnboardingBanner } from "./components/OnboardingBanner.tsx";
import { speakOffline } from "./domain/tts.ts";
import { useAppDataSync } from "./hooks/useAppDataSync.ts";
import { useExtraDictTabs } from "./hooks/useExtraDictTabs.tsx";
import { useHeuristicGlossMode } from "./hooks/useHeuristicGlossMode.ts";
import { useMdxDragDrop } from "./hooks/useMdxDragDrop.ts";
import { type SelectionErrorEvent, useSelectionEvents } from "./hooks/useSelectionEvents.ts";
import { useWindowShortcuts } from "./hooks/useWindowShortcuts.ts";
import { useWordLookup } from "./hooks/useWordLookup.ts";
import "./styles/tokens.css";

function speakText(text: string): void {
  speakOffline(text);
}

export function App() {
  const [theme, setTheme] = useState<CardTheme>(readStoredTheme);
  const [windowMaterial, setWindowMaterial] = useState<WindowMaterial>(readStoredWindowMaterial);
  const [activeView, setActiveView] = useState<SelectionMode>("grammar");
  const [sentence, setSentence] = useState("");
  const [wordQuery, setWordQuery] = useState("");
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [captureError, setCaptureError] = useState<SelectionErrorEvent | null>(null);
  const [lastFailingSentence, setLastFailingSentence] = useState<string | null>(null);
  const [flashcardDueCount, setFlashcardDueCount] = useState(0);
  const topbarInputRef = useRef<HTMLInputElement>(null);

  const { isDragOver, globalImportProgress } = useMdxDragDrop();
  const { enabled: heuristicGlossMode } = useHeuristicGlossMode();
  const data = useAppDataSync({ onHistoryLoadError: setCaptureError });

  const { state, start, cancel, loadSnapshot } = useAnalysisStream({
    onCompleted: data.handleAnalysisCompleted,
  });

  useEffect(() => {
    if (state.kind === "error" || state.kind === "fallback") {
      const failing = state.sourceText.trim();
      if (failing) {
        setLastFailingSentence(failing);
        try {
          window.localStorage.setItem("ga_last_failing_sentence", failing);
        } catch {
          // Ignore restricted storage.
        }
      }
    }
  }, [state]);

  const wordLookup = useWordLookup({
    onLookupRecorded: () => {
      void data.refreshWordLookups();
    },
  });

  const activeWord = wordLookup.state.kind === "active" ? wordLookup.state.word : null;
  const extraDicts = useExtraDictTabs({
    word: activeWord,
    theme,
    onNavigateWord: (nextWord) => {
      setWordQuery(nextWord);
      void wordLookup.start({
        word: nextWord,
        contextSentence: null,
        sourceApp: null,
        providerId: data.selectedProviderId,
      });
    },
  });

  const { handleAnalyzeClipboard } = useSelectionEvents({
    selectedProviderId: data.selectedProviderId,
    selectedActionId: data.selectedActionId,
    providersCount: data.providers.length,
    onCaptureError: setCaptureError,
    onChangeView: setActiveView,
    onSetSentence: setSentence,
    onSetWordQuery: setWordQuery,
    startAnalysis: start,
    loadAnalysisSnapshot: loadSnapshot,
    startWordLookup: wordLookup.start,
    loadWordHistoryEntry: wordLookup.loadHistoryEntry,
  });

  useEffect(() => {
    applyDocumentTheme(theme, { persist: true });
    syncNativeWindowTheme(theme);
  }, [theme]);

  useEffect(() => {
    applyDocumentWindowMaterial(windowMaterial, { persist: true });
    syncNativeWindowMaterial(windowMaterial);
  }, [windowMaterial]);

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === WINDOW_MATERIAL_STORAGE_KEY && isWindowMaterial(event.newValue)) {
        setWindowMaterial(event.newValue);
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && drawerOpen) {
        setDrawerOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [drawerOpen]);

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    setCaptureError(null);
    if (activeView === "word") {
      if (wordQuery.trim().length === 0) {
        return;
      }
      void wordLookup.start({ word: wordQuery, providerId: data.selectedProviderId });
      return;
    }
    if (!data.selectedProviderId || !data.selectedActionId || sentence.trim().length === 0) {
      return;
    }
    void start({
      sourceText: sentence,
      providerId: data.selectedProviderId,
      actionId: data.selectedActionId,
    });
  };

  const handleSelectHistory = (entry: HistoryEntry) => {
    setActiveView("grammar");
    setSentence(entry.sourceText);
    if (data.providers.some((p) => p.id === entry.providerId)) {
      data.setSelectedProviderId(entry.providerId);
    }
    if (data.actions.some((a) => a.id === entry.actionId)) {
      data.setSelectedActionId(entry.actionId);
    }
    loadSnapshot({
      sourceText: entry.sourceText,
      rawJson: entry.rawJson,
      latencyMs: entry.latencyMs,
      actionId: entry.actionId,
    });
  };

  const handleSelectWordLookup = (entry: WordLookupEntry) => {
    setActiveView("word");
    setWordQuery(entry.word);
    void wordLookup.loadHistoryEntry(entry);
  };

  const handleAnalyzeContextSentence = (ctxSentence: string) => {
    setActiveView("grammar");
    setSentence(ctxSentence);
    if (data.selectedProviderId && data.selectedActionId) {
      void start({
        sourceText: ctxSentence,
        providerId: data.selectedProviderId,
        actionId: data.selectedActionId,
      });
    }
  };

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    let unlisten: (() => void) | null = null;

    const refreshDueCount = () => {
      void invoke<FlashcardQueueSummary>("get_flashcard_queue_summary")
        .then((summary) => {
          if (active && summary) {
            setFlashcardDueCount(getTotalDueCount(summary));
          }
        })
        .catch(() => {});
    };

    refreshDueCount();
    void listen("flashcards://updated", () => {
      if (active) refreshDueCount();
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
  }, []);

  const handleOpenFlashcardReview = () => {
    if (isTauriRuntime()) {
      void invoke("open_flashcard_review_window").catch(() => {});
    } else if (typeof window !== "undefined") {
      window.open(`${window.location.pathname}?view=flashcard-review`, "_blank");
    }
  };

  const handleOpenSettings = () => {
    let hasTauriWindow = false;
    if (isTauriRuntime()) {
      try {
        hasTauriWindow = getCurrentWindow() !== null;
      } catch {
        hasTauriWindow = false;
      }
    }
    if (hasTauriWindow) {
      void invoke("open_settings_window").catch(() => setDrawerOpen(true));
    } else {
      setDrawerOpen(true);
    }
  };

  useWindowShortcuts({
    onOpenSettings: handleOpenSettings,
    onSelectGrammarMode: () => setActiveView("grammar"),
    onSelectWordMode: () => setActiveView("word"),
    onFocusInput: () => topbarInputRef.current?.focus(),
  });

  const isWordStreaming =
    wordLookup.state.kind === "active" && wordLookup.state.llm.kind === "streaming";

  return (
    <div className="app-shell" data-card-theme={theme}>
      <AppTopbar
        activeView={activeView}
        onChangeView={setActiveView}
        inputRef={topbarInputRef}
        sentence={sentence}
        onChangeSentence={setSentence}
        wordQuery={wordQuery}
        onChangeWordQuery={setWordQuery}
        isWordStreaming={isWordStreaming}
        isGrammarStreaming={state.kind === "streaming"}
        canAnalyzeGrammar={
          Boolean(data.selectedProviderId && data.selectedActionId) && sentence.trim().length > 0
        }
        onSubmit={handleSubmit}
        onCancelWord={() => void wordLookup.cancel()}
        onCancelGrammar={() => void cancel()}
        flashcardDueCount={flashcardDueCount}
        onOpenFlashcardReview={handleOpenFlashcardReview}
      />

      <main className="app-stage">
        {captureError ? (
          <div className="capture-error-banner" role="alert">
            <div className="capture-error-body">
              <div>
                <strong>[{captureError.hotkey}]</strong> {captureError.message}
              </div>
              {captureError.code === "provider-not-configured" ? (
                <div className="capture-error-hint">
                  请先点击右侧「打开设置」配置模型与 API Key（或启用本地 Ollama），随后点击上方「分析」即可开始。
                </div>
              ) : (
                <div className="capture-error-hint">
                  macOS 权限路径：<code>系统设置 → 隐私与安全性 → 辅助功能</code>（授权后可使用鼠标划词浮窗或{" "}
                  <kbd>Alt+E</kbd> / <kbd>Cmd+Shift+E</kbd> 取词，也可直接分析剪贴板）。
                </div>
              )}
            </div>
            <div className="capture-error-actions">
              {captureError.code === "provider-not-configured" ? (
                <button
                  type="button"
                  className="app-btn primary"
                  onClick={handleOpenSettings}
                >
                  打开设置
                </button>
              ) : (
                <button
                  type="button"
                  className="app-btn primary"
                  onClick={() => void handleAnalyzeClipboard()}
                >
                  分析当前剪贴板
                </button>
              )}
              <button
                type="button"
                className="app-btn"
                onClick={() => setCaptureError(null)}
              >
                关闭
              </button>
            </div>
          </div>
        ) : null}

        <OnboardingBanner onOpenSettings={handleOpenSettings} />

        {activeView === "word" ? (
          wordLookup.state.kind === "idle" ? (
            <section className="stage-panel empty-state">
              <p>
                在任意应用中划选英文单词或短语并点击 <strong>{UI_COPY.pillWord}</strong>，或在上方输入单词查询离线释义与语境精讲。
              </p>
            </section>
          ) : (
            <WordLookupCard
              key={wordLookup.state.requestId}
              state={wordLookup.state}
              dictStatus={wordLookup.dictStatus}
              heuristicGlossMode={heuristicGlossMode}
              providerId={data.selectedProviderId}
              onSpeak={speakText}
              onRetryLlm={() => {
                if (wordLookup.state.kind === "active") {
                  void wordLookup.start({
                    word: wordLookup.state.word,
                    contextSentence: wordLookup.state.contextSentence,
                    sourceApp: wordLookup.state.sourceApp,
                    providerId: data.selectedProviderId,
                    forceRefresh: true,
                  });
                }
              }}
              onDownloadDict={() => void wordLookup.downloadDictionary()}
              onEscalate={() =>
                void wordLookup.escalate({ mainProviderId: data.selectedProviderId })
              }
              onCancelEscalation={() => void wordLookup.cancelEscalation()}
              onAnalyzeContextSentence={handleAnalyzeContextSentence}
              onSubmitManualContext={(manualSentence) => {
                if (wordLookup.state.kind === "active") {
                  void wordLookup.start({
                    word: wordLookup.state.word,
                    contextSentence: manualSentence,
                    sourceApp: wordLookup.state.sourceApp,
                    providerId: data.selectedProviderId,
                  });
                }
              }}
              extraDictTabs={extraDicts.extraDictTabs}
              activeDictTabId={extraDicts.activeTabId}
              onSelectDictTab={extraDicts.handleSelectTab}
              renderExtraDictTab={extraDicts.renderExtraDictTab}
            />
          )
        ) : (
          <GrammarStage
            state={state}
            actions={data.actions}
            activeAction={data.activeAction}
            theme={theme}
            providerId={data.selectedProviderId}
            onAnalyzeClipboard={() => void handleAnalyzeClipboard()}
            onRetry={(sourceText) => {
              if (data.selectedProviderId && data.selectedActionId) {
                void start({
                  sourceText,
                  providerId: data.selectedProviderId,
                  actionId: data.selectedActionId,
                });
              }
            }}
            onSpeak={speakText}
            onOpenSettings={handleOpenSettings}
          />
        )}
      </main>

      <AppFooterBar
        activeView={activeView}
        providers={data.providers}
        selectedProviderId={data.selectedProviderId}
        configuredKeyRefs={data.configuredKeyRefs}
        onSelectProvider={data.setSelectedProviderId}
        actions={data.actions}
        selectedActionId={data.selectedActionId}
        onSelectAction={data.setSelectedActionId}
        dictStatus={wordLookup.dictStatus}
        onDownloadDict={() => void wordLookup.downloadDictionary()}
        theme={theme}
        onSelectTheme={setTheme}
        onOpenSettings={handleOpenSettings}
      />

      {isDragOver && !drawerOpen ? (
        <div className="app-drop-overlay" aria-live="polite">
          <div className="app-drop-overlay-card">松手即可安装 MDict 词典 (.mdx / .mdd)</div>
        </div>
      ) : null}

      {globalImportProgress && !drawerOpen ? (
        <div
          className="mdx-import-progress app-import-toast"
          role="progressbar"
          aria-label={UI_COPY.a11y.mdictImportProgress}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={globalImportProgress.percent}
        >
          <div className="mdx-progress-header">
            <span>{globalImportProgress.message}</span>
            <span className="mdx-progress-meta">
              {globalImportProgress.stage === "error" ? "失败" : `${globalImportProgress.percent}%`}
            </span>
          </div>
          {globalImportProgress.stage !== "error" ? (
            <div className="mdx-progress-track">
              <div
                className="mdx-progress-fill"
                style={{ width: `${Math.min(100, Math.max(0, globalImportProgress.percent))}%` }}
              />
            </div>
          ) : null}
        </div>
      ) : null}

      <SettingsDrawer
        isOpen={drawerOpen}
        theme={theme}
        windowMaterial={windowMaterial}
        onChangeWindowMaterial={setWindowMaterial}
        providers={data.providers}
        selectedProviderId={data.selectedProviderId}
        configuredKeyRefs={data.configuredKeyRefs}
        actions={data.actions}
        history={data.history}
        wordLookups={data.wordLookups}
        isDragOver={isDragOver}
        lastFailingSentence={lastFailingSentence}
        onClose={() => setDrawerOpen(false)}
        onSaveProvider={data.handleSaveProvider}
        onSaveAction={data.handleSaveAction}
        onSelectHistory={handleSelectHistory}
        onRefreshHistory={data.refreshHistory}
        onSelectWordLookup={handleSelectWordLookup}
        onRefreshWordLookups={data.refreshWordLookups}
        onDeleteWordLookup={data.handleDeleteWordLookup}
      />
    </div>
  );
}
