import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type MouseEvent, useCallback, useEffect, useRef } from "react";
import type { WordLookupTriggerEvent } from "../../domain/wordLookup.ts";
import { useExtraDictTabs } from "../../hooks/useExtraDictTabs.tsx";
import { useWordLookup } from "../../hooks/useWordLookup.ts";
import type { WordDictTabItem } from "../WordLookupCard/index.ts";
import { WordPopoverContent } from "./WordPopoverContent.tsx";
import "../../styles/tokens.css";
import "./WordPopover.css";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function WordPopover() {
  const scrollBodyRef = useRef<HTMLDivElement | null>(null);
  const wordLookup = useWordLookup({ requestIdPrefix: "wp-req-" });

  useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.dataset.runtime = isTauriRuntime() ? "tauri" : "web";
    }
  }, []);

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
        providerId: null,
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
  }, [wordLookup.reset, wordLookup.start]);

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

  const activeWord = wordLookup.state.kind === "active" ? wordLookup.state.word : null;
  const activeRequestId = wordLookup.state.kind === "active" ? wordLookup.state.requestId : null;

  const extraDicts = useExtraDictTabs({
    word: activeWord,
    theme: "oxford-navy",
    surface: "glass",
    onNavigateWord: (nextWord) => {
      void wordLookup.start({
        word: nextWord,
        contextSentence: null,
        sourceApp: null,
        providerId: null,
        expectLlm: true,
      });
    },
  });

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

  const handleShellMouseUp = useCallback(() => {
    const selectedText = window.getSelection()?.toString().trim() ?? "";
    if (selectedText.length > 0 && isTauriRuntime()) {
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
    <div className="wp-shell" onMouseUp={handleShellMouseUp}>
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
            onSpeak={handleSpeak}
            onRetryLlm={() => {
              if (wordLookup.state.kind === "active") {
                void wordLookup.start({
                  word: wordLookup.state.word,
                  contextSentence: wordLookup.state.contextSentence,
                  sourceApp: wordLookup.state.sourceApp,
                  providerId: null,
                  expectLlm: true,
                  forceRefresh: true,
                });
              }
            }}
            onDownloadDict={() => void wordLookup.downloadDictionary()}
            onAnalyzeContextSentence={handleAnalyzeSentence}
            onSubmitManualContext={(manualSentence) => {
              if (wordLookup.state.kind === "active") {
                void wordLookup.start({
                  word: wordLookup.state.word,
                  contextSentence: manualSentence,
                  sourceApp: wordLookup.state.sourceApp,
                  providerId: null,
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
