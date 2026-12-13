// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProviderId } from "../../domain/types.ts";
import type { WordLookupEntry } from "../../domain/wordLookup.ts";
import {
  VOCAB_STORY_REQUEST_PREFIX,
  type RunVocabStoryParams,
  type UseVocabStoryReviewResult,
  type VocabStoryStreamEvent,
  type VocabStoryTransport,
  findMatchingWordLookup,
  parseStoryHighlights,
  useVocabStoryReview,
} from "../useVocabStoryReview.ts";

describe("parseStoryHighlights and findMatchingWordLookup", () => {
  it("parses single words, multi-word idioms, hyphenated words, and trailing punctuation", () => {
    const story =
      "We refused to **boil the ocean** while building a **state-of-the-art** tool, even when **ephemeral**, noisy trends appeared.";
    const segments = parseStoryHighlights(story);
    const words = segments.filter((seg) => seg.kind === "word");

    expect(words).toEqual([
      { kind: "word", text: "boil the ocean", normalized: "boil the ocean" },
      { kind: "word", text: "state-of-the-art", normalized: "state-of-the-art" },
      { kind: "word", text: "ephemeral", normalized: "ephemeral" },
    ]);
  });

  it("keeps unclosed bold markers as plain text while streaming", () => {
    const partial = "The team avoided **boil the ocean** and kept **well-kn";
    const segments = parseStoryHighlights(partial);
    expect(segments).toEqual([
      { kind: "text", text: "The team avoided " },
      { kind: "word", text: "boil the ocean", normalized: "boil the ocean" },
      { kind: "text", text: " and kept **well-kn" },
    ]);
  });

  it("matches exact, lemma, hyphenated, and multi-word idiom entries", () => {
    const entries: WordLookupEntry[] = [
      {
        id: "wl-1",
        word: "boil the ocean",
        wordLower: "boil the ocean",
        lemma: "boil the ocean",
        contextNote: "做不切实际的庞大计划",
        sourceSentence: "Don't boil the ocean.",
        sourceApp: "Safari",
        lookupCount: 4,
        firstLookedUpAt: 1000,
        lastLookedUpAt: 2000,
      },
      {
        id: "wl-2",
        word: "state-of-the-art",
        wordLower: "state-of-the-art",
        lemma: "state-of-the-art",
        contextNote: "最先进的",
        sourceSentence: null,
        sourceApp: "Safari",
        lookupCount: 3,
        firstLookedUpAt: 1000,
        lastLookedUpAt: 2000,
      },
      {
        id: "wl-3",
        word: "mitigate",
        wordLower: "mitigate",
        lemma: "mitigate",
        contextNote: "缓解",
        sourceSentence: null,
        sourceApp: "Safari",
        lookupCount: 5,
        firstLookedUpAt: 1000,
        lastLookedUpAt: 2000,
      },
    ];

    expect(findMatchingWordLookup("boil the ocean", entries)?.id).toBe("wl-1");
    expect(findMatchingWordLookup("boils the ocean", entries)?.id).toBe("wl-1");
    expect(findMatchingWordLookup("state-of-the-art.", entries)?.id).toBe("wl-2");
    expect(findMatchingWordLookup("mitigating", entries)?.id).toBe("wl-3");
  });

  it("matches short and stem-changing English inflections (relied/opted/citing/stopped)", () => {
    const entries: WordLookupEntry[] = [
      {
        id: "wl-rely",
        word: "rely",
        wordLower: "rely",
        lemma: "rely",
        contextNote: "依赖",
        sourceSentence: null,
        sourceApp: "Safari",
        lookupCount: 2,
        firstLookedUpAt: 1000,
        lastLookedUpAt: 2000,
      },
      {
        id: "wl-opt",
        word: "opt",
        wordLower: "opt",
        lemma: "opt",
        contextNote: "选择",
        sourceSentence: null,
        sourceApp: "Safari",
        lookupCount: 2,
        firstLookedUpAt: 1000,
        lastLookedUpAt: 2000,
      },
      {
        id: "wl-cite",
        word: "cite",
        wordLower: "cite",
        lemma: "cite",
        contextNote: "引用",
        sourceSentence: null,
        sourceApp: "Safari",
        lookupCount: 2,
        firstLookedUpAt: 1000,
        lastLookedUpAt: 2000,
      },
      {
        id: "wl-stop",
        word: "stop",
        wordLower: "stop",
        lemma: "stop",
        contextNote: "停止",
        sourceSentence: null,
        sourceApp: "Safari",
        lookupCount: 2,
        firstLookedUpAt: 1000,
        lastLookedUpAt: 2000,
      },
    ];

    expect(findMatchingWordLookup("relied", entries)?.id).toBe("wl-rely");
    expect(findMatchingWordLookup("relying", entries)?.id).toBe("wl-rely");
    expect(findMatchingWordLookup("relies", entries)?.id).toBe("wl-rely");
    expect(findMatchingWordLookup("opted", entries)?.id).toBe("wl-opt");
    expect(findMatchingWordLookup("opting", entries)?.id).toBe("wl-opt");
    expect(findMatchingWordLookup("opts", entries)?.id).toBe("wl-opt");
    expect(findMatchingWordLookup("citing", entries)?.id).toBe("wl-cite");
    expect(findMatchingWordLookup("cited", entries)?.id).toBe("wl-cite");
    expect(findMatchingWordLookup("cites", entries)?.id).toBe("wl-cite");
    expect(findMatchingWordLookup("stopped", entries)?.id).toBe("wl-stop");
    expect(findMatchingWordLookup("stopping", entries)?.id).toBe("wl-stop");
  });
});

describe("useVocabStoryReview", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
      true;
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("streams chunks, completes, cancels in-flight requests, and rejects stale events", async () => {
    const handlers = new Map<string, (event: VocabStoryStreamEvent) => void>();
    const started: RunVocabStoryParams[] = [];
    const cancelled: string[] = [];

    const transport: VocabStoryTransport = {
      runVocabStoryReview: vi.fn(async (params, onEvent) => {
        started.push(params);
        handlers.set(params.requestId, onEvent);
      }),
      cancelVocabStoryReview: vi.fn(async (requestId) => {
        cancelled.push(requestId);
      }),
    };

    let hook!: UseVocabStoryReviewResult;
    function Harness() {
      hook = useVocabStoryReview({ transport });
      return null;
    }

    await act(async () => {
      root.render(createElement(Harness));
    });

    await act(async () => {
      void hook.start({
        words: [{ word: "ephemeral" }],
        providerId: "prov-openai" as ProviderId,
      });
    });

    expect(started).toHaveLength(1);
    const firstId = started[0]!.requestId;
    expect(firstId.startsWith(VOCAB_STORY_REQUEST_PREFIX)).toBe(true);
    expect(hook.state.kind).toBe("streaming");

    await act(async () => {
      handlers.get(firstId)?.({ kind: "token-delta", chunk: "Life is " });
      handlers.get(firstId)?.({ kind: "token-delta", chunk: "**ephemeral**." });
    });
    expect(hook.state).toMatchObject({
      kind: "streaming",
      streamedText: "Life is **ephemeral**.",
    });

    await act(async () => {
      await hook.cancel();
    });
    expect(cancelled).toEqual([firstId]);
    expect(hook.state.kind).toBe("idle");

    await act(async () => {
      handlers.get(firstId)?.({
        kind: "completed",
        story: "Stale story",
        latencyMs: 10,
        modelLabel: "gpt-test",
      });
    });
    expect(hook.state.kind).toBe("idle");

    await act(async () => {
      void hook.start({
        words: [{ word: "boil the ocean" }],
        providerId: "prov-openai" as ProviderId,
      });
    });
    const secondId = started[1]!.requestId;
    await act(async () => {
      handlers.get(secondId)?.({
        kind: "completed",
        story: "We refused to **boil the ocean**.",
        latencyMs: 120,
        modelLabel: "gpt-test",
      });
    });
    expect(hook.state).toEqual({
      kind: "ready",
      requestId: secondId,
      story: "We refused to **boil the ocean**.",
      latencyMs: 120,
      modelLabel: "gpt-test",
      targetWords: ["boil the ocean"],
    });
  });
});
