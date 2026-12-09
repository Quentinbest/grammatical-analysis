import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import type { SelectionMode } from "../../domain/wordLookup.ts";
import "../../styles/tokens.css";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

interface ParsedCandidate {
  readonly previewText: string | null;
  readonly recommendedMode: SelectionMode;
}

function parseCandidatePayload(payload: unknown): ParsedCandidate {
  if (typeof payload === "string" && payload.trim().length > 0) {
    return { previewText: payload.trim(), recommendedMode: "grammar" };
  }
  if (typeof payload === "object" && payload !== null) {
    let previewText: string | null = null;
    if ("previewText" in payload && typeof payload.previewText === "string") {
      const trimmed = payload.previewText.trim();
      if (trimmed.length > 0) {
        previewText = trimmed;
      }
    } else if ("text" in payload && typeof payload.text === "string") {
      const trimmed = payload.text.trim();
      if (trimmed.length > 0) {
        previewText = trimmed;
      }
    }
    const recommendedMode: SelectionMode =
      "recommendedMode" in payload && payload.recommendedMode === "word" ? "word" : "grammar";
    return { previewText, recommendedMode };
  }
  return { previewText: null, recommendedMode: "grammar" };
}

export function SelectionPill() {
  const [previewText, setPreviewText] = useState<string | null>(null);
  const [recommendedMode, setRecommendedMode] = useState<SelectionMode>("grammar");

  const handleConfirm = useCallback((mode: SelectionMode) => {
    if (!isTauriRuntime()) {
      return;
    }
    void invoke("confirm_selection_pill", { mode }).catch(() => {});
  }, []);

  const handleDismiss = useCallback(() => {
    if (!isTauriRuntime()) {
      return;
    }
    void invoke("dismiss_selection_pill").catch(() => {});
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        handleDismiss();
      } else if (event.key === "Enter") {
        handleConfirm(recommendedMode);
      } else if (event.key === "1") {
        handleConfirm("word");
      } else if (event.key === "2") {
        handleConfirm("grammar");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleConfirm, handleDismiss, recommendedMode]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return undefined;
    }
    let active = true;
    let unlisten: (() => void) | null = null;

    void listen<unknown>("selection://candidate", (event) => {
      const parsed = parseCandidatePayload(event.payload);
      setPreviewText(parsed.previewText);
      setRecommendedMode(parsed.recommendedMode);
    })
      .then((fn) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  return (
    <div className="selection-pill-root">
      <div className="selection-pill" role="toolbar" aria-label="Selection actions">
        <button
          type="button"
          className={`selection-pill-action${recommendedMode === "word" ? " is-recommended" : ""}`}
          data-mode="word"
          title={previewText ? `词语释义：${previewText}` : "查询选中英文词语释义"}
          onClick={() => handleConfirm("word")}
        >
          <svg width="13" height="13" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <path
              d="M3 2.5h7.5a2 2 0 0 1 2 2v9H5a2 2 0 0 0-2 2v-13Z"
              stroke="currentColor"
              strokeWidth="1.4"
              strokeLinejoin="round"
            />
            <path
              d="M5.5 6h4.5M5.5 8.8h3.2"
              stroke="currentColor"
              strokeWidth="1.4"
              strokeLinecap="round"
            />
          </svg>
          <span className="selection-pill-label">词语释义</span>
        </button>
        <span className="selection-pill-divider" aria-hidden="true" />
        <button
          type="button"
          className={`selection-pill-action${recommendedMode === "grammar" ? " is-recommended" : ""}`}
          data-mode="grammar"
          title={previewText ? `句型分析：${previewText}` : "分析选中英文句型"}
          onClick={() => handleConfirm("grammar")}
        >
          <svg width="13" height="13" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <path
              d="M5.2 2.5H3.3v11h1.9M10.8 2.5h1.9v11h-1.9M6.2 8h3.6"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
          <span className="selection-pill-label">句型分析</span>
        </button>
        <button
          type="button"
          className="selection-pill-dismiss"
          aria-label="Dismiss selection popup"
          title="关闭"
          onClick={handleDismiss}
        >
          ×
        </button>
      </div>
    </div>
  );
}
