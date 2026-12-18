// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProviderId } from "../../../domain/types.ts";
import type { WordLookupEntry } from "../../../domain/wordLookup.ts";
import type { VocabStoryTransport } from "../../../hooks/useVocabStoryReview.ts";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  Channel: class MockChannel {
    onmessage: ((event: unknown) => void) | null = null;
  },
}));

import { VocabTab } from "../VocabTab.tsx";

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe("VocabTab Variant A", () => {
  let container: HTMLDivElement;
  let root: Root;

  const now = Date.now();
  const sampleEntries: WordLookupEntry[] = [
    {
      id: "wl-1",
      word: "ubiquitous",
      wordLower: "ubiquitous",
      lemma: "ubiquitous",
      contextNote: "无处不在的",
      sourceSentence: "Smartphones are ubiquitous in modern offices.",
      sourceApp: "Safari",
      lookupCount: 5,
      firstLookedUpAt: now - 3 * 86_400_000,
      lastLookedUpAt: now - 3_600_000,
    },
    {
      id: "wl-2",
      word: "boil the ocean",
      wordLower: "boil the ocean",
      lemma: "boil the ocean",
      contextNote: "做不切实际的庞大计划",
      sourceSentence: "We shouldn't try to boil the ocean in v1.",
      sourceApp: "Chrome",
      lookupCount: 3,
      firstLookedUpAt: now - 20 * 86_400_000,
      lastLookedUpAt: now - 15 * 86_400_000,
    },
    {
      id: "wl-3",
      word: "candor",
      wordLower: "candor",
      lemma: "candor",
      contextNote: "坦诚",
      sourceSentence: "She spoke with candor.",
      sourceApp: "Notes",
      lookupCount: 1,
      firstLookedUpAt: now - 2 * 86_400_000,
      lastLookedUpAt: now - 2 * 86_400_000,
    },
  ];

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
    vi.useRealTimers();
    container.remove();
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  it("switches across all, blindspot, and weekly filters and submits Good/Again FSRS ratings", async () => {
    const ratingCalls: Array<{ word: string; rating: number }> = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_due_review_words") return [];
      if (cmd === "list_blindspot_word_lookups") {
        return sampleEntries.filter((e) => e.lookupCount >= 3);
      }
      if (cmd === "list_recent_word_lookups_with_contexts") {
        return sampleEntries
          .filter((e) => e.lastLookedUpAt >= now - 7 * 86_400_000)
          .map((e) => ({ ...e, contexts: [] }));
      }
      if (cmd === "submit_word_review_rating") {
        const word = String(args?.word ?? "");
        const rating = Number(args?.rating ?? 0);
        ratingCalls.push({ word, rating });
        return {
          cardId: `word:${word}`,
          stability: rating === 3 ? 3.7 : 0.48,
          difficulty: rating === 3 ? 5.16 : 7.6,
          dueAt: now + (rating === 3 ? 4 * 86_400_000 : 3_600_000),
          reps: 1,
          lapses: rating === 1 ? 1 : 0,
          updatedAt: now,
        };
      }
      return [];
    });

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          selectedProviderId: "prov-openai" as ProviderId,
          formatTimestamp: () => "刚刚",
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    expect(container.querySelectorAll(".vocab-item-block")).toHaveLength(3);

    const blindspotTab = container.querySelector<HTMLButtonElement>(
      '[data-vocab-filter="blindspot"]',
    );
    await act(async () => {
      blindspotTab?.click();
    });
    await flushMicrotasks();
    expect(container.querySelectorAll(".vocab-item-block")).toHaveLength(2);
    expect(container.querySelector('[data-vocab-word="candor"]')).toBeNull();

    const weeklyTab = container.querySelector<HTMLButtonElement>('[data-vocab-filter="weekly"]');
    await act(async () => {
      weeklyTab?.click();
    });
    await flushMicrotasks();
    expect(container.querySelectorAll(".vocab-item-block")).toHaveLength(2);
    expect(container.querySelector('[data-vocab-word="boil the ocean"]')).toBeNull();

    const goodBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="已掌握 ubiquitous"]',
    );
    await act(async () => {
      goodBtn?.click();
    });
    await flushMicrotasks();

    const againBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="仍模糊 candor"]',
    );
    await act(async () => {
      againBtn?.click();
    });
    await flushMicrotasks();

    expect(ratingCalls).toEqual([
      { word: "ubiquitous", rating: 3 },
      { word: "candor", rating: 1 },
    ]);
    expect(goodBtn?.classList.contains("is-selected")).toBe(true);
    expect(againBtn?.classList.contains("is-selected")).toBe(true);
    expect(container.textContent).toContain("已掌握 · 4天后复习");
    expect(container.textContent).toContain("仍模糊 · 稍后复习");
  });

  it("streams a contextual review story and focuses/expands a word when its highlight is clicked", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "list_due_review_words") return [];
      if (cmd === "list_word_lookup_contexts") {
        return [
          {
            id: "wlc-1",
            wordLower: "boil the ocean",
            contextHash: "abc",
            sourceSentence: "We shouldn't try to boil the ocean in v1.",
            contextNote: "做不切实际的庞大计划",
            sourceApp: "Chrome",
            seenCount: 3,
            firstSeenAt: now - 10_000,
            lastSeenAt: now - 1_000,
          },
        ];
      }
      return [];
    });

    const storyTransport: VocabStoryTransport = {
      runVocabStoryReview: vi.fn(async (_params, onEvent) => {
        onEvent({
          kind: "completed",
          story: "Sensors became **ubiquitous**, yet we refused to **boil the ocean**.",
          latencyMs: 95,
          modelLabel: "gpt-test",
        });
      }),
      cancelVocabStoryReview: vi.fn(async () => {}),
    };

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          selectedProviderId: "prov-openai" as ProviderId,
          formatTimestamp: () => "刚刚",
          onClose: () => {},
          storyTransport,
        }),
      );
    });
    await flushMicrotasks();

    const genBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "生成语境复习短文",
    );
    await act(async () => {
      genBtn?.click();
    });
    await flushMicrotasks();

    const idiomHighlight = container.querySelector<HTMLButtonElement>(
      '.vocab-story-highlight[data-story-word="boil the ocean"]',
    );
    expect(idiomHighlight).not.toBeNull();

    await act(async () => {
      idiomHighlight?.click();
    });
    await flushMicrotasks();

    const focusedCard = container.querySelector('[data-vocab-word="boil the ocean"]');
    expect(focusedCard?.classList.contains("is-focused")).toBe(true);
    expect(focusedCard?.textContent).toContain("We shouldn't try to boil the ocean in v1.");
  });

  it("focuses saved short and stem-changing words when inflected story highlights are clicked", async () => {
    const shortEntries: WordLookupEntry[] = [
      {
        id: "wl-rely",
        word: "rely",
        wordLower: "rely",
        lemma: "rely",
        contextNote: "依赖",
        sourceSentence: "We rely on local storage.",
        sourceApp: "Safari",
        lookupCount: 3,
        firstLookedUpAt: now - 3_600_000,
        lastLookedUpAt: now - 1_000,
      },
      {
        id: "wl-opt",
        word: "opt",
        wordLower: "opt",
        lemma: "opt",
        contextNote: "选择",
        sourceSentence: "They opt for simplicity.",
        sourceApp: "Safari",
        lookupCount: 3,
        firstLookedUpAt: now - 3_600_000,
        lastLookedUpAt: now - 2_000,
      },
      {
        id: "wl-cite",
        word: "cite",
        wordLower: "cite",
        lemma: "cite",
        contextNote: "引用",
        sourceSentence: "Always cite primary sources.",
        sourceApp: "Safari",
        lookupCount: 3,
        firstLookedUpAt: now - 3_600_000,
        lastLookedUpAt: now - 3_000,
      },
      {
        id: "wl-stop",
        word: "stop",
        wordLower: "stop",
        lemma: "stop",
        contextNote: "停止",
        sourceSentence: "Stop before over-engineering.",
        sourceApp: "Safari",
        lookupCount: 3,
        firstLookedUpAt: now - 3_600_000,
        lastLookedUpAt: now - 4_000,
      },
    ];

    invokeMock.mockImplementation(async () => []);

    const storyTransport: VocabStoryTransport = {
      runVocabStoryReview: vi.fn(async (_params, onEvent) => {
        onEvent({
          kind: "completed",
          story:
            "Engineers **relied** on tests, **opted** out of bloat, kept **citing** facts, and **stopped** early.",
          latencyMs: 80,
          modelLabel: "gpt-test",
        });
      }),
      cancelVocabStoryReview: vi.fn(async () => {}),
    };

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: shortEntries,
          selectedProviderId: "prov-openai" as ProviderId,
          formatTimestamp: () => "刚刚",
          onClose: () => {},
          storyTransport,
        }),
      );
    });
    await flushMicrotasks();

    const genBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "生成语境复习短文",
    );
    await act(async () => {
      genBtn?.click();
    });
    await flushMicrotasks();

    for (const [highlight, expectedWord] of [
      ["relied", "rely"],
      ["opted", "opt"],
      ["citing", "cite"],
      ["stopped", "stop"],
    ] as const) {
      const btn = container.querySelector<HTMLButtonElement>(
        `.vocab-story-highlight[data-story-word="${highlight}"]`,
      );
      expect(btn).not.toBeNull();
      await act(async () => {
        btn?.click();
      });
      await flushMicrotasks();
      const card = container.querySelector(`[data-vocab-word="${expectedWord}"]`);
      expect(card?.classList.contains("is-focused")).toBe(true);
    }
  });

  it("fetches all 5 contexts on expand even after weekly preview seeded 3 contexts", async () => {
    const fiveContexts = Array.from({ length: 5 }, (_, idx) => ({
      id: `wlc-${idx + 1}`,
      wordLower: "ubiquitous",
      contextHash: `hash-${idx + 1}`,
      sourceSentence: `Ubiquitous context sentence #${idx + 1}.`,
      contextNote: "无处不在的",
      sourceApp: "Safari",
      seenCount: 1,
      firstSeenAt: now - (idx + 1) * 10_000,
      lastSeenAt: now - (idx + 1) * 1_000,
    }));

    const fullFetchCalls: string[] = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_due_review_words") return [];
      if (cmd === "list_recent_word_lookups_with_contexts") {
        return [{ ...sampleEntries[0]!, contexts: fiveContexts.slice(0, 3) }];
      }
      if (cmd === "list_word_lookup_contexts") {
        fullFetchCalls.push(String(args?.word ?? ""));
        return fiveContexts;
      }
      return [];
    });

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          selectedProviderId: "prov-openai" as ProviderId,
          formatTimestamp: () => "刚刚",
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    const weeklyTab = container.querySelector<HTMLButtonElement>('[data-vocab-filter="weekly"]');
    await act(async () => {
      weeklyTab?.click();
    });
    await flushMicrotasks();

    const expandBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="Contexts for ubiquitous"]',
    );
    expect(expandBtn).not.toBeNull();
    await act(async () => {
      expandBtn?.click();
    });
    await flushMicrotasks();

    expect(fullFetchCalls).toEqual(["ubiquitous"]);
    const renderedContexts = container.querySelectorAll(".vocab-context-item");
    expect(renderedContexts).toHaveLength(5);
    expect(container.textContent).toContain("Ubiquitous context sentence #5.");
  });

  it("uses vocab-expand-btn on context expand buttons instead of vocab-delete-btn", async () => {
    invokeMock.mockImplementation(async () => []);

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          formatTimestamp: () => "刚刚",
          onDeleteWordLookup: vi.fn(async () => {}),
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    const expandBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="Contexts for ubiquitous"]',
    );
    expect(expandBtn).not.toBeNull();
    expect(expandBtn?.classList.contains("vocab-expand-btn")).toBe(true);
    expect(expandBtn?.classList.contains("vocab-delete-btn")).toBe(false);
  });

  it("defers deletion behind an Undo toast and restores entry when cancelled", async () => {
    vi.useFakeTimers();
    invokeMock.mockImplementation(async () => []);
    const onDelete = vi.fn(async () => {});

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          formatTimestamp: () => "刚刚",
          onDeleteWordLookup: onDelete,
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    const deleteBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="Delete ubiquitous"]',
    );
    act(() => {
      deleteBtn?.click();
    });

    expect(onDelete).not.toHaveBeenCalled();
    expect(container.querySelector('[data-vocab-word="ubiquitous"]')).toBeNull();
    const toast = container.querySelector<HTMLElement>('.vocab-undo-toast[role="status"]');
    expect(toast).not.toBeNull();
    expect(toast?.textContent).toContain("ubiquitous");

    const undoBtn = toast?.querySelector<HTMLButtonElement>(".vocab-undo-btn");
    expect(undoBtn?.textContent?.trim()).toBe("撤销");
    act(() => {
      undoBtn?.click();
    });

    expect(container.querySelector('[data-vocab-word="ubiquitous"]')).not.toBeNull();
    expect(container.querySelector(".vocab-undo-toast")).toBeNull();

    act(() => {
      vi.advanceTimersByTime(5_000);
    });
    expect(onDelete).not.toHaveBeenCalled();
  });

  it("commits deletion after 5000ms and flushes prior pending delete when another starts", async () => {
    vi.useFakeTimers();
    invokeMock.mockImplementation(async () => []);
    const onDelete = vi.fn(async () => {});

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          formatTimestamp: () => "刚刚",
          onDeleteWordLookup: onDelete,
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    act(() => {
      container.querySelector<HTMLButtonElement>('button[aria-label="Delete ubiquitous"]')?.click();
    });
    act(() => {
      vi.advanceTimersByTime(2_000);
    });
    expect(onDelete).not.toHaveBeenCalled();

    act(() => {
      container.querySelector<HTMLButtonElement>('button[aria-label="Delete candor"]')?.click();
    });
    expect(onDelete).toHaveBeenCalledTimes(1);
    expect(onDelete).toHaveBeenCalledWith("wl-1");

    act(() => {
      vi.advanceTimersByTime(5_000);
    });
    expect(onDelete).toHaveBeenCalledTimes(2);
    expect(onDelete).toHaveBeenLastCalledWith("wl-3");
    expect(container.querySelector(".vocab-undo-toast")).toBeNull();
  });

  it("flushes pending deletion on unmount", async () => {
    vi.useFakeTimers();
    invokeMock.mockImplementation(async () => []);
    const onDelete = vi.fn(async () => {});

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          formatTimestamp: () => "刚刚",
          onDeleteWordLookup: onDelete,
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    act(() => {
      container.querySelector<HTMLButtonElement>('button[aria-label="Delete candor"]')?.click();
    });
    expect(onDelete).not.toHaveBeenCalled();

    act(() => {
      root.unmount();
    });
    expect(onDelete).toHaveBeenCalledTimes(1);
    expect(onDelete).toHaveBeenCalledWith("wl-3");
  });
});
