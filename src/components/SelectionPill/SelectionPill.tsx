import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import { probeNativeGlassSupport } from "../../domain/windowAppearance.ts";
import type { SelectionMode } from "../../domain/wordLookup.ts";
import "../../styles/tokens.css";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

interface PillActionSpec {
  readonly mode: SelectionMode;
  readonly label: string;
  readonly renderIcon: () => ReactNode;
}

const PILL_ACTIONS: readonly PillActionSpec[] = [
  {
    mode: "word",
    label: UI_COPY.pillWord,
    renderIcon: () => (
      <svg width="15" height="15" viewBox="0 0 20 20" fill="none" aria-hidden="true">
        <circle cx="9" cy="9" r="5.5" stroke="currentColor" strokeWidth="1.6" />
        <path
          d="M13.2 13.2L17 17"
          stroke="currentColor"
          strokeWidth="1.7"
          strokeLinecap="round"
        />
        <path
          d="M7 8.5h4M7 10.7h2.6"
          stroke="currentColor"
          strokeWidth="1.4"
          strokeLinecap="round"
        />
      </svg>
    ),
  },
  {
    mode: "grammar",
    label: UI_COPY.pillGrammar,
    renderIcon: () => (
      <svg width="15" height="15" viewBox="0 0 20 20" fill="none" aria-hidden="true">
        <path
          d="M4 5.5h5.5M4 10h12M4 14.5h8.5"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
        />
        <path
          d="M12.5 5.5h3.5v4.5M14.5 14.5h1.5"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinecap="round"
          strokeLinejoin="round"
          opacity="0.65"
        />
        <circle cx="12.5" cy="5.5" r="1.4" fill="currentColor" />
      </svg>
    ),
  },
];

interface PillPointerPayload {
  readonly inside: boolean;
  readonly x: number;
  readonly y: number;
}

function parseRecommendedMode(payload: unknown): SelectionMode | null {
  if (typeof payload !== "object" || payload === null) {
    return null;
  }
  const record = payload as Record<string, unknown>;
  const hasPreview =
    typeof record.previewText === "string" && record.previewText.trim().length > 0;
  if (!hasPreview) {
    return null;
  }
  if (record.recommendedMode === "word") {
    return "word";
  }
  if (record.recommendedMode === "grammar") {
    return "grammar";
  }
  return null;
}

function parsePointerPayload(payload: unknown): PillPointerPayload | null {
  if (typeof payload !== "object" || payload === null) {
    return null;
  }
  const record = payload as Record<string, unknown>;
  if (
    typeof record.inside !== "boolean" ||
    typeof record.x !== "number" ||
    typeof record.y !== "number"
  ) {
    return null;
  }
  return { inside: record.inside, x: record.x, y: record.y };
}

export function SelectionPill() {
  const [recommendedMode, setRecommendedMode] = useState<SelectionMode | null>(null);
  const [hoveredMode, setHoveredMode] = useState<SelectionMode | null>(null);

  useEffect(() => {
    void probeNativeGlassSupport();
  }, []);

  const resetInteractionState = useCallback(() => {
    setHoveredMode(null);
    if (typeof document !== "undefined" && document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
  }, []);

  const handleConfirm = useCallback(
    (mode: SelectionMode) => {
      resetInteractionState();
      if (!isTauriRuntime()) {
        return;
      }
      void invoke("confirm_selection_pill", { mode }).catch(() => {});
    },
    [resetInteractionState],
  );

  const handleDismiss = useCallback(() => {
    resetInteractionState();
    if (!isTauriRuntime()) {
      return;
    }
    void invoke("dismiss_selection_pill").catch(() => {});
  }, [resetInteractionState]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return undefined;
    }
    let active = true;
    let unlistenCandidate: (() => void) | null = null;
    let unlistenPointer: (() => void) | null = null;

    void listen<unknown>("selection://candidate", (event) => {
      resetInteractionState();
      setRecommendedMode(parseRecommendedMode(event.payload));
    })
      .then((fn) => {
        if (active) {
          unlistenCandidate = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});

    void listen<unknown>("selection-pill://pointer", (event) => {
      const payload = parsePointerPayload(event.payload);
      if (!payload || !payload.inside) {
        setHoveredMode(null);
        return;
      }
      const hit =
        typeof document !== "undefined" && typeof document.elementFromPoint === "function"
          ? document.elementFromPoint(payload.x, payload.y)
          : null;
      const actionEl = hit?.closest<HTMLElement>(".selection-pill-action") ?? null;
      const mode = actionEl?.dataset.mode;
      if (mode === "word" || mode === "grammar") {
        setHoveredMode(mode);
      } else {
        setHoveredMode(null);
      }
    })
      .then((fn) => {
        if (active) {
          unlistenPointer = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      unlistenCandidate?.();
      unlistenPointer?.();
    };
  }, [resetInteractionState]);

  return (
    <div className="selection-pill-root">
      <div
        className={`selection-pill${hoveredMode !== null ? " has-hover" : ""}`}
        role="toolbar"
        aria-label={UI_COPY.a11y.selectionActions}
      >
        {PILL_ACTIONS.map((action) => (
          <button
            key={action.mode}
            type="button"
            className={`selection-pill-action${recommendedMode === action.mode ? " is-recommended" : ""}${hoveredMode === action.mode ? " is-hovered" : ""}`}
            data-mode={action.mode}
            aria-label={action.label}
            onMouseEnter={() => setHoveredMode(action.mode)}
            onMouseLeave={() => setHoveredMode((curr) => (curr === action.mode ? null : curr))}
            onClick={() => handleConfirm(action.mode)}
          >
            {action.renderIcon()}
            <span className="selection-pill-label">{action.label}</span>
          </button>
        ))}
        <span className="selection-pill-divider" aria-hidden="true" />
        <button
          type="button"
          className="selection-pill-dismiss"
          aria-label={UI_COPY.a11y.dismissSelectionPopup}
          onClick={handleDismiss}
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
  );
}
