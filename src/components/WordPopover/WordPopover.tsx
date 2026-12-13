import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type MouseEvent, useCallback, useEffect, useRef, useState } from "react";
import { isProviderId, type ProviderId } from "../../domain/types.ts";
import type { WordLookupTriggerEvent } from "../../domain/wordLookup.ts";
import { useExtraDictTabs } from "../../hooks/useExtraDictTabs.tsx";
import { useHeuristicGlossMode } from "../../hooks/useHeuristicGlossMode.ts";
import { useWordLookup } from "../../hooks/useWordLookup.ts";
import type { WordDictTabItem } from "../WordLookupCard/index.ts";
import { WordPopoverContent } from "./WordPopoverContent.tsx";
import "../../styles/tokens.css";
import "./WordPopover.css";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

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

function normalizeProviderId(raw: string | null | undefined): ProviderId | null {
  const trimmed = raw?.trim();
  return trimmed && isProviderId(trimmed) ? trimmed : null;
}

export function WordPopover() {
  const shellRef = useRef<HTMLDivElement | null>(null);
  const scrollBodyRef = useRef<HTMLDivElement | null>(null);
  const shadowDragStartRef = useRef<{ x: number; y: number } | null>(null);
  const wordLookup = useWordLookup({ requestIdPrefix: "wp-req-" });
  const { enabled: heuristicGlossMode } = useHeuristicGlossMode();
  const [selectedProviderId, setSelectedProviderId] = useState<ProviderId | null>(null);
  const selectedProviderIdRef = useRef<ProviderId | null>(null);
  selectedProviderIdRef.current = selectedProviderId;

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    let unlistenPrefs: (() => void) | null = null;

    void invoke<string | null>("get_selected_provider_id")
      .then((id) => {
        if (active) {
          const normalized = normalizeProviderId(id);
          selectedProviderIdRef.current = normalized;
          setSelectedProviderId(normalized);
        }
      })
      .catch(() => {});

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

    void listen<WordLookupTriggerEvent>("selection://word-lookup", (event) => {
      if (!active || !event.payload?.word) {
        return;
      }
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

    void listen("word-popover://dismissed", () => {
      if (active) {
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
      if (event.key === "Escape") {
        void invoke("dismiss_word_popover").catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const handleRequestFocus = useCallback(() => {
    if (isTauriRuntime()) {
      void invoke("focus_word_popover").catch(() => {});
    }
  }, []);

  const handleSpeak = useCallback((text: string) => {
    if (typeof window === "undefined" || !("speechSynthesis" in window)) {
      return;
    }
    window.speechSynthesis.cancel();
    const utterance = new SpeechSynthesisUtterance(text);
    utterance.lang = "en-US";
    window.speechSynthesis.speak(utterance);
  }, []);

  const handleAnalyzeSentence = useCallback((sentence: string) => {
    void invoke("handoff_sentence_to_main", { sentence }).catch(() => {});
  }, []);

  useEffect(() => {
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

  const lookupCount =
    wordLookup.state.kind === "active" &&
    wordLookup.state.lookupCount !== null &&
    wordLookup.state.lookupCount > 0
      ? wordLookup.state.lookupCount
      : null;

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
          {lookupCount !== null ? `已查 ${lookupCount} 次` : ""}
        </span>
        <span className="wp-drag-pill" aria-hidden="true" />
        <button
          type="button"
          className="wp-close-btn"
          aria-label="Close lookup popover"
          title="关闭 (Esc)"
          onClick={() => void invoke("dismiss_word_popover").catch(() => {})}
        >
          ×
        </button>
      </div>

      <div ref={scrollBodyRef} className="wp-scroll">
        {wordLookup.state.kind === "active" ? (
          <WordPopoverContent
            key={wordLookup.state.requestId}
            state={wordLookup.state}
            dictStatus={wordLookup.dictStatus}
            activeDictTabId={effectiveTabId}
            heuristicGlossMode={heuristicGlossMode}
            providerId={selectedProviderId}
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
            renderExtraDictTab={extraDicts.renderExtraDictTab}
          />
        ) : (
          <div className="wp-idle-state">等待划词查词…</div>
        )}
      </div>

      {wordLookup.state.kind === "active" ? (
        <footer className="wp-footer">
          <div className="wp-seg-control" role="tablist" aria-label="Dictionary sources">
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
