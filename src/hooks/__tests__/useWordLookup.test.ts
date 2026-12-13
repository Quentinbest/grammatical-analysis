// @vitest-environment jsdom
import { act, createElement } from "react";
import { type Root, createRoot } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WordLookupCard } from "../../components/WordLookupCard/index.ts";
import type { ProviderId } from "../../domain/types.ts";
import type {
  RunWordEscalationInput,
  WordEscalationStreamEvent,
  WordLookupStreamEvent,
} from "../../domain/wordLookup.ts";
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

  it("triggers L3 escalation only on manual click, upgrades card in place, and hides pill after completion", async () => {
    const lookupCallbacks = new Map<string, (e: WordLookupStreamEvent) => void>();
    const escCallbacks = new Map<string, (e: WordEscalationStreamEvent) => void>();
    const escCalls: RunWordEscalationInput[] = [];

    const transport: WordLookupTransport = {
      async runWordLookup(params, onEvent) {
        lookupCallbacks.set(params.requestId, onEvent);
      },
      async cancelWordLookup() {},
      async runWordEscalation(params, onEvent) {
        escCalls.push(params);
        escCallbacks.set(params.requestId, onEvent);
      },
      async cancelWordEscalation() {},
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
      if (api.state.kind === "idle") {
        return createElement("div", null, "idle");
      }
      return createElement(WordLookupCard, {
        state: api.state,
        dictStatus: api.dictStatus,
        onSpeak: () => {},
        onRetryLlm: () => {},
        onDownloadDict: () => {},
        onEscalate: () => void api.escalate({ mainProviderId: "prov-strong" as ProviderId }),
        onCancelEscalation: () => void api.cancelEscalation(),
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
        word: "boil",
        contextSentence: "We shouldn't try to boil the ocean in v1.",
        providerId: "prov-fast" as ProviderId,
      });
    });
    const reqId = Array.from(lookupCallbacks.keys())[0]!;

    await act(async () => {
      lookupCallbacks.get(reqId)!({
        kind: "completed",
        rawJson: JSON.stringify({
          word: "boil",
          lemma: "boil",
          pos: "v.",
          context_meaning: "煮沸",
          note: "字面意思",
          escalate: "IDIOM_METAPHOR",
        }),
        latencyMs: 180,
        modelLabel: "gpt-4.1-mini",
        escalationAvailable: true,
        l2ProviderId: "prov-fast",
      });
    });

    expect(escCalls).toHaveLength(0);
    const pill = container.querySelector('[data-testid="word-escalate-btn"]') as HTMLButtonElement;
    expect(pill).not.toBeNull();
    expect(pill.textContent).toBe("深度辨析");

    await act(async () => {
      pill.click();
    });

    expect(escCalls).toHaveLength(1);
    expect(escCalls[0]!.requestId).toMatch(/^word-esc-main-\d+$/);
    expect(escCalls[0]!.escalateReason).toBe("IDIOM_METAPHOR");
    expect(container.textContent).toContain("强模型深度辨析中…");

    const escId = escCalls[0]!.requestId;
    await act(async () => {
      escCallbacks.get(escId)!({
        kind: "completed",
        rawJson: JSON.stringify({
          word: "boil",
          lemma: "boil",
          pos: "phr.",
          context_meaning: "做徒劳无功的庞大工程",
          note: "boil the ocean 是常见习语。",
          escalate: "NONE",
        }),
        latencyMs: 620,
        modelLabel: "gpt-4.1-mini -> claude-sonnet-4",
      });
    });

    expect(container.textContent).toContain("做徒劳无功的庞大工程");
    expect(container.textContent).toContain("gpt-4.1-mini -> claude-sonnet-4");
    expect(container.querySelector('[data-testid="word-escalate-btn"]')).toBeNull();
  });

  it("cancels active escalation on word switch and preserves L2 card on L3 error", async () => {
    const lookupCallbacks = new Map<string, (e: WordLookupStreamEvent) => void>();
    const escCallbacks = new Map<string, (e: WordEscalationStreamEvent) => void>();
    const cancelledEscIds: string[] = [];

    const transport: WordLookupTransport = {
      async runWordLookup(params, onEvent) {
        lookupCallbacks.set(params.requestId, onEvent);
      },
      async cancelWordLookup() {},
      async runWordEscalation(params, onEvent) {
        escCallbacks.set(params.requestId, onEvent);
      },
      async cancelWordEscalation(requestId) {
        cancelledEscIds.push(requestId);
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
      const api = useWordLookup({ transport });
      hookApi = api;
      if (api.state.kind === "idle") {
        return createElement("div", null, "idle");
      }
      return createElement(WordLookupCard, {
        state: api.state,
        dictStatus: api.dictStatus,
        onSpeak: () => {},
        onRetryLlm: () => {},
        onDownloadDict: () => {},
        onEscalate: () => void api.escalate({ mainProviderId: "prov-strong" as ProviderId }),
        onCancelEscalation: () => void api.cancelEscalation(),
        onAnalyzeContextSentence: () => {},
        onSubmitManualContext: () => {},
      });
    }

    await act(async () => {
      root.render(createElement(Harness));
    });
    await flushMicrotasks();

    await act(async () => {
      void hookApi!.start({ word: "boil", providerId: "prov-fast" as ProviderId });
    });
    const req1 = Array.from(lookupCallbacks.keys())[0]!;
    await act(async () => {
      lookupCallbacks.get(req1)!({
        kind: "completed",
        rawJson: JSON.stringify({
          word: "boil",
          context_meaning: "L2保留释义",
          note: "L2保留笔记",
          escalate: "IDIOM_METAPHOR",
        }),
        latencyMs: 120,
        modelLabel: "gpt-4.1-mini",
        escalationAvailable: true,
      });
    });

    await act(async () => {
      void hookApi!.escalate({ mainProviderId: "prov-strong" as ProviderId });
    });
    const esc1 = Array.from(escCallbacks.keys())[0]!;

    await act(async () => {
      escCallbacks.get(esc1)!({
        kind: "failed",
        code: "rate-limit",
        message: "upstream 429",
      });
    });

    expect(container.textContent).toContain("L2保留释义");
    expect(container.textContent).toContain("L2保留笔记");
    expect(container.textContent).toContain("upstream 429");

    await act(async () => {
      void hookApi!.escalate({ mainProviderId: "prov-strong" as ProviderId });
    });
    const esc2 = Array.from(escCallbacks.keys())[1]!;
    expect(esc2).not.toBe(esc1);

    await act(async () => {
      void hookApi!.start({ word: "sanction", providerId: "prov-fast" as ProviderId });
    });
    expect(cancelledEscIds).toContain(esc2);
  });

  it("hides escalation trigger on cached upgraded result or when L3 matches L2", async () => {
    const lookupCallbacks = new Map<string, (e: WordLookupStreamEvent) => void>();

    const transport: WordLookupTransport = {
      async runWordLookup(params, onEvent) {
        lookupCallbacks.set(params.requestId, onEvent);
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
      if (api.state.kind === "idle") {
        return createElement("div", null, "idle");
      }
      return createElement(WordLookupCard, {
        state: api.state,
        dictStatus: api.dictStatus,
        onSpeak: () => {},
        onRetryLlm: () => {},
        onDownloadDict: () => {},
        onEscalate: () => void api.escalate(),
        onAnalyzeContextSentence: () => {},
        onSubmitManualContext: () => {},
      });
    }

    await act(async () => {
      root.render(createElement(Harness));
    });
    await flushMicrotasks();

    await act(async () => {
      void hookApi!.start({ word: "boil", providerId: "prov-fast" as ProviderId });
    });
    const req1 = Array.from(lookupCallbacks.keys())[0]!;
    await act(async () => {
      lookupCallbacks.get(req1)!({
        kind: "completed",
        rawJson: JSON.stringify({
          word: "boil",
          context_meaning: "做徒劳无功的庞大工程",
          escalate: "IDIOM_METAPHOR",
        }),
        latencyMs: 0,
        cached: true,
        modelLabel: "gpt-4.1-mini -> claude-sonnet-4",
        escalationAvailable: false,
      });
    });

    expect(container.textContent).toContain("本地缓存");
    expect(container.querySelector('[data-testid="word-escalate-btn"]')).toBeNull();

    await act(async () => {
      void hookApi!.start({ word: "sanction", providerId: "prov-strong" as ProviderId });
    });
    const req2 = Array.from(lookupCallbacks.keys())[1]!;
    await act(async () => {
      lookupCallbacks.get(req2)!({
        kind: "completed",
        rawJson: JSON.stringify({
          word: "sanction",
          context_meaning: "批准",
          escalate: "MISSING_SENSE",
        }),
        latencyMs: 150,
        modelLabel: "claude-sonnet-4",
        escalationAvailable: false,
      });
    });
    expect(container.querySelector('[data-testid="word-escalate-btn"]')).toBeNull();
  });
});
