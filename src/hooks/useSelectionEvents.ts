import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef } from "react";
import type { HistoryEntry } from "../components/SettingsDrawer/index.ts";
import type { ActionId, ProviderId } from "../domain/types.ts";
import { isTauriRuntime } from "../domain/windowAppearance.ts";
import type {
  SelectionMode,
  WordLookupEntry,
  WordLookupTriggerEvent,
} from "../domain/wordLookup.ts";
import type { StartAnalysisArgs } from "./useAnalysisStream.ts";
import type { StartWordLookupArgs } from "./useWordLookup.ts";

export interface SelectionCapturedEvent {
  readonly text: string;
  readonly hotkey: string;
  readonly latencyMs: number;
}

export interface SelectionErrorEvent {
  readonly code: string;
  readonly message: string;
  readonly hotkey: string;
}

export interface AnalysisSnapshotArgs {
  readonly sourceText: string;
  readonly rawJson: string;
  readonly latencyMs: number;
  readonly actionId?: ActionId;
}

export interface UseSelectionEventsOptions {
  readonly selectedProviderId: ProviderId | null;
  readonly selectedActionId: ActionId | null;
  readonly onCaptureError: (error: SelectionErrorEvent | null) => void;
  readonly onChangeView: (view: SelectionMode) => void;
  readonly onSetSentence: (text: string) => void;
  readonly onSetWordQuery: (word: string) => void;
  readonly startAnalysis: (args: StartAnalysisArgs) => Promise<void>;
  readonly loadAnalysisSnapshot: (args: AnalysisSnapshotArgs) => void;
  readonly startWordLookup: (args: StartWordLookupArgs) => Promise<void>;
  readonly loadWordHistoryEntry: (entry: WordLookupEntry) => Promise<void>;
}

export interface UseSelectionEventsResult {
  readonly handleAnalyzeClipboard: () => Promise<void>;
}

export function useSelectionEvents({
  selectedProviderId,
  selectedActionId,
  onCaptureError,
  onChangeView,
  onSetSentence,
  onSetWordQuery,
  startAnalysis,
  loadAnalysisSnapshot,
  startWordLookup,
  loadWordHistoryEntry,
}: UseSelectionEventsOptions): UseSelectionEventsResult {
  const selectedProviderRef = useRef(selectedProviderId);
  selectedProviderRef.current = selectedProviderId;
  const selectedActionRef = useRef(selectedActionId);
  selectedActionRef.current = selectedActionId;

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let unlistenCaptured: (() => void) | null = null;
    let unlistenWordLookup: (() => void) | null = null;
    let unlistenError: (() => void) | null = null;
    let unlistenOcrPermission: (() => void) | null = null;
    let unlistenSelectHistory: (() => void) | null = null;
    let unlistenSelectWord: (() => void) | null = null;
    let active = true;

    void listen<SelectionCapturedEvent>("selection://captured", (event) => {
      const capturedText = event.payload?.text?.trim();
      if (!capturedText) {
        return;
      }
      onCaptureError(null);
      onChangeView("grammar");
      onSetSentence(capturedText);
      const providerId = selectedProviderRef.current;
      const actionId = selectedActionRef.current;
      if (providerId && actionId) {
        void startAnalysis({ sourceText: capturedText, providerId, actionId });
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
      onCaptureError(null);
      onChangeView("word");
      onSetWordQuery(word);
      void startWordLookup({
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
        onCaptureError(event.payload);
      }
    }).then((fn) => {
      if (active) {
        unlistenError = fn;
      } else {
        fn();
      }
    });

    void listen<{ message?: string; hotkey?: string }>(
      "ocr://permission-required",
      (event) => {
        const message =
          event.payload?.message?.trim() ||
          "Screen Recording permission is required for OCR capture. Grant access in System Settings and relaunch.";
        onCaptureError({
          code: "ocr-permission-required",
          hotkey: event.payload?.hotkey ?? "Alt+S",
          message,
        });
      },
    ).then((fn) => {
      if (active) {
        unlistenOcrPermission = fn;
      } else {
        fn();
      }
    });

    void listen<HistoryEntry>("settings://select-history", (event) => {
      const entry = event.payload;
      if (!entry) {
        return;
      }
      onChangeView("grammar");
      onSetSentence(entry.sourceText);
      loadAnalysisSnapshot({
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
      onChangeView("word");
      onSetWordQuery(entry.word);
      void loadWordHistoryEntry(entry);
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
      unlistenOcrPermission?.();
      unlistenSelectHistory?.();
      unlistenSelectWord?.();
    };
  }, [
    loadAnalysisSnapshot,
    loadWordHistoryEntry,
    onCaptureError,
    onChangeView,
    onSetSentence,
    onSetWordQuery,
    startAnalysis,
    startWordLookup,
  ]);

  const handleAnalyzeClipboard = useCallback(async () => {
    try {
      const raw = isTauriRuntime()
        ? await invoke<string | null>("read_clipboard_text")
        : await navigator.clipboard.readText();
      const text = raw?.trim() ?? "";
      if (!text) {
        onCaptureError({
          code: "clipboard-empty",
          hotkey: "Clipboard",
          message:
            "当前剪贴板为空（Clipboard is empty）。请先复制英文句子，或直接在上方输入框粘贴。",
        });
        return;
      }
      onCaptureError(null);
      onChangeView("grammar");
      onSetSentence(text);
      const providerId = selectedProviderRef.current;
      const actionId = selectedActionRef.current;
      if (providerId && actionId) {
        void startAnalysis({ sourceText: text, providerId, actionId });
      }
    } catch (err) {
      onCaptureError({
        code: "clipboard-read-failed",
        hotkey: "Clipboard",
        message: `读取剪贴板失败（${err instanceof Error ? err.message : String(err)}），请直接粘贴到上方输入框。`,
      });
    }
  }, [onCaptureError, onChangeView, onSetSentence, startAnalysis]);

  return { handleAnalyzeClipboard };
}
