import { Channel, invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import type { RunWordFollowupInput, WordFollowupStreamEvent } from "../domain/wordLookup.ts";

export interface WordFollowupTransport {
  readonly runWordFollowup: (
    params: RunWordFollowupInput,
    onEvent: (event: WordFollowupStreamEvent) => void,
  ) => Promise<void>;
  readonly cancelWordFollowup: (requestId: string) => Promise<void>;
}

export type WordFollowupState =
  | { readonly kind: "idle" }
  | {
      readonly kind: "streaming";
      readonly requestId: string;
      readonly question: string;
      readonly streamedText: string;
    }
  | {
      readonly kind: "ready";
      readonly requestId: string;
      readonly question: string;
      readonly answer: string;
      readonly latencyMs: number;
      readonly modelLabel?: string;
    }
  | {
      readonly kind: "error";
      readonly requestId: string;
      readonly question: string;
      readonly code: string;
      readonly message: string;
    };

export interface AskWordFollowupArgs {
  readonly word: string;
  readonly contextSentence?: string | null;
  readonly lemma?: string | null;
  readonly currentMeaning?: string | null;
  readonly question: string;
  readonly providerId?: string | null;
}

export interface UseWordFollowupOptions {
  readonly scopeKey?: string;
  readonly transport?: WordFollowupTransport;
  readonly requestIdPrefix?: string;
}

const DEFAULT_WORD_FOLLOWUP_TRANSPORT: WordFollowupTransport = {
  async runWordFollowup(params, onEvent) {
    const channel = new Channel<WordFollowupStreamEvent>();
    channel.onmessage = onEvent;
    await invoke("run_word_followup", {
      request: params,
      channel,
    });
  },
  async cancelWordFollowup(requestId) {
    await invoke("cancel_word_followup", { requestId });
  },
};

export function useWordFollowup(options: UseWordFollowupOptions = {}) {
  const transport = options.transport ?? DEFAULT_WORD_FOLLOWUP_TRANSPORT;
  const requestIdPrefix = options.requestIdPrefix ?? "word-fu-";
  const scopeKey = options.scopeKey;

  const [state, setState] = useState<WordFollowupState>({ kind: "idle" });
  const activeRequestIdRef = useRef<string | null>(null);
  const counterRef = useRef(0);
  const transportRef = useRef(transport);
  transportRef.current = transport;
  const prevScopeKeyRef = useRef(scopeKey);

  useEffect(() => {
    if (prevScopeKeyRef.current !== scopeKey) {
      prevScopeKeyRef.current = scopeKey;
      setState({ kind: "idle" });
    }
    return () => {
      const reqId = activeRequestIdRef.current;
      if (reqId !== null) {
        activeRequestIdRef.current = null;
        void transportRef.current.cancelWordFollowup(reqId).catch(() => {});
      }
    };
  }, [scopeKey]);

  const ask = useCallback(
    async ({
      word,
      contextSentence = null,
      lemma = null,
      currentMeaning = null,
      question,
      providerId = null,
    }: AskWordFollowupArgs) => {
      const trimmedWord = word.trim();
      const trimmedQuestion = question.trim();
      if (trimmedWord.length === 0 || trimmedQuestion.length === 0) {
        return;
      }

      const prevId = activeRequestIdRef.current;
      if (prevId !== null) {
        activeRequestIdRef.current = null;
        void transportRef.current.cancelWordFollowup(prevId).catch(() => {});
      }

      counterRef.current += 1;
      const requestId = `${requestIdPrefix}${counterRef.current}`;
      activeRequestIdRef.current = requestId;
      let receivedTerminal = false;

      setState({
        kind: "streaming",
        requestId,
        question: trimmedQuestion,
        streamedText: "",
      });

      const handleEvent = (event: WordFollowupStreamEvent) => {
        if (activeRequestIdRef.current !== requestId) {
          return;
        }
        switch (event.kind) {
          case "token-delta": {
            setState((prev) => {
              if (prev.kind !== "streaming" || prev.requestId !== requestId) {
                return prev;
              }
              return {
                ...prev,
                streamedText: prev.streamedText + event.chunk,
              };
            });
            break;
          }
          case "completed": {
            receivedTerminal = true;
            activeRequestIdRef.current = null;
            setState((prev) => {
              if (prev.kind !== "streaming" || prev.requestId !== requestId) {
                return prev;
              }
              return {
                kind: "ready",
                requestId,
                question: trimmedQuestion,
                answer: event.answer,
                latencyMs: event.latencyMs,
                modelLabel: event.modelLabel,
              };
            });
            break;
          }
          case "failed": {
            receivedTerminal = true;
            activeRequestIdRef.current = null;
            setState((prev) => {
              if (prev.kind !== "streaming" || prev.requestId !== requestId) {
                return prev;
              }
              return event.code === "cancelled"
                ? { kind: "idle" }
                : {
                    kind: "error",
                    requestId,
                    question: trimmedQuestion,
                    code: event.code,
                    message: event.message,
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
        await transportRef.current.runWordFollowup(
          {
            requestId,
            word: trimmedWord,
            contextSentence: contextSentence?.trim() ? contextSentence.trim() : null,
            lemma: lemma?.trim() ? lemma.trim() : null,
            currentMeaning: currentMeaning?.trim() ? currentMeaning.trim() : null,
            question: trimmedQuestion,
            providerId,
          },
          handleEvent,
        );
      } catch (err) {
        if (activeRequestIdRef.current !== requestId || receivedTerminal) {
          return;
        }
        activeRequestIdRef.current = null;
        const message = err instanceof Error ? err.message : String(err);
        setState((prev) =>
          prev.kind === "streaming" && prev.requestId === requestId
            ? {
                kind: "error",
                requestId,
                question: trimmedQuestion,
                code: "transport",
                message,
              }
            : prev,
        );
      }
    },
    [requestIdPrefix],
  );

  const cancel = useCallback(async () => {
    const reqId = activeRequestIdRef.current;
    activeRequestIdRef.current = null;
    setState({ kind: "idle" });
    if (reqId !== null) {
      try {
        await transportRef.current.cancelWordFollowup(reqId);
      } catch {}
    }
  }, []);

  const reset = useCallback(() => {
    const reqId = activeRequestIdRef.current;
    activeRequestIdRef.current = null;
    if (reqId !== null) {
      void transportRef.current.cancelWordFollowup(reqId).catch(() => {});
    }
    setState({ kind: "idle" });
  }, []);

  return {
    state,
    ask,
    cancel,
    reset,
  };
}
