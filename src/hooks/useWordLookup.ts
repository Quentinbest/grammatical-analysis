import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import type { ProviderId } from "../domain/types.ts";
import {
  type DictStatus,
  type FallbackWordContextCard,
  type OfflineLookupOutcome,
  type PreviousWordLookup,
  type WordContextCard,
  type WordLookupEntry,
  type WordLookupStreamEvent,
  parseWordContextCard,
} from "../domain/wordLookup.ts";

export interface RunWordLookupParams {
  readonly requestId: string;
  readonly word: string;
  readonly contextSentence: string | null;
  readonly sourceApp: string | null;
  readonly providerId: ProviderId | null;
  readonly forceRefresh?: boolean;
}

export interface WordLookupTransport {
  readonly runWordLookup: (
    params: RunWordLookupParams,
    onEvent: (event: WordLookupStreamEvent) => void,
  ) => Promise<void>;
  readonly cancelWordLookup: (requestId: string) => Promise<void>;
  readonly getDictionaryStatus: () => Promise<DictStatus>;
  readonly lookupOfflineWord: (word: string) => Promise<OfflineLookupOutcome>;
  readonly downloadDictionary: () => Promise<DictStatus>;
}

export type WordLlmState =
  | { readonly kind: "idle" }
  | { readonly kind: "streaming"; readonly streamedText: string }
  | {
      readonly kind: "ready";
      readonly card: WordContextCard;
      readonly rawJson: string;
      readonly latencyMs: number;
      readonly cached?: boolean;
      readonly modelLabel?: string;
    }
  | {
      readonly kind: "fallback";
      readonly card: FallbackWordContextCard;
      readonly rawJson: string;
      readonly latencyMs: number;
    }
  | { readonly kind: "error"; readonly code: string; readonly message: string };

export type WordLookupState =
  | { readonly kind: "idle" }
  | {
      readonly kind: "active";
      readonly requestId: string;
      readonly word: string;
      readonly contextSentence: string | null;
      readonly sourceApp: string | null;
      readonly offline: OfflineLookupOutcome | null;
      readonly lookupCount: number | null;
      readonly previousLookup: PreviousWordLookup | null;
      readonly llm: WordLlmState;
    };

export interface StartWordLookupArgs {
  readonly word: string;
  readonly contextSentence?: string | null;
  readonly sourceApp?: string | null;
  readonly providerId: ProviderId | null;
  readonly expectLlm?: boolean;
  readonly forceRefresh?: boolean;
}

export interface UseWordLookupOptions {
  readonly transport?: WordLookupTransport;
  readonly onLookupRecorded?: () => void;
  readonly requestIdPrefix?: string;
}

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const DEFAULT_WORD_TRANSPORT: WordLookupTransport = {
  async runWordLookup(params, onEvent) {
    const channel = new Channel<WordLookupStreamEvent>();
    channel.onmessage = onEvent;
    await invoke("run_word_lookup", {
      request: params,
      channel,
    });
  },
  async cancelWordLookup(requestId) {
    await invoke("cancel_word_lookup", { requestId });
  },
  async getDictionaryStatus() {
    return invoke<DictStatus>("get_dictionary_status");
  },
  async lookupOfflineWord(word) {
    return invoke<OfflineLookupOutcome>("lookup_offline_word", { word });
  },
  async downloadDictionary() {
    return invoke<DictStatus>("download_dictionary");
  },
};

export function useWordLookup(options: UseWordLookupOptions = {}) {
  const transport = options.transport ?? DEFAULT_WORD_TRANSPORT;
  const requestIdPrefix = options.requestIdPrefix ?? "word-req-";
  const onRecordedRef = useRef(options.onLookupRecorded);
  onRecordedRef.current = options.onLookupRecorded;

  const [state, setState] = useState<WordLookupState>({ kind: "idle" });
  const [dictStatus, setDictStatus] = useState<DictStatus>({ kind: "missing" });
  const activeRequestIdRef = useRef<string | null>(null);
  const latestActiveRef = useRef<{ requestId: string; word: string } | null>(null);
  const counterRef = useRef(0);

  useEffect(() => {
    if (!isTauriRuntime() && !options.transport) {
      return;
    }
    let active = true;
    void transport
      .getDictionaryStatus()
      .then((status) => {
        if (active) {
          setDictStatus(status);
        }
      })
      .catch(() => {});

    let unlisten: (() => void) | null = null;
    if (isTauriRuntime()) {
      void listen<DictStatus>("dict://download-progress", (event) => {
        if (active && event.payload) {
          setDictStatus(event.payload);
        }
      })
        .then((fn) => {
          if (active) {
            unlisten = fn;
          } else {
            fn();
          }
        })
        .catch(() => {});
    }

    return () => {
      active = false;
      unlisten?.();
    };
  }, [options.transport, transport]);

  const start = useCallback(
    async ({
      word,
      contextSentence = null,
      sourceApp = null,
      providerId,
      expectLlm,
      forceRefresh = false,
    }: StartWordLookupArgs) => {
      const trimmed = word.trim();
      if (trimmed.length === 0) {
        return;
      }

      const prevId = activeRequestIdRef.current;
      if (prevId !== null) {
        activeRequestIdRef.current = null;
        void transport.cancelWordLookup(prevId).catch(() => {});
      }

      counterRef.current += 1;
      const requestId = `${requestIdPrefix}${counterRef.current}`;
      activeRequestIdRef.current = requestId;
      latestActiveRef.current = { requestId, word: trimmed };
      let receivedOffline = false;
      let receivedTerminal = false;

      setState({
        kind: "active",
        requestId,
        word: trimmed,
        contextSentence: contextSentence?.trim() ? contextSentence.trim() : null,
        sourceApp: sourceApp?.trim() ? sourceApp.trim() : null,
        offline: null,
        lookupCount: null,
        previousLookup: null,
        llm: (expectLlm ?? Boolean(providerId))
          ? { kind: "streaming", streamedText: "" }
          : { kind: "idle" },
      });

      const handleEvent = (event: WordLookupStreamEvent) => {
        if (activeRequestIdRef.current !== requestId) {
          return;
        }
        switch (event.kind) {
          case "offline-ready": {
            receivedOffline = true;
            if (event.llmSkipped) {
              receivedTerminal = true;
              activeRequestIdRef.current = null;
            }
            setDictStatus(event.dictStatus);
            setState((prev) =>
              prev.kind === "active" && prev.requestId === requestId
                ? {
                    ...prev,
                    offline: event.outcome,
                    lookupCount: event.lookupCount,
                    previousLookup: event.previousLookup ?? null,
                    llm:
                      event.llmSkipped && prev.llm.kind === "streaming"
                        ? { kind: "idle" }
                        : prev.llm,
                  }
                : prev,
            );
            onRecordedRef.current?.();
            break;
          }
          case "token-delta": {
            setState((prev) => {
              if (prev.kind !== "active" || prev.requestId !== requestId) {
                return prev;
              }
              const nextText =
                prev.llm.kind === "streaming" ? prev.llm.streamedText + event.chunk : event.chunk;
              return {
                ...prev,
                llm: { kind: "streaming", streamedText: nextText },
              };
            });
            break;
          }
          case "completed": {
            receivedTerminal = true;
            activeRequestIdRef.current = null;
            const parsed = parseWordContextCard(event.rawJson, trimmed);
            setState((prev) => {
              if (prev.kind !== "active" || prev.requestId !== requestId) {
                return prev;
              }
              return {
                ...prev,
                llm:
                  parsed.kind === "structured"
                    ? {
                        kind: "ready",
                        card: parsed,
                        rawJson: event.rawJson,
                        latencyMs: event.latencyMs,
                        cached: event.cached,
                        modelLabel: event.modelLabel,
                      }
                    : {
                        kind: "fallback",
                        card: parsed,
                        rawJson: event.rawJson,
                        latencyMs: event.latencyMs,
                      },
              };
            });
            onRecordedRef.current?.();
            break;
          }
          case "failed": {
            receivedTerminal = true;
            activeRequestIdRef.current = null;
            setState((prev) => {
              if (prev.kind !== "active" || prev.requestId !== requestId) {
                return prev;
              }
              return {
                ...prev,
                llm:
                  event.code === "cancelled"
                    ? { kind: "idle" }
                    : { kind: "error", code: event.code, message: event.message },
              };
            });
            break;
          }
          default: {
            const _exhaustive: never = event;
            return _exhaustive;
          }
        }
      };

      try {
        await transport.runWordLookup(
          {
            requestId,
            word: trimmed,
            contextSentence: contextSentence?.trim() ? contextSentence.trim() : null,
            sourceApp: sourceApp?.trim() ? sourceApp.trim() : null,
            providerId,
            forceRefresh,
          },
          handleEvent,
        );
        if (
          activeRequestIdRef.current === requestId &&
          !receivedTerminal &&
          (receivedOffline || !providerId)
        ) {
          activeRequestIdRef.current = null;
          setState((prev) =>
            prev.kind === "active" &&
            prev.requestId === requestId &&
            prev.llm.kind === "streaming"
              ? { ...prev, llm: { kind: "idle" } }
              : prev,
          );
        }
      } catch (err) {
        if (activeRequestIdRef.current !== requestId || receivedTerminal) {
          return;
        }
        activeRequestIdRef.current = null;
        const message = err instanceof Error ? err.message : String(err);
        setState((prev) =>
          prev.kind === "active" && prev.requestId === requestId
            ? { ...prev, llm: { kind: "error", code: "transport", message } }
            : prev,
        );
      }
    },
    [requestIdPrefix, transport],
  );

  const cancel = useCallback(async () => {
    const reqId = activeRequestIdRef.current;
    activeRequestIdRef.current = null;
    setState((prev) =>
      prev.kind === "active" ? { ...prev, llm: { kind: "idle" } } : prev,
    );
    if (reqId !== null) {
      try {
        await transport.cancelWordLookup(reqId);
      } catch {}
    }
  }, [transport]);

  const reset = useCallback(() => {
    const reqId = activeRequestIdRef.current;
    activeRequestIdRef.current = null;
    latestActiveRef.current = null;
    if (reqId !== null) {
      void transport.cancelWordLookup(reqId).catch(() => {});
    }
    setState({ kind: "idle" });
  }, [transport]);

  const loadHistoryEntry = useCallback(
    async (entry: WordLookupEntry) => {
      const prevId = activeRequestIdRef.current;
      if (prevId !== null) {
        activeRequestIdRef.current = null;
        void transport.cancelWordLookup(prevId).catch(() => {});
      }
      counterRef.current += 1;
      const snapshotId = `wl-snap-${entry.id}-${counterRef.current}`;
      latestActiveRef.current = { requestId: snapshotId, word: entry.word };
      const llmState: WordLlmState = entry.contextNote.trim()
        ? {
            kind: "ready",
            card: {
              kind: "structured",
              word: entry.word,
              lemma: entry.lemma || entry.word.toLowerCase(),
              pos: "",
              contextMeaning: entry.contextNote,
              note: "",
            },
            rawJson: "",
            latencyMs: 0,
          }
        : { kind: "idle" };

      setState({
        kind: "active",
        requestId: snapshotId,
        word: entry.word,
        contextSentence: entry.sourceSentence,
        sourceApp: entry.sourceApp || null,
        offline: null,
        lookupCount: entry.lookupCount,
        previousLookup: null,
        llm: llmState,
      });

      if (isTauriRuntime() || options.transport) {
        try {
          const outcome = await transport.lookupOfflineWord(entry.word);
          setState((prev) =>
            prev.kind === "active" && prev.requestId === snapshotId
              ? { ...prev, offline: outcome }
              : prev,
          );
        } catch {}
      }
    },
    [options.transport, transport],
  );

  const downloadDictionary = useCallback(async () => {
    setDictStatus({ kind: "downloading", downloadedBytes: 0, totalBytes: null });
    try {
      const next = await transport.downloadDictionary();
      setDictStatus(next);
      if (next.kind === "ready" && latestActiveRef.current) {
        const { requestId: targetReqId, word: targetWord } = latestActiveRef.current;
        try {
          const outcome = await transport.lookupOfflineWord(targetWord);
          setState((cur) =>
            cur.kind === "active" && cur.requestId === targetReqId
              ? { ...cur, offline: outcome }
              : cur,
          );
        } catch {}
      }
    } catch (err) {
      setDictStatus({
        kind: "error",
        message: err instanceof Error ? err.message : String(err),
      });
    }
  }, [transport]);

  return {
    state,
    dictStatus,
    start,
    cancel,
    reset,
    loadHistoryEntry,
    downloadDictionary,
  };
}
