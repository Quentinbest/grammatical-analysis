// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UI_COPY } from "../../../domain/copy.ts";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

import { AnkiSyncButton } from "../../AnkiSyncButton.tsx";
import { WordEncounterTimeline } from "../WordEncounterTimeline.tsx";

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe("WordEncounterTimeline and AnkiSyncButton", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT =
      true;
    (window as unknown as { __TAURI_INTERNALS__: Record<string, unknown> }).__TAURI_INTERNALS__ =
      {};
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
    invokeMock.mockReset();
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  it("starts collapsed by default, gates lazy-load on isStreaming=false, and hands off sentences", async () => {
    const now = Date.now();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "list_word_lookup_contexts") {
        return [
          {
            id: "ctx-1",
            wordLower: "sanction",
            contextHash: "h1",
            sourceSentence: "The board refused to sanction the overrun.",
            contextNote: "批准",
            sourceApp: "Safari",
            seenCount: 2,
            firstSeenAt: now - 60_000,
            lastSeenAt: now - 10_000,
          },
        ];
      }
      return null;
    });

    await act(async () => {
      root.render(
        createElement(WordEncounterTimeline, {
          word: "sanction",
          lookupCount: 3,
          scopeKey: "req-1:sanction:3",
          isStreaming: true,
          compact: true,
          dismissPopoverOnHandoff: false,
        }),
      );
    });
    await flushMicrotasks();

    const toggle = container.querySelector<HTMLButtonElement>('[data-testid="word-encounter-toggle"]');
    expect(toggle).not.toBeNull();
    expect(toggle?.getAttribute("aria-expanded")).toBe("false");
    expect(toggle?.textContent).toContain("已遇 3 次 · 展开时间线");
    expect(invokeMock).not.toHaveBeenCalled();

    // Expand while still streaming -> must NOT fetch yet
    await act(async () => {
      toggle?.click();
    });
    await flushMicrotasks();
    expect(invokeMock).not.toHaveBeenCalled();
    expect(container.textContent).toContain("等待本次释义写入后刷新时间线");

    // Streaming finishes -> triggers lazy-load
    await act(async () => {
      root.render(
        createElement(WordEncounterTimeline, {
          word: "sanction",
          lookupCount: 3,
          scopeKey: "req-1:sanction:3",
          isStreaming: false,
          compact: true,
          dismissPopoverOnHandoff: false,
        }),
      );
    });
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("list_word_lookup_contexts", { word: "sanction" });
    expect(container.querySelector("mark.wet-mark")?.textContent).toBe("sanction");
    expect(container.textContent).toContain("批准");
    expect(container.textContent).toContain("Safari");
    expect(container.textContent).toContain("×2");

    const handoffBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.analyzeEncounterSentence}"]`,
    );
    expect(handoffBtn).not.toBeNull();
    await act(async () => {
      handoffBtn?.click();
    });
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("handoff_sentence_to_main", {
      sentence: "The board refused to sanction the overrun.",
      dismissPopover: false,
    });
  });

  it("syncs a single word via AnkiSyncButton and respects disabled streaming guard", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "sync_words_to_ankiconnect") {
        return { added: 1, updated: 0, skipped: 0, failed: 0, errors: [] };
      }
      return null;
    });

    await act(async () => {
      root.render(
        createElement(AnkiSyncButton, {
          word: "Sanction",
          scopeKey: "req-1",
          disabled: true,
          compact: true,
        }),
      );
    });

    const btn = container.querySelector<HTMLButtonElement>('[data-testid="anki-quick-sync-btn"]');
    expect(btn?.disabled).toBe(true);
    await act(async () => {
      btn?.click();
    });
    expect(invokeMock).not.toHaveBeenCalled();

    await act(async () => {
      root.render(
        createElement(AnkiSyncButton, {
          word: "Sanction",
          scopeKey: "req-1",
          disabled: false,
          compact: true,
        }),
      );
    });

    await act(async () => {
      btn?.click();
    });
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("sync_words_to_ankiconnect", {
      scope: { kind: "words", words: ["sanction"] },
    });
    expect(btn?.textContent?.trim()).toBe("✓ Anki");
  });
});
