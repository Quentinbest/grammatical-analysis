import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef } from "react";
import type { HistoryEntry } from "../components/SettingsDrawer/index.ts";
import {
  type ActionId,
  type CustomAction,
  type ProviderConfig,
  type ProviderId,
  isProviderId,
} from "../domain/types.ts";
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

export type PendingDeepLinkPayload =
  | {
      readonly kind: "analyze";
      readonly payload: SelectionCapturedEvent;
    }
  | {
      readonly kind: "lookup";
      readonly payload: WordLookupTriggerEvent;
    };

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
  readonly providersCount?: number;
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

const PROVIDER_NOT_CONFIGURED_MESSAGE =
  "尚未配置可用的模型 Provider，请先在「设置」中添加并配置 API Key 或本地 Ollama 后再开始分析。";

export function useSelectionEvents({
  selectedProviderId,
  selectedActionId,
  providersCount,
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
  const providersCountRef = useRef(providersCount);
  providersCountRef.current = providersCount;
  const claimedDeepLinksRef = useRef(false);
  const deferredDeepLinksRef = useRef<PendingDeepLinkPayload[]>([]);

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

    const dispatchCaptured = (
      payload: SelectionCapturedEvent | undefined,
      override?: {
        readonly providerId: ProviderId | null;
        readonly actionId: ActionId | null;
        readonly providersEmpty: boolean;
      },
    ) => {
      const capturedText = payload?.text?.trim();
      if (!capturedText) {
        return;
      }
      onChangeView("grammar");
      onSetSentence(capturedText);
      const providerId = override ? override.providerId : selectedProviderRef.current;
      const actionId = override ? override.actionId : selectedActionRef.current;
      const providersEmpty = override
        ? override.providersEmpty
        : providersCountRef.current === 0;
      if (providersEmpty || !providerId || !actionId) {
        onCaptureError({
          code: "provider-not-configured",
          hotkey: payload?.hotkey || "DeepLink",
          message: PROVIDER_NOT_CONFIGURED_MESSAGE,
        });
        return;
      }
      onCaptureError(null);
      void startAnalysis({ sourceText: capturedText, providerId, actionId });
    };

    const dispatchWordLookup = (
      payload: WordLookupTriggerEvent | undefined,
      providerIdOverride?: ProviderId | null,
    ) => {
      const word = payload?.word?.trim();
      if (!word) {
        return;
      }
      onCaptureError(null);
      onChangeView("word");
      onSetWordQuery(word);
      void startWordLookup({
        word,
        contextSentence: payload?.contextSentence ?? null,
        sourceApp: payload?.sourceApp ?? null,
        providerId:
          providerIdOverride !== undefined ? providerIdOverride : selectedProviderRef.current,
      });
    };

    const capturedPromise = listen<SelectionCapturedEvent>("selection://captured", (event) => {
      dispatchCaptured(event.payload);
    }).then((fn) => {
      if (active) {
        unlistenCaptured = fn;
      } else {
        fn();
      }
    });

    const wordLookupPromise = listen<WordLookupTriggerEvent>("selection://word-lookup", (event) => {
      dispatchWordLookup(event.payload);
    }).then((fn) => {
      if (active) {
        unlistenWordLookup = fn;
      } else {
        fn();
      }
    });

    const errorPromise = listen<SelectionErrorEvent>("selection://error", (event) => {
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

    const ocrPermissionPromise = listen<{ message?: string; hotkey?: string }>(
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

    const selectHistoryPromise = listen<HistoryEntry>("settings://select-history", (event) => {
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

    const selectWordPromise = listen<WordLookupEntry>("settings://select-word-lookup", (event) => {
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

    if (!claimedDeepLinksRef.current) {
      let hydratedProviders: readonly ProviderConfig[] | null = null;
      let hydratedProviderId: ProviderId | null = null;
      let hydratedActionId: ActionId | null = null;

      const listenersReady = Promise.all([
        capturedPromise,
        wordLookupPromise,
        errorPromise,
        ocrPermissionPromise,
        selectHistoryPromise,
        selectWordPromise,
      ]);

      let bootstrapSucceeded = false;
      const bootstrapReady = Promise.all([
        invoke<ProviderConfig[]>("list_providers"),
        invoke<CustomAction[]>("list_actions"),
        invoke<string | null>("get_selected_provider_id").catch(() => null),
      ]).then(([loadedProviders, loadedActions, savedProviderId]) => {
        if (!Array.isArray(loadedProviders)) {
          return;
        }
        bootstrapSucceeded = true;
        hydratedProviders = loadedProviders;
        const persistedProvider =
          savedProviderId && isProviderId(savedProviderId)
            ? loadedProviders.find((p) => p.id === savedProviderId)
            : undefined;
        hydratedProviderId = persistedProvider?.id ?? loadedProviders[0]?.id ?? null;
        hydratedActionId =
          Array.isArray(loadedActions) && loadedActions[0]
            ? loadedActions[0].id
            : selectedActionRef.current;
      });

      void Promise.allSettled([listenersReady, bootstrapReady]).finally(() => {
        if (!active || claimedDeepLinksRef.current) {
          return;
        }
        claimedDeepLinksRef.current = true;
        void invoke<PendingDeepLinkPayload[]>("claim_pending_deep_links", {
          windowLabel: "main",
        })
          .then((pending) => {
            if (!active || !Array.isArray(pending) || pending.length === 0) {
              return;
            }
            const providersEmpty =
              hydratedProviders !== null
                ? hydratedProviders.length === 0
                : providersCountRef.current === 0;
            const effectiveProviderId =
              hydratedProviders !== null ? hydratedProviderId : selectedProviderRef.current;
            const effectiveActionId =
              hydratedProviders !== null ? hydratedActionId : selectedActionRef.current;

            if (!bootstrapSucceeded && !effectiveProviderId) {
              deferredDeepLinksRef.current = [...deferredDeepLinksRef.current, ...pending];
              return;
            }

            for (const item of pending) {
              if (item.kind === "analyze") {
                dispatchCaptured(item.payload, {
                  providerId: effectiveProviderId,
                  actionId: effectiveActionId,
                  providersEmpty,
                });
              } else if (item.kind === "lookup") {
                dispatchWordLookup(item.payload, effectiveProviderId);
              }
            }
          })
          .catch(() => {});
      });
    }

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

  useEffect(() => {
    if (!selectedProviderId || deferredDeepLinksRef.current.length === 0) {
      return;
    }
    const pending = deferredDeepLinksRef.current;
    deferredDeepLinksRef.current = [];
    for (const item of pending) {
      if (item.kind === "analyze") {
        const text = item.payload?.text?.trim();
        if (!text) continue;
        onChangeView("grammar");
        onSetSentence(text);
        if (selectedActionId) {
          onCaptureError(null);
          void startAnalysis({
            sourceText: text,
            providerId: selectedProviderId,
            actionId: selectedActionId,
          });
        }
      } else if (item.kind === "lookup") {
        const word = item.payload?.word?.trim();
        if (!word) continue;
        onCaptureError(null);
        onChangeView("word");
        onSetWordQuery(word);
        void startWordLookup({
          word,
          contextSentence: item.payload?.contextSentence ?? null,
          sourceApp: item.payload?.sourceApp ?? null,
          providerId: selectedProviderId,
        });
      }
    }
  }, [
    onCaptureError,
    onChangeView,
    onSetSentence,
    onSetWordQuery,
    selectedActionId,
    selectedProviderId,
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
