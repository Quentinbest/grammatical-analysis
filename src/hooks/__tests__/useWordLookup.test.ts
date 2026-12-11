// @vitest-environment jsdom
import { act, createElement } from "react";
import { type Root, createRoot } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WordLookupCard } from "../../components/WordLookupCard/index.ts";
import type { ProviderId } from "../../domain/types.ts";
import type { WordLookupStreamEvent } from "../../domain/wordLookup.ts";
import { type WordLookupTransport, useWordLookup } from "../useWordLookup.ts";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe("useWordLookup & WordLookupCard", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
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

  it("streams offline hit + contextual LLM explanation and ignores superseded request events", async () => {
    const callbacks = new Map<string, (e: WordLookupStreamEvent) => void>();
    const cancelledIds: string[] = [];

    const transport: WordLookupTransport = {
      async runWordLookup(params, onEvent) {
        callbacks.set(params.requestId, onEvent);
      },
      async cancelWordLookup(requestId) {
        cancelledIds.push(requestId);
      },
      async getDictionaryStatus() {
        return { kind: "ready", entryCount: 80000, sizeBytes: 14_800_000 };
      },
      async lookupOfflineWord() {
        return { kind: "not-found" };
      },
      async downloadDictionary() {
        return { kind: "ready", entryCount: 80000, sizeBytes: 14_800_000 };
      },
    };

    const recordedSpy = vi.fn();
    let hookApi: ReturnType<typeof useWordLookup> | null = null;

    function Harness() {
      const api = useWordLookup({ transport, onLookupRecorded: recordedSpy });
      hookApi = api;
      if (api.state.kind === "idle") {
        return createElement("div", { className: "idle" }, "idle");
      }
      return createElement(WordLookupCard, {
        state: api.state,
        dictStatus: api.dictStatus,
        onSpeak: () => {},
        onRetryLlm: () => {},
        onDownloadDict: () => void api.downloadDictionary(),
        onAnalyzeContextSentence: () => {},
        onSubmitManualContext: () => {},
      });
    }

    await act(async () => {
      root.render(createElement(Harness));
    });
    await flushMicrotasks();

    await act(async () => {
      void hookApi!.start({
        word: "bank",
        contextSentence: "We sat on the river bank.",
        sourceApp: "Google Chrome",
        providerId: "prov-deepseek" as ProviderId,
      });
    });
    const firstReqId = Array.from(callbacks.keys())[0]!;

    await act(async () => {
      void hookApi!.start({
        word: "went",
        contextSentence: "She went home early.",
        sourceApp: "Preview",
        providerId: "prov-deepseek" as ProviderId,
      });
    });
    expect(cancelledIds).toEqual([firstReqId]);
    const secondReqId = Array.from(callbacks.keys())[1]!;

    // Stale event from first request must be ignored
    await act(async () => {
      callbacks.get(firstReqId)!({
        kind: "completed",
        rawJson: '{"word":"bank","lemma":"bank","pos":"n.","context_meaning":"河岸","note":"stale"}',
        latencyMs: 100,
      });
    });
    expect(container.textContent).not.toContain("stale");

    // Active second request emits OfflineReady then Completed
    await act(async () => {
      callbacks.get(secondReqId)!({
        kind: "offline-ready",
        outcome: {
          kind: "hit",
          entry: {
            word: "go",
            matchedLemma: "go",
            phonetic: "ɡəʊ",
            translation: "v. 去；离开",
            pos: "v",
            collins: 5,
            oxford: true,
            tag: "zk gk cet4",
          },
        },
        dictStatus: { kind: "ready", entryCount: 80000, sizeBytes: 14_800_000 },
        lookupCount: 2,
      });
      callbacks.get(secondReqId)!({
        kind: "completed",
        rawJson:
          '{"word":"went","lemma":"go","pos":"v.","context_meaning":"去了（go 过去式）","note":"表示她提前回家了。"}',
        latencyMs: 382,
      });
    });

    expect(container.textContent).toContain("went");
    expect(container.textContent).toContain("→ go");
    expect(container.textContent).toContain("已查 2 次");
    expect(container.textContent).toContain("去了（go 过去式）");
    expect(container.textContent).toContain("v. 去；离开");
    expect(container.textContent).toContain("来源：Preview");
    expect(recordedSpy).toHaveBeenCalledTimes(2);
  });

  it("settles streaming to idle when backend skips LLM (__offline_only__) and supports expectLlm", async () => {
    const transport: WordLookupTransport = {
      async runWordLookup(_params, onEvent) {
        onEvent({
          kind: "offline-ready",
          outcome: { kind: "not-found" },
          dictStatus: { kind: "ready", entryCount: 80000, sizeBytes: 14_800_000 },
          lookupCount: 1,
          llmSkipped: true,
        });
      },
      async cancelWordLookup() {},
      async getDictionaryStatus() {
        return { kind: "ready", entryCount: 80000, sizeBytes: 14_800_000 };
      },
      async lookupOfflineWord() {
        return { kind: "not-found" };
      },
      async downloadDictionary() {
        return { kind: "ready", entryCount: 80000, sizeBytes: 14_800_000 };
      },
    };

    let hookApi: ReturnType<typeof useWordLookup> | null = null;
    function Harness() {
      const api = useWordLookup({ transport });
      hookApi = api;
      return createElement("div", null, api.state.kind === "active" ? api.state.llm.kind : "idle");
    }

    await act(async () => {
      root.render(createElement(Harness));
    });
    await flushMicrotasks();

    await act(async () => {
      await hookApi!.start({
        word: "sanction",
        providerId: "prov-fast" as ProviderId,
      });
    });

    expect(hookApi!.state.kind).toBe("active");
    if (hookApi!.state.kind === "active") {
      expect(hookApi!.state.llm.kind).toBe("idle");
    }
  });

  it("uses custom requestIdPrefix and reset() cancels active request and returns to idle", async () => {
    const callbacks = new Map<string, (e: WordLookupStreamEvent) => void>();
    const cancelledIds: string[] = [];

    const transport: WordLookupTransport = {
      async runWordLookup(params, onEvent) {
        callbacks.set(params.requestId, onEvent);
      },
      async cancelWordLookup(requestId) {
        cancelledIds.push(requestId);
      },
      async getDictionaryStatus() {
        return { kind: "ready", entryCount: 80000, sizeBytes: 14_800_000 };
      },
      async lookupOfflineWord() {
        return { kind: "not-found" };
      },
      async downloadDictionary() {
        return { kind: "ready", entryCount: 80000, sizeBytes: 14_800_000 };
      },
    };

    let hookApi: ReturnType<typeof useWordLookup> | null = null;
    function Harness() {
      const api = useWordLookup({ transport, requestIdPrefix: "wp-req-" });
      hookApi = api;
      return createElement("div", null, api.state.kind === "active" ? api.state.requestId : "idle");
    }

    await act(async () => {
      root.render(createElement(Harness));
    });
    await flushMicrotasks();

    await act(async () => {
      void hookApi!.start({
        word: "ephemeral",
        providerId: "prov-fast" as ProviderId,
      });
    });

    expect(hookApi!.state.kind).toBe("active");
    expect(container.textContent).toBe("wp-req-1");

    await act(async () => {
      hookApi!.reset();
    });

    expect(cancelledIds).toEqual(["wp-req-1"]);
    expect(hookApi!.state.kind).toBe("idle");
    expect(container.textContent).toBe("idle");

    // Late stream events after reset must be ignored
    await act(async () => {
      callbacks.get("wp-req-1")?.({
        kind: "completed",
        rawJson: '{"word":"ephemeral","lemma":"ephemeral","pos":"adj.","context_meaning":"短暂的","note":""}',
        latencyMs: 50,
      });
    });
    expect(hookApi!.state.kind).toBe("idle");
  });
});
