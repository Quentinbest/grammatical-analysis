// @vitest-environment jsdom
import { act, createElement } from "react";
import { type Root, createRoot } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WordLookupCard } from "../../components/WordLookupCard/index.ts";
import { UI_COPY } from "../../domain/copy.ts";
import { WordPopoverContent } from "../../components/WordPopover/WordPopoverContent.tsx";
import type { WordFollowupStreamEvent } from "../../domain/wordLookup.ts";
import { type WordFollowupTransport, useWordFollowup } from "../useWordFollowup.ts";
import type { WordLookupState } from "../useWordLookup.ts";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

function makeActiveWordState(
  requestId: string,
  word: string,
): Extract<WordLookupState, { readonly kind: "active" }> {
  return {
    kind: "active",
    requestId,
    word,
    contextSentence: `The board refused to ${word} the overrun.`,
    sourceApp: "Preview",
    offline: { kind: "not-found" },
    lookupCount: 1,
    previousLookup: null,
    llm: {
      kind: "ready",
      card: {
        kind: "structured",
        word,
        lemma: word,
        pos: "v.",
        contextMeaning: "批准；认可",
        note: "正式场合表示许可。",
      },
      rawJson: "",
      latencyMs: 120,
    },
    escalation: { kind: "idle" },
  };
}

describe("useWordFollowup", () => {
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

  it("streams token deltas to completion and rejects stale events from superseded requests", async () => {
    const callbacks = new Map<string, (event: WordFollowupStreamEvent) => void>();
    const cancelledIds: string[] = [];

    const transport: WordFollowupTransport = {
      async runWordFollowup(params, onEvent) {
        callbacks.set(params.requestId, onEvent);
      },
      async cancelWordFollowup(requestId) {
        cancelledIds.push(requestId);
      },
    };

    let hookApi: ReturnType<typeof useWordFollowup> | null = null;
    function Harness() {
      const api = useWordFollowup({ scopeKey: "word-req-1", transport });
      hookApi = api;
      return createElement("div", null, api.state.kind);
    }

    await act(async () => {
      root.render(createElement(Harness));
    });

    await act(async () => {
      void hookApi!.ask({
        word: "sanction",
        contextSentence: "The board refused to sanction the overrun.",
        question: "近义词辨析",
      });
    });

    const firstId = Array.from(callbacks.keys())[0]!;
    expect(firstId).toBe("word-fu-1");

    await act(async () => {
      callbacks.get(firstId)!({ kind: "token-delta", chunk: "approve 表示..." });
    });
    expect(hookApi!.state.kind).toBe("streaming");
    if (hookApi!.state.kind === "streaming") {
      expect(hookApi!.state.streamedText).toBe("approve 表示...");
    }

    await act(async () => {
      void hookApi!.ask({
        word: "sanction",
        contextSentence: "The board refused to sanction the overrun.",
        question: "固定搭配",
      });
    });
    expect(cancelledIds).toEqual([firstId]);
    const secondId = Array.from(callbacks.keys())[1]!;

    await act(async () => {
      callbacks.get(firstId)!({
        kind: "completed",
        answer: "STALE ANSWER",
        latencyMs: 50,
      });
    });
    expect(hookApi!.state.kind).toBe("streaming");
    if (hookApi!.state.kind === "streaming") {
      expect(hookApi!.state.requestId).toBe(secondId);
      expect(hookApi!.state.streamedText).toBe("");
    }

    await act(async () => {
      callbacks.get(secondId)!({ kind: "token-delta", chunk: "1. sanction a plan" });
      callbacks.get(secondId)!({
        kind: "completed",
        answer: "1. sanction a plan（批准计划）",
        latencyMs: 245,
        modelLabel: "gpt-4.1",
      });
    });

    expect(hookApi!.state).toEqual({
      kind: "ready",
      requestId: secondId,
      question: "固定搭配",
      answer: "1. sanction a plan（批准计划）",
      latencyMs: 245,
      modelLabel: "gpt-4.1",
    });
  });

  it("cancels in-flight request on word change and on unmount without leaking stale chunks", async () => {
    const callbacks = new Map<string, (event: WordFollowupStreamEvent) => void>();
    const cancelledIds: string[] = [];

    const transport: WordFollowupTransport = {
      async runWordFollowup(params, onEvent) {
        callbacks.set(params.requestId, onEvent);
      },
      async cancelWordFollowup(requestId) {
        cancelledIds.push(requestId);
      },
    };

    let hookApi: ReturnType<typeof useWordFollowup> | null = null;
    function Harness({ scopeKey }: { readonly scopeKey: string }) {
      const api = useWordFollowup({ scopeKey, transport });
      hookApi = api;
      return createElement("div", null, api.state.kind);
    }

    await act(async () => {
      root.render(createElement(Harness, { scopeKey: "word-req-1" }));
    });

    await act(async () => {
      void hookApi!.ask({ word: "sanction", question: "换个例句" });
    });
    const firstId = Array.from(callbacks.keys())[0]!;

    await act(async () => {
      root.render(createElement(Harness, { scopeKey: "word-req-2" }));
    });
    expect(cancelledIds).toEqual([firstId]);
    expect(hookApi!.state.kind).toBe("idle");

    await act(async () => {
      callbacks.get(firstId)!({ kind: "token-delta", chunk: "stale chunk after word switch" });
    });
    expect(hookApi!.state.kind).toBe("idle");

    await act(async () => {
      void hookApi!.ask({ word: "ephemeral", question: "固定搭配" });
    });
    const secondId = Array.from(callbacks.keys())[1]!;

    await act(async () => {
      root.unmount();
    });
    expect(cancelledIds).toEqual([firstId, secondId]);
    root = createRoot(container);
  });

  it("renders preset chips and requests focus in WordPopoverContent follow-up drawer", async () => {
    const onRequestFocus = vi.fn();
    const callbacks = new Map<string, (event: WordFollowupStreamEvent) => void>();

    const transport: WordFollowupTransport = {
      async runWordFollowup(params, onEvent) {
        callbacks.set(params.requestId, onEvent);
      },
      async cancelWordFollowup() {},
    };

    await act(async () => {
      root.render(
        createElement(WordPopoverContent, {
          state: makeActiveWordState("wp-req-1", "sanction"),
          dictStatus: { kind: "ready", entryCount: 100, sizeBytes: 1024 },
          activeDictTabId: "ecdict",
          followupTransport: transport,
          onSpeak: () => {},
          onRetryLlm: () => {},
          onDownloadDict: () => {},
          onAnalyzeContextSentence: () => {},
          onSubmitManualContext: () => {},
          onRequestFocus,
        }),
      );
    });

    const toggle = container.querySelector(
      '[data-testid="wp-followup-toggle"]',
    ) as HTMLButtonElement;
    expect(toggle).not.toBeNull();

    await act(async () => {
      toggle.click();
    });

    expect(container.textContent).toContain("近义词辨析");
    expect(container.textContent).toContain("固定搭配");
    expect(container.textContent).toContain("换个例句");

    const input = container.querySelector(
      `input[aria-label="${UI_COPY.a11y.customFollowupQuestion}"]`,
    ) as HTMLInputElement;
    expect(input).not.toBeNull();
    await act(async () => {
      input.focus();
    });
    expect(onRequestFocus).toHaveBeenCalledTimes(1);

    const synonymBtn = Array.from(container.querySelectorAll("button")).find(
      (btn) => btn.textContent === "近义词辨析",
    );
    expect(synonymBtn).toBeDefined();

    await act(async () => {
      synonymBtn!.click();
    });

    const reqId = Array.from(callbacks.keys())[0]!;
    expect(reqId.startsWith("word-fu-wp-")).toBe(true);

    await act(async () => {
      callbacks.get(reqId)!({
        kind: "completed",
        answer: "sanction 偏正式批准，approve 更通用。",
        latencyMs: 180,
        modelLabel: "gpt-4.1",
      });
    });

    expect(container.textContent).toContain("sanction 偏正式批准，approve 更通用。");
  });

  it("renders follow-up presets in WordLookupCard and cancels cleanly on key remount", async () => {
    const cancelledIds: string[] = [];
    const callbacks = new Map<string, (event: WordFollowupStreamEvent) => void>();

    const transport: WordFollowupTransport = {
      async runWordFollowup(params, onEvent) {
        callbacks.set(params.requestId, onEvent);
      },
      async cancelWordFollowup(requestId) {
        cancelledIds.push(requestId);
      },
    };

    const renderCard = (reqId: string, word: string) =>
      createElement(WordLookupCard, {
        key: reqId,
        state: makeActiveWordState(reqId, word),
        dictStatus: { kind: "ready", entryCount: 100, sizeBytes: 1024 },
        providerId: "prov-strong",
        followupTransport: transport,
        onSpeak: () => {},
        onRetryLlm: () => {},
        onDownloadDict: () => {},
        onAnalyzeContextSentence: () => {},
        onSubmitManualContext: () => {},
      });

    await act(async () => {
      root.render(renderCard("word-req-1", "sanction"));
    });

    const collocationBtn = Array.from(container.querySelectorAll("button")).find(
      (btn) => btn.textContent === "固定搭配",
    );
    expect(collocationBtn).toBeDefined();

    await act(async () => {
      collocationBtn!.click();
    });
    const reqId = Array.from(callbacks.keys())[0]!;
    expect(reqId.startsWith("word-fu-main-")).toBe(true);

    await act(async () => {
      root.render(renderCard("word-req-2", "ephemeral"));
    });

    expect(cancelledIds).toEqual([reqId]);
    await act(async () => {
      callbacks.get(reqId)!({ kind: "token-delta", chunk: "stale bleed" });
    });
    expect(container.textContent).not.toContain("stale bleed");
  });

  it("generates strictly distinct requestIds across unmount and remount with the same prefix", async () => {
    const requestIds: string[] = [];

    const transport: WordFollowupTransport = {
      async runWordFollowup(params) {
        requestIds.push(params.requestId);
      },
      async cancelWordFollowup() {},
    };

    let hookApi: ReturnType<typeof useWordFollowup> | null = null;
    function Harness({ scopeKey }: { readonly scopeKey: string }) {
      const api = useWordFollowup({
        scopeKey,
        transport,
        requestIdPrefix: "word-fu-wp-",
      });
      hookApi = api;
      return createElement("div", null, api.state.kind);
    }

    await act(async () => {
      root.render(createElement(Harness, { scopeKey: "word-req-1" }));
    });
    await act(async () => {
      void hookApi!.ask({ word: "sanction", question: "近义词辨析" });
    });

    await act(async () => {
      root.unmount();
    });
    root = createRoot(container);

    await act(async () => {
      root.render(createElement(Harness, { scopeKey: "word-req-2" }));
    });
    await act(async () => {
      void hookApi!.ask({ word: "ephemeral", question: "固定搭配" });
    });

    expect(requestIds).toHaveLength(2);
    expect(requestIds[0]!.startsWith("word-fu-wp-")).toBe(true);
    expect(requestIds[1]!.startsWith("word-fu-wp-")).toBe(true);
    expect(requestIds[0]).not.toBe(requestIds[1]);
  });
});
