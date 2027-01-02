import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App.tsx";
import { FlashcardReviewWindow } from "./components/FlashcardReviewWindow/index.ts";
import { SelectionPill } from "./components/SelectionPill/index.ts";
import { SettingsWindow } from "./components/SettingsWindow/index.ts";
import { WordPopover } from "./components/WordPopover/index.ts";
import { isTauriRuntime } from "./domain/windowAppearance.ts";

const windowView =
  typeof window !== "undefined" ? new URLSearchParams(window.location.search).get("view") : null;

if (typeof document !== "undefined") {
  document.documentElement.dataset.runtime = isTauriRuntime() ? "tauri" : "web";
  if (
    windowView === "selection-pill" ||
    windowView === "word-popover" ||
    windowView === "settings" ||
    windowView === "flashcard-review"
  ) {
    document.documentElement.dataset.windowView = windowView;
  }
}

const rootEl = document.getElementById("root");
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      {windowView === "selection-pill" ? (
        <SelectionPill />
      ) : windowView === "word-popover" ? (
        <WordPopover />
      ) : windowView === "settings" ? (
        <SettingsWindow />
      ) : windowView === "flashcard-review" ? (
        <FlashcardReviewWindow />
      ) : (
        <App />
      )}
    </StrictMode>,
  );
}
