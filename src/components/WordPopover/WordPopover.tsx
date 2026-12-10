import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { type CardTheme, DEFAULT_THEME, isCardTheme } from "../../domain/themes.ts";
import type { WordLookupTriggerEvent } from "../../domain/wordLookup.ts";
import { useExtraDictTabs } from "../../hooks/useExtraDictTabs.tsx";
import { useWordLookup } from "../../hooks/useWordLookup.ts";
import { WordLookupCard } from "../WordLookupCard/index.ts";
import "../../styles/tokens.css";

const THEME_STORAGE_KEY = "ga.cardTheme";

function readStoredTheme(): CardTheme {
  try {
    const raw = window.localStorage.getItem(THEME_STORAGE_KEY);
    return isCardTheme(raw) ? raw : DEFAULT_THEME;
  } catch {
    return DEFAULT_THEME;
  }
}

export function WordPopover() {
  const [theme, setTheme] = useState<CardTheme>(readStoredTheme);
  const wordLookup = useWordLookup();

  useEffect(() => {
    document.documentElement.setAttribute("data-card-theme", theme);
  }, [theme]);

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === THEME_STORAGE_KEY && isCardTheme(event.newValue)) {
        setTheme(event.newValue);
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
      void listen<WordLookupTriggerEvent>("selection://word-lookup", (event) => {
        if (!active || !event.payload?.word) {
          return;
        }
        setTheme(readStoredTheme());
        void wordLookup.start({
          word: event.payload.word,
          contextSentence: event.payload.contextSentence,
          sourceApp: event.payload.sourceApp,
          providerId: null,
          expectLlm: true,
        });
      }).then((fn) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      });
    }
    return () => {
      active = false;
      unlisten?.();
    };
  }, [wordLookup.start]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        void invoke("dismiss_word_popover").catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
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
  const extraDicts = useExtraDictTabs({
    word: activeWord,
    theme,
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

  return (
    <div
      style={{
        boxSizing: "border-box",
        width: "100%",
        padding: "10px 12px",
        minHeight: "100vh",
        background: "var(--page-bg)",
        color: "var(--text-main)",
        fontFamily: "var(--font-ui)",
      }}
    >
      <div
        style={{
          display: "flex",
          justifyContent: "flex-end",
          marginBottom: "6px",
        }}
      >
        <button
          type="button"
          className="word-inline-btn"
          aria-label="Close lookup popover"
          onClick={() => void invoke("dismiss_word_popover").catch(() => {})}
        >
          × Esc
        </button>
      </div>
      {wordLookup.state.kind === "active" ? (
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
          extraDictTabs={extraDicts.extraDictTabs}
          activeDictTabId={extraDicts.activeTabId}
          onSelectDictTab={extraDicts.handleSelectTab}
          renderExtraDictTab={extraDicts.renderExtraDictTab}
        />
      ) : (
        <div className="empty-state">等待划词查词…</div>
      )}
    </div>
  );
}
