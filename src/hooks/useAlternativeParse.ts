import { Channel, invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  computePrimaryParseHash,
  summarizePrimaryParseForPrompt,
} from "../domain/dualParseViewModel.ts";
import { parseAlternativeParseResponse } from "../domain/parseCard.ts";
import type {
  AlternativeParseResult,
  AlternativeParseStreamEvent,
  ProviderId,
  StructuredGrammarCard,
} from "../domain/types.ts";

let nextAltParseRequestSeq = 0;

function createAltParseRequestId(): string {
  nextAltParseRequestSeq += 1;
  return `alt-parse-${nextAltParseRequestSeq}`;
}

export type AlternativeParseState =
  | { readonly kind: "idle" }
  | { readonly kind: "loading"; readonly requestId: string; readonly streamedText: string }
  | {
      readonly kind: "ready";
      readonly result: AlternativeParseResult;
      readonly cached: boolean;
      readonly latencyMs: number;
    }
  | { readonly kind: "error"; readonly message: string };

export interface RunAlternativeParseParams {
  readonly requestId: string;
  readonly sourceText: string;
  readonly primaryHash: string;
  readonly primarySummary: string;
  readonly ambiguityNote: string | null;
  readonly providerId?: ProviderId | null;
}

export interface GetCachedAlternativeParseParams {
  readonly sourceText: string;
  readonly primaryHash: string;
  readonly providerId?: ProviderId | null;
}

export interface CachedAlternativeParseDto {
  readonly rawJson: string;
}

export interface AlternativeParseTransport {
  readonly getCached: (
    params: GetCachedAlternativeParseParams,
  ) => Promise<CachedAlternativeParseDto | null>;
  readonly runAlternativeParse: (
    params: RunAlternativeParseParams,
    onEvent: (event: AlternativeParseStreamEvent) => void,
  ) => Promise<void>;
  readonly cancelAlternativeParse: (requestId: string) => Promise<void>;
}

const DEFAULT_ALT_PARSE_TRANSPORT: AlternativeParseTransport = {
  async getCached(params) {
    return invoke<CachedAlternativeParseDto | null>("get_cached_alternative_parse", {
      sourceText: params.sourceText,
      primaryHash: params.primaryHash,
      providerId: params.providerId ?? null,
    });
  },
  async runAlternativeParse(params, onEvent) {
    const channel = new Channel<AlternativeParseStreamEvent>();
    channel.onmessage = onEvent;
    await invoke("run_alternative_parse", {
      request: {
        requestId: params.requestId,
        sourceText: params.sourceText,
        primaryHash: params.primaryHash,
        primarySummary: params.primarySummary,
        ambiguityNote: params.ambiguityNote,
        providerId: params.providerId ?? null,
      },
      channel,
    });
  },
  async cancelAlternativeParse(requestId) {
    await invoke("cancel_alternative_parse", { requestId });
  },
};

export interface UseAlternativeParseOptions {
  readonly providerId?: ProviderId | null;
  readonly transport?: AlternativeParseTransport;
}

export interface UseAlternativeParseResult {
  readonly state: AlternativeParseState;
  readonly generate: () => Promise<void>;
  readonly cancel: () => Promise<void>;
}

export function useAlternativeParse(
  card: StructuredGrammarCard | null,
  options: UseAlternativeParseOptions = {},
): UseAlternativeParseResult {
  const transport = options.transport ?? DEFAULT_ALT_PARSE_TRANSPORT;
  const providerId = options.providerId ?? null;

  const primaryHash = useMemo(
    () => (card ? computePrimaryParseHash(card) : null),
    [card],
  );
  const cardIdentity = useMemo(
    () => (card && primaryHash ? `${card.sourceText}::${primaryHash}::${providerId ?? ""}` : null),
    [card, primaryHash, providerId],
  );

  const [stateEntry, setStateEntry] = useState<{
    readonly identity: string | null;
    readonly state: AlternativeParseState;
  }>({ identity: cardIdentity, state: { kind: "idle" } });
  const state: AlternativeParseState =
    stateEntry.identity === cardIdentity ? stateEntry.state : { kind: "idle" };
  const setStateForIdentity = useCallback(
    (
      identity: string | null,
      updater:
        | AlternativeParseState
        | ((prev: AlternativeParseState) => AlternativeParseState),
    ) => {
      setStateEntry((prev) => {
        const base = prev.identity === identity ? prev.state : { kind: "idle" as const };
        const next = typeof updater === "function" ? updater(base) : updater;
        return { identity, state: next };
      });
    },
    [],
  );
  const activeRequestIdRef = useRef<string | null>(null);
  const activeCardIdentityRef = useRef<string | null>(cardIdentity);

  useEffect(() => {
    activeCardIdentityRef.current = cardIdentity;
    const prevRequestId = activeRequestIdRef.current;
    if (prevRequestId !== null) {
      activeRequestIdRef.current = null;
      void transport.cancelAlternativeParse(prevRequestId).catch(() => {});
    }

    setStateForIdentity(cardIdentity, { kind: "idle" });

    if (!card || !primaryHash || !cardIdentity) {
      return undefined;
    }

    let cancelled = false;
    const expectedIdentity = cardIdentity;
    const sourceText = card.sourceText;

    void transport
      .getCached({ sourceText, primaryHash, providerId })
      .then((cached) => {
        if (
          cancelled ||
          activeCardIdentityRef.current !== expectedIdentity ||
          activeRequestIdRef.current !== null ||
          !cached
        ) {
          return;
        }
        const parsed = parseAlternativeParseResponse(cached.rawJson, sourceText);
        if (parsed.ok) {
          setStateForIdentity(expectedIdentity, {
            kind: "ready",
            result: parsed.result,
            cached: true,
            latencyMs: 0,
          });
        }
      })
      .catch(() => {});

    return () => {
      cancelled = true;
      const inFlightId = activeRequestIdRef.current;
      if (inFlightId !== null) {
        activeRequestIdRef.current = null;
        void transport.cancelAlternativeParse(inFlightId).catch(() => {});
      }
    };
  }, [card, primaryHash, cardIdentity, providerId, transport, setStateForIdentity]);

  const cancel = useCallback(async () => {
    const prevRequestId = activeRequestIdRef.current;
    activeRequestIdRef.current = null;
    if (prevRequestId !== null) {
      await transport.cancelAlternativeParse(prevRequestId).catch(() => {});
    }
    setStateForIdentity(activeCardIdentityRef.current, (prev) =>
      prev.kind === "loading" ? { kind: "idle" } : prev,
    );
  }, [transport, setStateForIdentity]);

  const generate = useCallback(async () => {
    if (!card || !primaryHash || !cardIdentity) {
      return;
    }

    const prevRequestId = activeRequestIdRef.current;
    if (prevRequestId !== null) {
      activeRequestIdRef.current = null;
      void transport.cancelAlternativeParse(prevRequestId).catch(() => {});
    }

    const requestId = createAltParseRequestId();
    const expectedIdentity = cardIdentity;
    activeRequestIdRef.current = requestId;
    let receivedTerminal = false;

    setStateForIdentity(expectedIdentity, {
      kind: "loading",
      requestId,
      streamedText: "",
    });

    const handleEvent = (event: AlternativeParseStreamEvent) => {
      if (
        activeRequestIdRef.current !== requestId ||
        activeCardIdentityRef.current !== expectedIdentity
      ) {
        return;
      }

      switch (event.kind) {
        case "token-delta": {
          setStateForIdentity(expectedIdentity, (prev) =>
            prev.kind === "loading" && prev.requestId === requestId
              ? { ...prev, streamedText: prev.streamedText + event.chunk }
              : prev,
          );
          break;
        }
        case "completed": {
          receivedTerminal = true;
          activeRequestIdRef.current = null;
          const parsed = parseAlternativeParseResponse(event.rawJson, card.sourceText);
          if (!parsed.ok) {
            setStateForIdentity(expectedIdentity, { kind: "error", message: parsed.error });
            return;
          }
          setStateForIdentity(expectedIdentity, {
            kind: "ready",
            result: parsed.result,
            cached: event.cached,
            latencyMs: event.latencyMs,
          });
          break;
        }
        case "failed": {
          receivedTerminal = true;
          activeRequestIdRef.current = null;
          if (event.code === "cancelled") {
            setStateForIdentity(expectedIdentity, { kind: "idle" });
          } else {
            setStateForIdentity(expectedIdentity, { kind: "error", message: event.message });
          }
          break;
        }
        default: {
          const _exhaustive: never = event;
          return _exhaustive;
        }
      }
    };

    try {
      await transport.runAlternativeParse(
        {
          requestId,
          sourceText: card.sourceText,
          primaryHash,
          primarySummary: summarizePrimaryParseForPrompt(card),
          ambiguityNote: card.ambiguityNote ?? null,
          providerId,
        },
        handleEvent,
      );
      if (
        !receivedTerminal &&
        activeRequestIdRef.current === requestId &&
        activeCardIdentityRef.current === expectedIdentity
      ) {
        activeRequestIdRef.current = null;
        setStateForIdentity(expectedIdentity, { kind: "error", message: "备选解析未返回结果，请重试" });
      }
    } catch (err) {
      if (
        !receivedTerminal &&
        activeRequestIdRef.current === requestId &&
        activeCardIdentityRef.current === expectedIdentity
      ) {
        activeRequestIdRef.current = null;
        const message = err instanceof Error ? err.message : String(err);
        setStateForIdentity(expectedIdentity, { kind: "error", message });
      }
    }
  }, [card, primaryHash, cardIdentity, providerId, transport, setStateForIdentity]);

  return { state, generate, cancel };
}
