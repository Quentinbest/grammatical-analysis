import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type MouseEvent, useCallback, useEffect, useRef, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import type {
  QuickCreateFlashcardInput,
  QuickCreateFlashcardResult,
} from "../../domain/flashcard.ts";
import { handleRovingKeyDown } from "../../domain/rovingFocus.ts";
import { speakOffline } from "../../domain/tts.ts";
import { isProviderId, type ProviderId } from "../../domain/types.ts";
import {
  WORD_POPOVER_CORNER_RADIUS,
  applyDocumentWindowMaterial,
  isTauriRuntime,
  prefersReducedTransparency,
  readStoredWindowMaterial,
  subscribeReducedTransparency,
  syncNativeWindowMaterial,
} from "../../domain/windowAppearance.ts";
import type { WordLookupTriggerEvent } from "../../domain/wordLookup.ts";
import { useExtraDictTabs } from "../../hooks/useExtraDictTabs.tsx";
import { useHeuristicGlossMode } from "../../hooks/useHeuristicGlossMode.ts";
import type { PendingDeepLinkPayload } from "../../hooks/useSelectionEvents.ts";
import { useWordLookup } from "../../hooks/useWordLookup.ts";
import type { WordDictTabItem } from "../WordLookupCard/index.ts";
import { WordPopoverContent } from "./WordPopoverContent.tsx";
import "../../styles/tokens.css";
import "./WordPopover.css";

interface ShadowSelectableRoot extends ShadowRoot {
  getSelection?: () => Selection | null;
}

export function hasNonEmptySelection(container: HTMLElement | null): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  const selection = window.getSelection();
  if (selection) {
    if (selection.toString().trim().length > 0) {
      return true;
    }
    for (let i = 0; i < selection.rangeCount; i += 1) {
      const range = selection.getRangeAt(i);
      if (!range.collapsed && range.toString().trim().length > 0) {
        return true;
      }
    }
  }
  if (!container) {
    return false;
  }
  const shadowRoots: ShadowRoot[] = [];
  for (const host of container.querySelectorAll(".mdict-shadow-host")) {
    if (host.shadowRoot) {
      shadowRoots.push(host.shadowRoot);
      const shadowSel = (host.shadowRoot as ShadowSelectableRoot).getSelection?.();
      if (shadowSel && shadowSel.toString().trim().length > 0) {
        return true;
      }
    }
  }
  if (
    shadowRoots.length > 0 &&
    selection &&
    typeof selection.getComposedRanges === "function"
  ) {
    const composed = selection.getComposedRanges({ shadowRoots });
    for (const range of composed) {
      if (!range.collapsed) {
        return true;
      }
    }
  }
  return false;
}

const PREF_SELECTED_PROVIDER_ID = "selected_provider_id";
const RESIZE_DEBOUNCE_MS = 40;
const RESIZE_MIN_DELTA_PX = 4;

function normalizeProviderId(raw: string | null | undefined): ProviderId | null {
  const trimmed = raw?.trim();
  return trimmed && isProviderId(trimmed) ? trimmed : null;
}

export function WordPopover() {
  const shellRef = useRef<HTMLDivElement | null>(null);
  const scrollBodyRef = useRef<HTMLDivElement | null>(null);
  const measureInnerRef = useRef<HTMLDivElement | null>(null);
  const footerRef = useRef<HTMLElement | null>(null);
  const lastReportedHeightRef = useRef<number | null>(null);
  const shadowDragStartRef = useRef<{ x: number; y: number } | null>(null);
  const wordLookup = useWordLookup({ requestIdPrefix: "wp-req-" });
  const { enabled: heuristicGlossMode } = useHeuristicGlossMode();
  const [selectedProviderId, setSelectedProviderId] = useState<ProviderId | null>(null);
  const selectedProviderIdRef = useRef<ProviderId | null>(null);
  selectedProviderIdRef.current = selectedProviderId;
  const providerBootstrapPromiseRef = useRef<Promise<void> | null>(null);
  const claimedDeepLinksRef = useRef(false);
  const [isPinned, setIsPinned] = useState(false);
  const [flashcardAddState, setFlashcardAddState] = useState<"idle" | "saving" | "saved" | "error">("idle");
  const [flashcardGeneratedExample, setFlashcardGeneratedExample] = useState(false);
  const [flashcardAlreadyExisted, setFlashcardAlreadyExisted] = useState(false);
  const inputActiveRef = useRef(false);

  useEffect(() => {
    const syncMaterial = () => {
      const stored = readStoredWindowMaterial();
      const effectiveMaterial =
        stored === "solid" || prefersReducedTransparency() ? "solid" : "hudWindow";
      applyDocumentWindowMaterial(effectiveMaterial, { persist: false });
      syncNativeWindowMaterial(effectiveMaterial, { radius: WORD_POPOVER_CORNER_RADIUS });
    };
    syncMaterial();
    return subscribeReducedTransparency(() => {
      syncMaterial();
    });
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    let unlistenPrefs: (() => void) | null = null;

    const providerBootstrap = invoke<string | null>("get_selected_provider_id")
      .then((id) => {
        if (active) {
          const normalized = normalizeProviderId(id);
          selectedProviderIdRef.current = normalized;
          setSelectedProviderId(normalized);
        }
      })
      .catch(() => {});
    providerBootstrapPromiseRef.current = providerBootstrap;

    void listen<{ readonly key?: string; readonly value?: string }>(
      "preferences://updated",
      (event) => {
        if (!active || event.payload?.key !== PREF_SELECTED_PROVIDER_ID) {
          return;
        }
        const normalized = normalizeProviderId(event.payload.value);
        selectedProviderIdRef.current = normalized;
        setSelectedProviderId(normalized);
      },
    ).then((fn) => {
      if (active) {
        unlistenPrefs = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlistenPrefs?.();
    };
  }, []);

  const activeWord = wordLookup.state.kind === "active" ? wordLookup.state.word : null;
  const activeRequestId = wordLookup.state.kind === "active" ? wordLookup.state.requestId : null;

  const extraDicts = useExtraDictTabs({
    word: activeWord,
    theme: "oxford-navy",
    onNavigateWord: (nextWord) => {
      void wordLookup.start({
        word: nextWord,
        contextSentence: null,
        sourceApp: null,
        providerId: selectedProviderIdRef.current,
        expectLlm: true,
      });
    },
  });

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    let unlistenLookup: (() => void) | null = null;
    let unlistenDismissed: (() => void) | null = null;

    const lookupListenerReady = listen<WordLookupTriggerEvent>("selection://word-lookup", (event) => {
      if (!active || !event.payload?.word) {
        return;
      }
      lastReportedHeightRef.current = null;
      void wordLookup.start({
        word: event.payload.word,
        contextSentence: event.payload.contextSentence,
        sourceApp: event.payload.sourceApp,
        providerId: selectedProviderIdRef.current,
        expectLlm: true,
      });
    }).then((fn) => {
      if (active) {
        unlistenLookup = fn;
      } else {
        fn();
      }
    });

    if (!claimedDeepLinksRef.current) {
      const providerReady = providerBootstrapPromiseRef.current ?? Promise.resolve();
      void Promise.allSettled([lookupListenerReady, providerReady]).finally(() => {
        if (!active || claimedDeepLinksRef.current) {
          return;
        }
        claimedDeepLinksRef.current = true;
        void invoke<PendingDeepLinkPayload[]>("claim_pending_deep_links", {
          windowLabel: "word-popover",
        })
          .then((pending) => {
            if (!active || !Array.isArray(pending)) {
              return;
            }
            for (const item of pending) {
              if (item.kind === "lookup" && item.payload?.word) {
                lastReportedHeightRef.current = null;
                void wordLookup.start({
                  word: item.payload.word,
                  contextSentence: item.payload.contextSentence,
                  sourceApp: item.payload.sourceApp,
                  providerId: selectedProviderIdRef.current,
                  expectLlm: true,
                });
              }
            }
          })
          .catch(() => {});
      });
    }

    void listen("word-popover://dismissed", () => {
      if (active) {
        setIsPinned(false);
        setFlashcardAddState("idle");
        setFlashcardGeneratedExample(false);
        setFlashcardAlreadyExisted(false);
        inputActiveRef.current = false;
        lastReportedHeightRef.current = null;
        wordLookup.reset();
        extraDicts.handleSelectTab("ecdict");
      }
    }).then((fn) => {
      if (active) {
        unlistenDismissed = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlistenLookup?.();
      unlistenDismissed?.();
    };
  }, [extraDicts.handleSelectTab, wordLookup.reset, wordLookup.start]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !isPinned && !inputActiveRef.current) {
        void invoke("dismiss_word_popover").catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isPinned]);

  const handleTogglePin = useCallback(() => {
    setIsPinned((prev) => {
      const next = !prev;
      if (isTauriRuntime()) {
        void invoke("set_word_popover_pinned", { pinned: next }).catch(() => {});
      }
      return next;
    });
  }, []);

  const handleInputActiveChange = useCallback((active: boolean) => {
    if (inputActiveRef.current === active) {
      return;
    }
    inputActiveRef.current = active;
    if (isTauriRuntime()) {
      void invoke("set_word_popover_input_active", { active }).catch(() => {});
    }
  }, []);

  const handleRequestFocus = useCallback(() => {
    if (isTauriRuntime()) {
      void invoke("focus_word_popover").catch(() => {});
    }
  }, []);

  const handleSpeak = useCallback((text: string) => {
    speakOffline(text);
  }, []);

  const handleAnalyzeSentence = useCallback((sentence: string) => {
    void invoke("handoff_sentence_to_main", { sentence }).catch(() => {});
  }, []);

  useEffect(() => {
    setFlashcardAddState("idle");
    setFlashcardGeneratedExample(false);
    setFlashcardAlreadyExisted(false);
    if (scrollBodyRef.current) {
      scrollBodyRef.current.scrollTop = 0;
    }
  }, [activeRequestId, extraDicts.activeTabId]);

  const handleDragBarMouseDown = useCallback((event: MouseEvent<HTMLDivElement>) => {
    if (event.button !== 0 || event.clientY < 6) {
      return;
    }
    if (
      event.target instanceof Element &&
      event.target.closest("button, input, a, [role='tab']")
    ) {
      return;
    }
    if (isTauriRuntime()) {
      void getCurrentWindow().startDragging().catch(() => {});
    }
  }, []);

  const handleShellMouseDown = useCallback((event: MouseEvent<HTMLDivElement>) => {
    if (
      event.button === 0 &&
      event.target instanceof Element &&
      event.target.closest(".mdict-shadow-host")
    ) {
      shadowDragStartRef.current = { x: event.clientX, y: event.clientY };
    } else {
      shadowDragStartRef.current = null;
    }
  }, []);

  const handleShellMouseUp = useCallback((event: MouseEvent<HTMLDivElement>) => {
    const dragStart = shadowDragStartRef.current;
    shadowDragStartRef.current = null;
    const draggedInShadow =
      dragStart !== null &&
      Math.hypot(event.clientX - dragStart.x, event.clientY - dragStart.y) >= 4;
    if (isTauriRuntime() && (hasNonEmptySelection(shellRef.current) || draggedInShadow)) {
      void invoke("focus_word_popover").catch(() => {});
    }
  }, []);

  const allTabs: readonly WordDictTabItem[] = [
    { id: "ecdict", label: "ECDICT 简明" },
    ...extraDicts.extraDictTabs,
  ];
  const effectiveTabId = allTabs.some((t) => t.id === extraDicts.activeTabId)
    ? extraDicts.activeTabId
    : "ecdict";
  const showFooter = wordLookup.state.kind === "active" && allTabs.length > 1;
  const isActive = wordLookup.state.kind === "active";

  useEffect(() => {
    if (
      !isTauriRuntime() ||
      !isActive ||
      effectiveTabId !== "ecdict" ||
      typeof ResizeObserver === "undefined"
    ) {
      return undefined;
    }
    const target = measureInnerRef.current;
    if (!target) {
      return undefined;
    }

    let timer: ReturnType<typeof setTimeout> | null = null;
    const scheduleMeasure = () => {
      if (timer !== null) {
        clearTimeout(timer);
      }
      timer = setTimeout(() => {
        timer = null;
        const contentHeight = target.scrollHeight || target.getBoundingClientRect().height;
        if (contentHeight <= 0) {
          return;
        }
        const footerHeight = showFooter ? footerRef.current?.offsetHeight || 46 : 0;
        const desiredHeight = Math.ceil(42 + contentHeight + footerHeight + 18);
        const prev = lastReportedHeightRef.current;
        if (prev === null || Math.abs(desiredHeight - prev) >= RESIZE_MIN_DELTA_PX) {
          lastReportedHeightRef.current = desiredHeight;
          void invoke("resize_word_popover", { height: desiredHeight }).catch(() => {});
        }
      }, RESIZE_DEBOUNCE_MS);
    };

    const observer = new ResizeObserver(scheduleMeasure);
    observer.observe(target);
    scheduleMeasure();

    return () => {
      observer.disconnect();
      if (timer !== null) {
        clearTimeout(timer);
      }
    };
  }, [isActive, effectiveTabId, showFooter, activeRequestId]);

  const lookupCount =
    wordLookup.state.kind === "active" &&
    wordLookup.state.lookupCount !== null &&
    wordLookup.state.lookupCount > 0
      ? wordLookup.state.lookupCount
      : null;

  const activeFlashcardSeed: QuickCreateFlashcardInput | null = (() => {
    if (wordLookup.state.kind !== "active") return null;
    const offlineEntry =
      wordLookup.state.offline?.kind === "hit" ? wordLookup.state.offline.entry : null;
    const structured =
      wordLookup.state.llm.kind === "ready" ? wordLookup.state.llm.card : null;
    return {
      word: wordLookup.state.word,
      lemma: structured?.lemma || offlineEntry?.matchedLemma || wordLookup.state.word.toLowerCase(),
      pos: structured?.pos || offlineEntry?.pos || "",
      phonetic: offlineEntry?.phonetic || "",
      sourceSentence: wordLookup.state.contextSentence ?? "",
      senseMeaning: structured?.contextMeaning || offlineEntry?.translation.split(/\r?\n/)[0] || "",
      dictGloss: offlineEntry?.translation || "",
      sourceApp: wordLookup.state.sourceApp ?? "",
    };
  })();

  const handleQuickAddFlashcard = async () => {
    if (!activeFlashcardSeed || flashcardAddState === "saving" || flashcardAddState === "saved") return;
    setFlashcardAddState("saving");
    setFlashcardGeneratedExample(false);
    setFlashcardAlreadyExisted(false);
    try {
      const res: QuickCreateFlashcardResult | null = isTauriRuntime()
        ? await invoke<QuickCreateFlashcardResult>("quick_create_flashcard", {
            input: activeFlashcardSeed,
          })
        : {
            card: {
              id: `local-fc-${Date.now()}`,
              word: activeFlashcardSeed.word,
              wordLower: activeFlashcardSeed.word.toLowerCase(),
              lemma: activeFlashcardSeed.lemma ?? "",
              pos: activeFlashcardSeed.pos ?? "",
              phonetic: activeFlashcardSeed.phonetic ?? "",
              sourceSentence: activeFlashcardSeed.sourceSentence || `Example with ${activeFlashcardSeed.word}.`,
              contextHash: "local",
              senseMeaning: activeFlashcardSeed.senseMeaning || activeFlashcardSeed.word,
              dictGloss: activeFlashcardSeed.dictGloss ?? "",
              sourceApp: activeFlashcardSeed.sourceApp ?? "",
              status: "active",
              learningStep: null,
              createdAt: Date.now(),
              updatedAt: Date.now(),
            },
            generatedExample: !(activeFlashcardSeed.sourceSentence ?? "").trim(),
          };
      setFlashcardAlreadyExisted(Boolean(res?.alreadyExisted));
      setFlashcardGeneratedExample(Boolean(res?.generatedExample));
      setFlashcardAddState("saved");
    } catch {
      setFlashcardAddState("error");
    }
  };

  return (
    <div
      ref={shellRef}
      className="wp-shell"
      onMouseDown={handleShellMouseDown}
      onMouseUp={handleShellMouseUp}
    >
      <div className="wp-resize-inset" />
      <div className="wp-dragbar" onMouseDown={handleDragBarMouseDown}>
        <span className="wp-dragbar-meta">
          {isPinned ? <span className="wp-pin-status">已固定</span> : null}
          {flashcardAddState === "saved" ? (
            <span className="wp-fc-saved-pill">
              {flashcardAlreadyExisted
                ? "已在闪卡中"
                : flashcardGeneratedExample
                  ? "已加入闪卡（已生成例句）"
                  : "已加入闪卡"}
            </span>
          ) : null}
        </span>
        <span className="wp-drag-pill" aria-hidden="true" />
        <div className="wp-dragbar-actions">
          {activeFlashcardSeed ? (
            <button
              type="button"
              className={`wp-fc-btn${flashcardAddState === "saved" ? " is-saved" : ""}`}
              disabled={flashcardAddState === "saving" || flashcardAddState === "saved"}
              aria-label={UI_COPY.a11y.addCurrentWordToFlashcard}
              title="一键加入义项闪卡"
              onClick={() => void handleQuickAddFlashcard()}
            >
              {flashcardAddState === "saving"
                ? "加入中..."
                : flashcardAddState === "saved"
                  ? flashcardAlreadyExisted
                    ? "已在闪卡中"
                    : "已加入 ✓"
                  : flashcardAddState === "error"
                    ? "重试闪卡"
                    : "+ 闪卡"}
            </button>
          ) : null}
          <button
            type="button"
            className={`wp-pin-btn${isPinned ? " is-pinned" : ""}`}
            data-testid="wp-pin-btn"
            aria-pressed={isPinned}
            aria-label={UI_COPY.a11y.pinWindow}
            title="固定窗口（点击外部与 Esc 不自动关闭）"
            onClick={handleTogglePin}
          >
            <svg width="12" height="12" viewBox="0 0 20 20" fill="none" aria-hidden="true">
              <path
                d="M12.5 3.5l4 4-2.3 2.3.5 3.7-2.2 2.2-3.2-3.2L5 16.8l4.3-4.3-3.2-3.2 2.2-2.2 3.7.5 2.5-4.1Z"
                stroke="currentColor"
                strokeWidth="1.5"
                strokeLinejoin="round"
                fill={isPinned ? "currentColor" : "none"}
              />
            </svg>
          </button>
          <button
            type="button"
            className="wp-close-btn"
            aria-label={UI_COPY.a11y.closeLookupPopover}
            title="关闭 (Esc)"
            onClick={() => void invoke("dismiss_word_popover").catch(() => {})}
          >
            <svg width="11" height="11" viewBox="0 0 20 20" fill="none" aria-hidden="true">
              <path
                d="M5.5 5.5l9 9M14.5 5.5l-9 9"
                stroke="currentColor"
                strokeWidth="1.9"
                strokeLinecap="round"
              />
            </svg>
          </button>
        </div>
      </div>

      <div ref={scrollBodyRef} className="wp-scroll">
        <div ref={measureInnerRef} className="wp-measure-inner">
          {wordLookup.state.kind === "active" ? (
            <WordPopoverContent
              key={wordLookup.state.requestId}
              state={wordLookup.state}
              dictStatus={wordLookup.dictStatus}
              activeDictTabId={effectiveTabId}
              heuristicGlossMode={heuristicGlossMode}
              providerId={selectedProviderId}
              lookupCount={lookupCount}
              onSpeak={handleSpeak}
              onRetryLlm={() => {
                if (wordLookup.state.kind === "active") {
                  void wordLookup.start({
                    word: wordLookup.state.word,
                    contextSentence: wordLookup.state.contextSentence,
                    sourceApp: wordLookup.state.sourceApp,
                    providerId: selectedProviderId,
                    expectLlm: true,
                    forceRefresh: true,
                  });
                }
              }}
              onDownloadDict={() => void wordLookup.downloadDictionary()}
              onEscalate={() => void wordLookup.escalate({ mainProviderId: selectedProviderId })}
              onCancelEscalation={() => void wordLookup.cancelEscalation()}
              onAnalyzeContextSentence={handleAnalyzeSentence}
              onSubmitManualContext={(manualSentence) => {
                if (wordLookup.state.kind === "active") {
                  void wordLookup.start({
                    word: wordLookup.state.word,
                    contextSentence: manualSentence,
                    sourceApp: wordLookup.state.sourceApp,
                    providerId: selectedProviderId,
                    expectLlm: true,
                  });
                }
              }}
              onRequestFocus={handleRequestFocus}
              onInputActiveChange={handleInputActiveChange}
              renderExtraDictTab={extraDicts.renderExtraDictTab}
            />
          ) : (
            <div className="wp-idle-state">等待划词查词…</div>
          )}
        </div>
      </div>

      {showFooter ? (
        <footer ref={footerRef} className="wp-footer">
          <div
            className="wp-seg-control"
            role="tablist"
            aria-label={UI_COPY.a11y.dictionarySources}
            onKeyDown={(e) => handleRovingKeyDown(e.currentTarget, e, '[role="tab"]:not(:disabled)', "horizontal", true)}
          >
            {allTabs.map((tab) => {
              const active = tab.id === effectiveTabId;
              return (
                <button
                  key={tab.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  className={`wp-seg-btn${active ? " is-active" : ""}`}
                  onClick={() => extraDicts.handleSelectTab(tab.id)}
                >
                  {tab.label}
                </button>
              );
            })}
          </div>
        </footer>
      ) : null}
    </div>
  );
}
