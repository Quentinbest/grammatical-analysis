import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { type Window, getCurrentWindow } from "@tauri-apps/api/window";
import { type FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CustomTemplateSandbox } from "./components/CustomTemplateSandbox/index.ts";
import { ModelPicker } from "./components/ModelPicker/index.ts";
import { type HistoryEntry, SettingsDrawer } from "./components/SettingsDrawer/index.ts";
import type { MdxImportProgress } from "./components/SettingsDrawer/WordSettingsTab.tsx";
import { ThemePicker } from "./components/ThemePicker/index.ts";
import { UnifiedCard } from "./components/UnifiedCard/index.ts";
import { WordLookupCard } from "./components/WordLookupCard/index.ts";
import { buildDefaultProviders } from "./domain/modelCatalog.ts";
import {
  type ActionId,
  type CardTheme,
  type CustomAction,
  type ProviderConfig,
  type ProviderId,
  isActionId,
} from "./domain/types.ts";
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
import type {
  SelectionMode,
  WordLookupEntry,
  WordLookupTriggerEvent,
} from "./domain/wordLookup.ts";
import { type CompletedAnalysisPayload, useAnalysisStream } from "./hooks/useAnalysisStream.ts";
import { useExtraDictTabs } from "./hooks/useExtraDictTabs.tsx";
import { useWordLookup } from "./hooks/useWordLookup.ts";
import "./styles/tokens.css";

interface SelectionCapturedEvent {
  readonly text: string;
  readonly hotkey: string;
  readonly latencyMs: number;
}

interface SelectionErrorEvent {
  readonly code: string;
  readonly message: string;
  readonly hotkey: string;
}

function currentTauriWindow(): Window | null {
  if (!isTauriRuntime()) {
    return null;
  }
  try {
    return getCurrentWindow();
  } catch {
    return null;
  }
}

function buildFallbackActions(): readonly CustomAction[] {
  const structureId = "act-english-structure";
  if (!isActionId(structureId)) {
    return [];
  }
  return [
    {
      id: structureId,
      name: "English Structure Analysis",
      systemPrompt: "Analyze English sentence syntax and return StructuredGrammarCard JSON.",
      isBuiltIn: true,
      renderMode: "unified-3layer",
      htmlTemplate: null,
      cssTemplate: null,
    },
  ];
}

function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function renderCustomHtmlTemplate(
  action: CustomAction,
  sourceText: string,
  rawOutput: string,
  meaning: string,
): string {
  const template =
    action.htmlTemplate ??
    '<section class="custom-output"><h4>{{sourceText}}</h4><div>{{content}}</div></section>';
  const values: Record<string, string> = {
    "{{sourceText}}": escapeHtml(sourceText),
    "{{meaning}}": escapeHtml(meaning),
    "{{content}}": rawOutput,
  };
  return template.replace(
    /\{\{(sourceText|meaning|content)\}\}/g,
    (match) => values[match] ?? match,
  );
}

export function App() {
  const [theme, setTheme] = useState<CardTheme>(readStoredTheme);
  const [windowMaterial, setWindowMaterial] = useState<WindowMaterial>(readStoredWindowMaterial);
  const [activeView, setActiveView] = useState<SelectionMode>("grammar");
  const [sentence, setSentence] = useState("");
  const [wordQuery, setWordQuery] = useState("");
  const [providers, setProviders] = useState<readonly ProviderConfig[]>(buildDefaultProviders);
  const [configuredKeyRefs, setConfiguredKeyRefs] = useState<readonly string[]>([]);
  const [actions, setActions] = useState<readonly CustomAction[]>(buildFallbackActions);
  const [history, setHistory] = useState<readonly HistoryEntry[]>([]);
  const [wordLookups, setWordLookups] = useState<readonly WordLookupEntry[]>([]);
  const [selectedProviderId, setSelectedProviderId] = useState<ProviderId | null>(
    () => buildDefaultProviders()[0]?.id ?? null,
  );
  const [selectedActionId, setSelectedActionId] = useState<ActionId | null>(
    () => buildFallbackActions()[0]?.id ?? null,
  );
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [captureError, setCaptureError] = useState<SelectionErrorEvent | null>(null);
  const [isDragOver, setIsDragOver] = useState(false);
  const [globalImportProgress, setGlobalImportProgress] = useState<MdxImportProgress | null>(null);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    let unlistenDrop: (() => void) | null = null;
    let unlistenProgress: (() => void) | null = null;
    let hideTimer: number | null = null;

    try {
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          if (!active) {
            return;
          }
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") {
            setIsDragOver(true);
          } else if (payload.type === "leave") {
            setIsDragOver(false);
          } else if (payload.type === "drop") {
            setIsDragOver(false);
            const mdxRelated = payload.paths.filter((p) => /\.(mdx|mdd)$/i.test(p));
            if (mdxRelated.length === 0) {
              return;
            }
            setGlobalImportProgress({
              stage: "parsing-mdx",
              message: "正在准备安装拖入的 MDict 词典…",
              percent: 2,
              current: 0,
              total: 0,
            });
            void invoke("import_mdx_paths", { paths: mdxRelated }).catch((err) => {
              if (!active) {
                return;
              }
              setGlobalImportProgress({
                stage: "error",
                message: err instanceof Error ? err.message : String(err),
                percent: 0,
                current: 0,
                total: 0,
              });
            });
          }
        })
        .then((fn) => {
          if (active) {
            unlistenDrop = fn;
          } else {
            fn();
          }
        })
        .catch(() => {});
    } catch {}

    void listen<MdxImportProgress>("dict://mdx-import-progress", (event) => {
      if (!active || !event.payload) {
        return;
      }
      setGlobalImportProgress(event.payload);
      if (hideTimer !== null) {
        window.clearTimeout(hideTimer);
        hideTimer = null;
      }
      if (event.payload.stage === "done" || event.payload.stage === "error") {
        hideTimer = window.setTimeout(() => {
          if (active) {
            setGlobalImportProgress(null);
          }
        }, 3500);
      }
    }).then((fn) => {
      if (active) {
        unlistenProgress = fn;
      } else {
        fn();
      }
    });

    const extraUnlisteners: Array<() => void> = [];
    void listen("settings://data-updated", () => {
      if (!active) {
        return;
      }
      void Promise.all([
        invoke<ProviderConfig[]>("list_providers"),
        invoke<string[]>("list_api_key_refs"),
        invoke<CustomAction[]>("list_actions"),
        invoke<HistoryEntry[]>("list_history", { limit: 100, offset: 0 }),
        invoke<WordLookupEntry[]>("list_word_lookups", { limit: 0, offset: 0 }),
      ])
        .then(([provs, keyRefs, acts, hist, lookups]) => {
          if (!active) {
            return;
          }
          setProviders(provs);
          setConfiguredKeyRefs(keyRefs);
          setActions(acts);
          setHistory(hist);
          setWordLookups(lookups);
        })
        .catch(() => {});
    }).then((fn) => {
      if (active) {
        extraUnlisteners.push(fn);
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlistenDrop?.();
      unlistenProgress?.();
      for (const fn of extraUnlisteners) {
        fn();
      }
      if (hideTimer !== null) {
        window.clearTimeout(hideTimer);
      }
    };
  }, []);

  const selectedProviderRef = useRef(selectedProviderId);
  selectedProviderRef.current = selectedProviderId;
  const selectedActionRef = useRef(selectedActionId);
  selectedActionRef.current = selectedActionId;

  const wordLookupRefreshSeqRef = useRef(0);

  const refreshWordLookups = useCallback(async () => {
    if (!isTauriRuntime()) {
      return;
    }
    const seq = ++wordLookupRefreshSeqRef.current;
    try {
      const entries = await invoke<WordLookupEntry[]>("list_word_lookups", {
        limit: 0,
        offset: 0,
      });
      if (seq === wordLookupRefreshSeqRef.current) {
        setWordLookups(entries);
      }
    } catch {}
  }, []);

  const refreshHistory = useCallback(async () => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const entries = await invoke<HistoryEntry[]>("list_history", { limit: 50, offset: 0 });
      setHistory(entries);
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      setCaptureError({
        code: "history-load-failed",
        message: `无法加载历史记录（Failed to load history: ${detail}）`,
        hotkey: "",
      });
    }
  }, []);

  const handleAnalysisCompleted = useCallback(
    (payload: CompletedAnalysisPayload) => {
      if (!isTauriRuntime()) {
        return;
      }
      void invoke("save_history", { entry: payload })
        .then(() => refreshHistory())
        .catch(() => {});
    },
    [refreshHistory],
  );

  const { state, start, cancel, loadSnapshot } = useAnalysisStream({
    onCompleted: handleAnalysisCompleted,
  });

  const wordLookup = useWordLookup({
    onLookupRecorded: () => {
      void refreshWordLookups();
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
        providerId: selectedProviderId,
      });
    },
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
    if (!isTauriRuntime()) {
      return;
    }
    let cancelled = false;
    void Promise.all([
      invoke<ProviderConfig[]>("list_providers"),
      invoke<CustomAction[]>("list_actions"),
      invoke<HistoryEntry[]>("list_history", { limit: 50, offset: 0 }),
      invoke<string[]>("list_api_key_refs"),
      invoke<WordLookupEntry[]>("list_word_lookups", { limit: 0, offset: 0 }),
    ])
      .then(([loadedProviders, loadedActions, loadedHistory, loadedRefs, loadedWordLookups]) => {
        if (cancelled) {
          return;
        }
        setProviders(loadedProviders);
        setActions(loadedActions);
        setHistory(loadedHistory);
        setConfiguredKeyRefs(loadedRefs);
        setWordLookups(loadedWordLookups);
        const firstProvider = loadedProviders[0];
        if (firstProvider) {
          setSelectedProviderId((prev) =>
            prev && loadedProviders.some((p) => p.id === prev) ? prev : firstProvider.id,
          );
        }
        const firstAction = loadedActions[0];
        if (firstAction) {
          setSelectedActionId((prev) =>
            prev && loadedActions.some((a) => a.id === prev) ? prev : firstAction.id,
          );
        }
      })
      .catch(() => {});

    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let unlistenCaptured: (() => void) | null = null;
    let unlistenWordLookup: (() => void) | null = null;
    let unlistenError: (() => void) | null = null;
    let unlistenSelectHistory: (() => void) | null = null;
    let unlistenSelectWord: (() => void) | null = null;
    let active = true;

    void listen<SelectionCapturedEvent>("selection://captured", (event) => {
      const capturedText = event.payload?.text?.trim();
      if (!capturedText) {
        return;
      }
      setCaptureError(null);
      setActiveView("grammar");
      setSentence(capturedText);
      const providerId = selectedProviderRef.current;
      const actionId = selectedActionRef.current;
      if (providerId && actionId) {
        void start({ sourceText: capturedText, providerId, actionId });
      }
    }).then((fn) => {
      if (active) {
        unlistenCaptured = fn;
      } else {
        fn();
      }
    });

    void listen<WordLookupTriggerEvent>("selection://word-lookup", (event) => {
      const word = event.payload?.word?.trim();
      if (!word) {
        return;
      }
      setCaptureError(null);
      setActiveView("word");
      setWordQuery(word);
      void wordLookup.start({
        word,
        contextSentence: event.payload.contextSentence ?? null,
        sourceApp: event.payload.sourceApp ?? null,
        providerId: selectedProviderRef.current,
      });
    }).then((fn) => {
      if (active) {
        unlistenWordLookup = fn;
      } else {
        fn();
      }
    });

    void listen<SelectionErrorEvent>("selection://error", (event) => {
      if (event.payload) {
        setCaptureError(event.payload);
      }
    }).then((fn) => {
      if (active) {
        unlistenError = fn;
      } else {
        fn();
      }
    });

    void listen<HistoryEntry>("settings://select-history", (event) => {
      const entry = event.payload;
      if (!entry) {
        return;
      }
      setActiveView("grammar");
      setSentence(entry.sourceText);
      loadSnapshot({
        sourceText: entry.sourceText,
        rawJson: entry.rawJson,
        latencyMs: entry.latencyMs,
        actionId: entry.actionId,
      });
    }).then((fn) => {
      if (active) {
        unlistenSelectHistory = fn;
      } else {
        fn();
      }
    });

    void listen<WordLookupEntry>("settings://select-word-lookup", (event) => {
      const entry = event.payload;
      if (!entry) {
        return;
      }
      setActiveView("word");
      setWordQuery(entry.word);
      void wordLookup.loadHistoryEntry(entry);
    }).then((fn) => {
      if (active) {
        unlistenSelectWord = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlistenCaptured?.();
      unlistenWordLookup?.();
      unlistenError?.();
      unlistenSelectHistory?.();
      unlistenSelectWord?.();
    };
  }, [loadSnapshot, start, wordLookup.loadHistoryEntry, wordLookup.start]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && drawerOpen) {
        setDrawerOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [drawerOpen]);

  const activeAction = useMemo(
    () => actions.find((a) => a.id === selectedActionId) ?? actions[0] ?? null,
    [actions, selectedActionId],
  );

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault();
    setCaptureError(null);
    if (activeView === "word") {
      if (wordQuery.trim().length === 0) {
        return;
      }
      void wordLookup.start({
        word: wordQuery,
        providerId: selectedProviderId,
      });
      return;
    }
    if (!selectedProviderId || !selectedActionId || sentence.trim().length === 0) {
      return;
    }
    void start({
      sourceText: sentence,
      providerId: selectedProviderId,
      actionId: selectedActionId,
    });
  };

  const handleAnalyzeClipboard = useCallback(async () => {
    try {
      const raw = isTauriRuntime()
        ? await invoke<string | null>("read_clipboard_text")
        : await navigator.clipboard.readText();
      const text = raw?.trim() ?? "";
      if (!text) {
        setCaptureError({
          code: "clipboard-empty",
          hotkey: "Clipboard",
          message:
            "当前剪贴板为空（Clipboard is empty）。请先复制英文句子，或直接在上方输入框粘贴。",
        });
        return;
      }
      setCaptureError(null);
      setActiveView("grammar");
      setSentence(text);
      const providerId = selectedProviderRef.current;
      const actionId = selectedActionRef.current;
      if (providerId && actionId) {
        void start({ sourceText: text, providerId, actionId });
      }
    } catch (err) {
      setCaptureError({
        code: "clipboard-read-failed",
        hotkey: "Clipboard",
        message: `读取剪贴板失败（${err instanceof Error ? err.message : String(err)}），请直接粘贴到上方输入框。`,
      });
    }
  }, [start]);

  const handleSaveProvider = async (config: ProviderConfig, apiKey?: string) => {
    if (isTauriRuntime()) {
      await invoke("upsert_provider", { config });
      if (apiKey !== undefined && config.kind !== "ollama" && config.apiKeyRef.trim().length > 0) {
        await invoke("set_api_key", {
          keyRef: config.apiKeyRef.trim(),
          secretValue: apiKey,
        });
      }
      const [loadedProviders, loadedRefs] = await Promise.all([
        invoke<ProviderConfig[]>("list_providers"),
        invoke<string[]>("list_api_key_refs"),
      ]);
      setProviders(loadedProviders);
      setConfiguredKeyRefs(loadedRefs);
    } else {
      setProviders((prev) => {
        const exists = prev.some((p) => p.id === config.id);
        return exists ? prev.map((p) => (p.id === config.id ? config : p)) : [...prev, config];
      });
    }
    setSelectedProviderId(config.id);
  };

  const handleSaveAction = async (action: CustomAction) => {
    if (isTauriRuntime()) {
      await invoke("upsert_action", { action });
      const loadedActions = await invoke<CustomAction[]>("list_actions");
      setActions(loadedActions);
    } else {
      setActions((prev) => {
        const exists = prev.some((a) => a.id === action.id);
        return exists ? prev.map((a) => (a.id === action.id ? action : a)) : [...prev, action];
      });
    }
    setSelectedActionId(action.id);
  };

  const handleSelectHistory = (entry: HistoryEntry) => {
    setActiveView("grammar");
    setSentence(entry.sourceText);
    if (providers.some((p) => p.id === entry.providerId)) {
      setSelectedProviderId(entry.providerId);
    }
    if (actions.some((a) => a.id === entry.actionId)) {
      setSelectedActionId(entry.actionId);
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

  const handleDeleteWordLookup = async (id: string) => {
    if (!isTauriRuntime()) {
      setWordLookups((prev) => prev.filter((item) => item.id !== id));
      return;
    }
    await invoke("delete_word_lookup", { id });
    await refreshWordLookups();
  };

  const handleAnalyzeContextSentence = (ctxSentence: string) => {
    setActiveView("grammar");
    setSentence(ctxSentence);
    if (selectedProviderId && selectedActionId) {
      void start({
        sourceText: ctxSentence,
        providerId: selectedProviderId,
        actionId: selectedActionId,
      });
    }
  };

  const handleSpeak = (text: string) => {
    if (typeof window !== "undefined" && "speechSynthesis" in window) {
      window.speechSynthesis.cancel();
      const utterance = new SpeechSynthesisUtterance(text);
      utterance.lang = "en-US";
      window.speechSynthesis.speak(utterance);
    }
  };

  return (
    <div className="app-shell" data-card-theme={theme}>
      <header className="app-topbar" data-tauri-drag-region>
        <div className="topbar-mode-row" data-tauri-drag-region>
          <div className="mode-segmented" role="tablist" aria-label="Workspace mode">
            <button
              type="button"
              role="tab"
              aria-selected={activeView === "grammar"}
              className={`mode-tab-btn${activeView === "grammar" ? " active" : ""}`}
              onClick={() => setActiveView("grammar")}
            >
              句型分析
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeView === "word"}
              className={`mode-tab-btn${activeView === "word" ? " active" : ""}`}
              onClick={() => setActiveView("word")}
            >
              词语释义
            </button>
          </div>
        </div>
        <form className="topbar-input-row" onSubmit={handleSubmit}>
          <input
            type="text"
            className="sentence-input"
            value={activeView === "word" ? wordQuery : sentence}
            onChange={(e) =>
              activeView === "word"
                ? setWordQuery(e.target.value)
                : setSentence(e.target.value)
            }
            placeholder={
              activeView === "word"
                ? "输入英文单词或短语查词..."
                : "Paste an English sentence or select text in any app..."
            }
            aria-label={
              activeView === "word" ? "English word to look up" : "English sentence to analyze"
            }
          />
          {activeView === "word" ? (
            wordLookup.state.kind === "active" && wordLookup.state.llm.kind === "streaming" ? (
              <button
                type="button"
                className="app-btn"
                onClick={() => void wordLookup.cancel()}
              >
                Cancel
              </button>
            ) : (
              <button
                type="submit"
                className="app-btn primary"
                disabled={wordQuery.trim().length === 0}
              >
                查词
              </button>
            )
          ) : state.kind === "streaming" ? (
            <button type="button" className="app-btn" onClick={() => void cancel()}>
              Cancel
            </button>
          ) : (
            <button
              type="submit"
              className="app-btn primary"
              disabled={!selectedProviderId || !selectedActionId || sentence.trim().length === 0}
            >
              Analyze
            </button>
          )}
        </form>
      </header>

      <main className="app-stage">
        {captureError ? (
          <div className="capture-error-banner" role="alert">
            <div className="capture-error-body">
              <div>
                <strong>[{captureError.hotkey}]</strong> {captureError.message}
              </div>
              <div className="capture-error-hint">
                macOS 权限路径：<code>系统设置 → 隐私与安全性 → 辅助功能</code>（授权后可使用鼠标划词浮窗或{" "}
                <kbd>Alt+E</kbd> / <kbd>Cmd+Shift+E</kbd> 取词，也可直接分析剪贴板）。
              </div>
            </div>
            <div className="capture-error-actions">
              <button
                type="button"
                className="app-btn primary"
                onClick={() => void handleAnalyzeClipboard()}
              >
                分析当前剪贴板
              </button>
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

        {activeView === "word" ? (
          wordLookup.state.kind === "idle" ? (
            <section className="stage-panel empty-state">
              <p>
                在任意应用中划选英文单词或短语并点击 <strong>词语释义</strong>，或在上方输入单词查询离线释义与语境精讲。
              </p>
            </section>
          ) : (
            <WordLookupCard
              key={wordLookup.state.requestId}
              state={wordLookup.state}
              dictStatus={wordLookup.dictStatus}
              onSpeak={handleSpeak}
              onRetryLlm={() => {
                if (wordLookup.state.kind === "active") {
                  void wordLookup.start({
                    word: wordLookup.state.word,
                    contextSentence: wordLookup.state.contextSentence,
                    sourceApp: wordLookup.state.sourceApp,
                    providerId: selectedProviderId,
                    forceRefresh: true,
                  });
                }
              }}
              onDownloadDict={() => void wordLookup.downloadDictionary()}
              onAnalyzeContextSentence={handleAnalyzeContextSentence}
              onSubmitManualContext={(manualSentence) => {
                if (wordLookup.state.kind === "active") {
                  void wordLookup.start({
                    word: wordLookup.state.word,
                    contextSentence: manualSentence,
                    sourceApp: wordLookup.state.sourceApp,
                    providerId: selectedProviderId,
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
          <>
            {state.kind === "idle" ? (
              <section className="stage-panel empty-state">
                <p>
                  Select an English sentence in any app and click <strong>句型分析</strong>, press{" "}
                  <kbd>Alt+E</kbd> / <kbd>Cmd+Shift+E</kbd>, or enter a sentence above.
                </p>
                <div className="empty-state-actions">
                  <button
                    type="button"
                    className="app-btn"
                    onClick={() => void handleAnalyzeClipboard()}
                  >
                    分析当前剪贴板
                  </button>
                </div>
              </section>
            ) : null}

            {state.kind === "streaming" ? (
              <section className="stage-panel" aria-live="polite">
                <div className="stream-status">
                  <span>
                    {state.streamedText.length === 0
                      ? "Waiting for model response..."
                      : "Streaming analysis..."}
                  </span>
                  {state.streamedText.length > 0 ? (
                    <span>{state.streamedText.length} chars</span>
                  ) : null}
                </div>
                {state.hits.length > 0 ? (
                  <div className="stream-hits">
                    {state.hits.map((hit, idx) => (
                      <span key={`${hit.chapter}-${idx}`} className="book-chip">
                        {hit.chapter} · {hit.section}
                      </span>
                    ))}
                  </div>
                ) : null}
                {state.streamedText.length > 0 ? (
                  <pre className="stream-preview">{state.streamedText}</pre>
                ) : null}
              </section>
            ) : null}

            {state.kind === "error" ? (
              <div className="error-banner" role="alert">
                <span>
                  <strong>[{state.code}]</strong> {state.message}
                </span>
                <button
                  type="button"
                  className="app-btn"
                  onClick={() => {
                    if (selectedProviderId && selectedActionId) {
                      void start({
                        sourceText: state.sourceText,
                        providerId: selectedProviderId,
                        actionId: selectedActionId,
                      });
                    }
                  }}
                >
                  Retry
                </button>
              </div>
            ) : null}

            {state.kind === "ready" || state.kind === "fallback"
              ? (() => {
                  const resultAction =
                    (state.actionId
                      ? actions.find((a) => a.id === state.actionId)
                      : null) ?? activeAction;
                  return resultAction?.renderMode === "custom-html" ? (
                    <section className="stage-panel">
                      <CustomTemplateSandbox
                        html={renderCustomHtmlTemplate(
                          resultAction,
                          state.sourceText,
                          state.rawJson,
                          state.card.meaning,
                        )}
                        css={resultAction.cssTemplate}
                        theme={theme}
                      />
                    </section>
                  ) : (
                    <UnifiedCard card={state.card} theme={theme} onSpeak={handleSpeak} />
                  );
                })()
              : null}
          </>
        )}
      </main>

      <footer className="app-footer-bar">
        <ModelPicker
          providers={providers}
          selectedProviderId={selectedProviderId}
          configuredKeyRefs={configuredKeyRefs}
          onSelectProvider={setSelectedProviderId}
        />

        {activeView === "grammar" ? (
          <select
            className="topbar-select"
            aria-label="Action"
            value={selectedActionId ?? ""}
            onChange={(e) => {
              if (isActionId(e.target.value)) {
                setSelectedActionId(e.target.value);
              }
            }}
          >
            {actions.map((action) => (
              <option key={action.id} value={action.id}>
                {action.name}
              </option>
            ))}
          </select>
        ) : wordLookup.dictStatus.kind === "ready" ? (
          <span className="dict-status-chip ready">离线词典就绪</span>
        ) : wordLookup.dictStatus.kind === "downloading" ? (
          <span className="dict-status-chip">词典下载中…</span>
        ) : (
          <button
            type="button"
            className="dict-status-chip"
            onClick={() => void wordLookup.downloadDictionary()}
          >
            下载离线词典
          </button>
        )}

        <span className="footer-spacer" />

        <ThemePicker theme={theme} onSelectTheme={setTheme} />

        <button
          type="button"
          className="app-btn"
          onClick={() => {
            if (currentTauriWindow() !== null) {
              void invoke("open_settings_window").catch(() => setDrawerOpen(true));
            } else {
              setDrawerOpen(true);
            }
          }}
        >
          Settings
        </button>
      </footer>

      {isDragOver && !drawerOpen ? (
        <div className="app-drop-overlay" aria-live="polite">
          <div className="app-drop-overlay-card">松手即可安装 MDict 词典 (.mdx / .mdd)</div>
        </div>
      ) : null}

      {globalImportProgress && !drawerOpen ? (
        <div
          className="mdx-import-progress app-import-toast"
          role="progressbar"
          aria-label="MDict import progress"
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
        providers={providers}
        configuredKeyRefs={configuredKeyRefs}
        actions={actions}
        history={history}
        wordLookups={wordLookups}
        isDragOver={isDragOver}
        onClose={() => setDrawerOpen(false)}
        onSaveProvider={handleSaveProvider}
        onSaveAction={handleSaveAction}
        onSelectHistory={handleSelectHistory}
        onRefreshHistory={refreshHistory}
        onSelectWordLookup={handleSelectWordLookup}
        onRefreshWordLookups={refreshWordLookups}
        onDeleteWordLookup={handleDeleteWordLookup}
      />
    </div>
  );
}
