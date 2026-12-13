import { Channel, invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import type { ProviderId } from "../domain/types.ts";
import type { WordLookupEntry } from "../domain/wordLookup.ts";

export const VOCAB_STORY_REQUEST_PREFIX = "vocab-story-";

export interface VocabStoryWordInput {
  readonly word: string;
  readonly lemma?: string;
  readonly contextNote?: string;
  readonly sourceSentence?: string | null;
}

export interface RunVocabStoryParams {
  readonly requestId: string;
  readonly providerId?: ProviderId | null;
  readonly words: readonly VocabStoryWordInput[];
}

export type VocabStoryStreamEvent =
  | { readonly kind: "token-delta"; readonly chunk: string }
  | {
      readonly kind: "completed";
      readonly story: string;
      readonly latencyMs: number;
      readonly modelLabel: string;
    }
  | { readonly kind: "failed"; readonly code: string; readonly message: string };

export interface VocabStoryTransport {
  readonly runVocabStoryReview: (
    params: RunVocabStoryParams,
    onEvent: (event: VocabStoryStreamEvent) => void,
  ) => Promise<void>;
  readonly cancelVocabStoryReview: (requestId: string) => Promise<void>;
}

export type VocabStoryState =
  | { readonly kind: "idle" }
  | {
      readonly kind: "streaming";
      readonly requestId: string;
      readonly streamedText: string;
      readonly targetWords: readonly string[];
    }
  | {
      readonly kind: "ready";
      readonly requestId: string;
      readonly story: string;
      readonly latencyMs: number;
      readonly modelLabel: string;
      readonly targetWords: readonly string[];
    }
  | {
      readonly kind: "error";
      readonly requestId: string;
      readonly code: string;
      readonly message: string;
    };

export type StorySegment =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "word"; readonly text: string; readonly normalized: string };

export function normalizeHighlightWord(raw: string): string {
  return raw
    .trim()
    .replace(/^[^A-Za-z0-9]+|[^A-Za-z0-9]+$/g, "")
    .replace(/\s+/g, " ")
    .toLowerCase();
}

export function parseStoryHighlights(text: string): readonly StorySegment[] {
  if (!text) {
    return [];
  }
  const segments: StorySegment[] = [];
  const pattern = /\*\*([^*\n]+?)\*\*/g;
  let lastIndex = 0;

  for (const match of text.matchAll(pattern)) {
    const start = match.index ?? 0;
    if (start > lastIndex) {
      segments.push({ kind: "text", text: text.slice(lastIndex, start) });
    }
    const inner = match[1] ?? "";
    const normalized = normalizeHighlightWord(inner);
    if (normalized.length > 0) {
      segments.push({ kind: "word", text: inner, normalized });
    } else {
      segments.push({ kind: "text", text: match[0] });
    }
    lastIndex = start + match[0].length;
  }

  if (lastIndex < text.length) {
    segments.push({ kind: "text", text: text.slice(lastIndex) });
  }

  return segments;
}

function undoubleTrailingConsonant(stem: string): string | null {
  if (stem.length < 3) {
    return null;
  }
  const last = stem[stem.length - 1];
  const prev = stem[stem.length - 2];
  if (last && last === prev && /[bcdfghjklmnpqrstvwxyz]/.test(last)) {
    return stem.slice(0, -1);
  }
  return null;
}

export function candidateLemmas(rawToken: string): ReadonlySet<string> {
  const token = rawToken.trim().toLowerCase();
  const candidates = new Set<string>();
  if (!token) {
    return candidates;
  }
  candidates.add(token);

  if (token.length > 3 && token.endsWith("ies")) {
    candidates.add(`${token.slice(0, -3)}y`);
  }
  if (token.length > 3 && token.endsWith("ied")) {
    candidates.add(`${token.slice(0, -3)}y`);
  }
  if (token.length > 4 && token.endsWith("ing")) {
    const stem = token.slice(0, -3);
    candidates.add(stem);
    candidates.add(`${stem}e`);
    const undoubled = undoubleTrailingConsonant(stem);
    if (undoubled) {
      candidates.add(undoubled);
    }
  }
  if (token.length > 3 && token.endsWith("ed")) {
    const stem = token.slice(0, -2);
    candidates.add(stem);
    candidates.add(`${stem}e`);
    const undoubled = undoubleTrailingConsonant(stem);
    if (undoubled) {
      candidates.add(undoubled);
    }
  }
  if (token.length > 3 && token.endsWith("es")) {
    const stem = token.slice(0, -2);
    candidates.add(stem);
    candidates.add(`${stem}e`);
  }
  if (token.length > 2 && token.endsWith("s") && !token.endsWith("ss")) {
    candidates.add(token.slice(0, -1));
  }
  if (token.length > 4 && token.endsWith("ier")) {
    candidates.add(`${token.slice(0, -3)}y`);
  }
  if (token.length > 3 && token.endsWith("er")) {
    const stem = token.slice(0, -2);
    candidates.add(stem);
    candidates.add(`${stem}e`);
    const undoubled = undoubleTrailingConsonant(stem);
    if (undoubled) {
      candidates.add(undoubled);
    }
  }
  if (token.length > 5 && token.endsWith("iest")) {
    candidates.add(`${token.slice(0, -4)}y`);
  }
  if (token.length > 4 && token.endsWith("est")) {
    const stem = token.slice(0, -3);
    candidates.add(stem);
    candidates.add(`${stem}e`);
    const undoubled = undoubleTrailingConsonant(stem);
    if (undoubled) {
      candidates.add(undoubled);
    }
  }

  return candidates;
}

function inflectionMatches(a: string, b: string): boolean {
  if (!a || !b) {
    return false;
  }
  if (a === b) {
    return true;
  }
  const aCandidates = candidateLemmas(a);
  if (aCandidates.has(b)) {
    return true;
  }
  const bCandidates = candidateLemmas(b);
  if (bCandidates.has(a)) {
    return true;
  }
  for (const candidate of aCandidates) {
    if (bCandidates.has(candidate)) {
      return true;
    }
  }
  return false;
}

function shareWordStem(a: string, b: string): boolean {
  if (a.length < 4 || b.length < 4) {
    return false;
  }
  const minLen = Math.min(a.length, b.length);
  const stemLen = Math.max(4, minLen - 2);
  return a.startsWith(b.slice(0, stemLen)) || b.startsWith(a.slice(0, stemLen));
}

export function findMatchingWordLookup(
  highlightText: string,
  entries: readonly WordLookupEntry[],
): WordLookupEntry | undefined {
  const target = normalizeHighlightWord(highlightText);
  if (!target) {
    return undefined;
  }

  const exact = entries.find(
    (entry) =>
      entry.wordLower === target ||
      entry.lemma.trim().toLowerCase() === target,
  );
  if (exact) {
    return exact;
  }

  if (target.includes(" ")) {
    const targetTokens = target.split(" ");
    const phraseInflectionMatch = entries.find((entry) => {
      const entryTokens = entry.wordLower.split(/\s+/);
      if (entryTokens.length !== targetTokens.length) {
        return false;
      }
      return entryTokens.every((tok, idx) => inflectionMatches(tok, targetTokens[idx] ?? ""));
    });
    if (phraseInflectionMatch) {
      return phraseInflectionMatch;
    }
    const phraseStemMatch = entries.find((entry) => {
      const entryTokens = entry.wordLower.split(/\s+/);
      if (entryTokens.length !== targetTokens.length) {
        return false;
      }
      return entryTokens.every(
        (tok, idx) => tok === targetTokens[idx] || shareWordStem(tok, targetTokens[idx] ?? ""),
      );
    });
    if (phraseStemMatch) {
      return phraseStemMatch;
    }
  }

  const inflectionMatch = entries.find(
    (entry) =>
      inflectionMatches(entry.wordLower, target) ||
      (entry.lemma.trim().length > 0 && inflectionMatches(entry.lemma.trim().toLowerCase(), target)),
  );
  if (inflectionMatch) {
    return inflectionMatch;
  }

  return entries.find(
    (entry) =>
      shareWordStem(entry.wordLower, target) ||
      (entry.lemma.trim().length > 0 && shareWordStem(entry.lemma.trim().toLowerCase(), target)),
  );
}

const DEFAULT_TAURI_TRANSPORT: VocabStoryTransport = {
  async runVocabStoryReview(params, onEvent) {
    const channel = new Channel<VocabStoryStreamEvent>();
    channel.onmessage = onEvent;
    await invoke("run_vocab_story_review", {
      request: {
        requestId: params.requestId,
        providerId: params.providerId ?? null,
        words: params.words,
      },
      channel,
    });
  },
  async cancelVocabStoryReview(requestId) {
    await invoke("cancel_vocab_story_review", { requestId });
  },
};

export interface UseVocabStoryReviewOptions {
  readonly transport?: VocabStoryTransport;
}

export interface StartVocabStoryArgs {
  readonly words: readonly VocabStoryWordInput[];
  readonly providerId?: ProviderId | null;
}

export interface UseVocabStoryReviewResult {
  readonly state: VocabStoryState;
  readonly start: (args: StartVocabStoryArgs) => Promise<void>;
  readonly cancel: () => Promise<void>;
  readonly reset: () => void;
}

export function useVocabStoryReview(
  options: UseVocabStoryReviewOptions = {},
): UseVocabStoryReviewResult {
  const transport = options.transport ?? DEFAULT_TAURI_TRANSPORT;
  const [state, setState] = useState<VocabStoryState>({ kind: "idle" });
  const activeRequestIdRef = useRef<string | null>(null);
  const counterRef = useRef(0);

  useEffect(() => {
    return () => {
      const pendingId = activeRequestIdRef.current;
      if (pendingId !== null) {
        activeRequestIdRef.current = null;
        void transport.cancelVocabStoryReview(pendingId).catch(() => {});
      }
    };
  }, [transport]);

  const start = useCallback(
    async ({ words, providerId }: StartVocabStoryArgs) => {
      const cleaned = words
        .map((item) => ({
          word: item.word.trim(),
          lemma: item.lemma?.trim() ?? "",
          contextNote: item.contextNote?.trim() ?? "",
          sourceSentence: item.sourceSentence ?? null,
        }))
        .filter((item) => item.word.length > 0);

      if (cleaned.length === 0) {
        return;
      }

      const prevId = activeRequestIdRef.current;
      if (prevId !== null) {
        activeRequestIdRef.current = null;
        void transport.cancelVocabStoryReview(prevId).catch(() => {});
      }

      counterRef.current += 1;
      const requestId = `${VOCAB_STORY_REQUEST_PREFIX}${Date.now()}-${counterRef.current}`;
      activeRequestIdRef.current = requestId;
      const targetWords = cleaned.map((item) => item.word);

      let receivedTerminal = false;
      setState({
        kind: "streaming",
        requestId,
        streamedText: "",
        targetWords,
      });

      const handleEvent = (event: VocabStoryStreamEvent) => {
        if (activeRequestIdRef.current !== requestId) {
          return;
        }
        switch (event.kind) {
          case "token-delta":
            setState((prev) =>
              prev.kind === "streaming" && prev.requestId === requestId
                ? { ...prev, streamedText: prev.streamedText + event.chunk }
                : prev,
            );
            break;
          case "completed":
            receivedTerminal = true;
            activeRequestIdRef.current = null;
            setState({
              kind: "ready",
              requestId,
              story: event.story,
              latencyMs: event.latencyMs,
              modelLabel: event.modelLabel,
              targetWords,
            });
            break;
          case "failed":
            receivedTerminal = true;
            activeRequestIdRef.current = null;
            if (event.code === "cancelled") {
              setState({ kind: "idle" });
            } else {
              setState({
                kind: "error",
                requestId,
                code: event.code,
                message: event.message,
              });
            }
            break;
          default: {
            const _exhaustive: never = event;
            return _exhaustive;
          }
        }
      };

      try {
        await transport.runVocabStoryReview(
          { requestId, providerId: providerId ?? null, words: cleaned },
          handleEvent,
        );
      } catch (err) {
        if (activeRequestIdRef.current === requestId && !receivedTerminal) {
          activeRequestIdRef.current = null;
          setState({
            kind: "error",
            requestId,
            code: "invoke-error",
            message: err instanceof Error ? err.message : String(err),
          });
        }
      }
    },
    [transport],
  );

  const cancel = useCallback(async () => {
    const currentId = activeRequestIdRef.current;
    activeRequestIdRef.current = null;
    setState({ kind: "idle" });
    if (currentId !== null) {
      await transport.cancelVocabStoryReview(currentId).catch(() => {});
    }
  }, [transport]);

  const reset = useCallback(() => {
    activeRequestIdRef.current = null;
    setState({ kind: "idle" });
  }, []);

  return { state, start, cancel, reset };
}
