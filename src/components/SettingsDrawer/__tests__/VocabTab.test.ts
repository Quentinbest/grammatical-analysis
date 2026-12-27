// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UI_COPY } from "../../../domain/copy.ts";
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

  it("switches across all, blindspot, and weekly filters and submits 4-button FSRS ratings", async () => {
    const ratingCalls: Array<{ word: string; rating: number }> = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_fsrs_desired_retention") return 0.9;
      if (cmd === "get_ankiconnect_config") {
        return { url: "http://127.0.0.1:8765", deck: "Default", model: "Basic" };
      }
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
          stability: rating >= 3 ? 3.7 : 0.48,
          difficulty: rating >= 3 ? 5.16 : 7.6,
          dueAt: now + (rating === 4 ? 8 * 86_400_000 : rating === 3 ? 4 * 86_400_000 : rating === 2 ? 2 * 86_400_000 : 3_600_000),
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
      'button[aria-label="良好 ubiquitous"]',
    );
    await act(async () => {
      goodBtn?.click();
    });
    await flushMicrotasks();

    const easyBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="简单 ubiquitous"]',
    );
    await act(async () => {
      easyBtn?.click();
    });
    await flushMicrotasks();

    const hardBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="困难 candor"]',
    );
    await act(async () => {
      hardBtn?.click();
    });
    await flushMicrotasks();

    const againBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="忘记 candor"]',
    );
    await act(async () => {
      againBtn?.click();
    });
    await flushMicrotasks();

    expect(ratingCalls).toEqual([
      { word: "ubiquitous", rating: 3 },
      { word: "ubiquitous", rating: 4 },
      { word: "candor", rating: 2 },
      { word: "candor", rating: 1 },
    ]);
    expect(easyBtn?.classList.contains("is-selected")).toBe(true);
    expect(againBtn?.classList.contains("is-selected")).toBe(true);
    expect(container.textContent).toContain("简单 · 8天后复习");
    expect(container.textContent).toContain("忘记 · 稍后复习");
  });

  it("updates desired retention and runs AnkiConnect connection test and sync", async () => {
    const retentionUpdates: number[] = [];
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_fsrs_desired_retention") return 0.9;
      if (cmd === "set_fsrs_desired_retention") {
        const val = Number(args?.retention ?? 0.9);
        retentionUpdates.push(val);
        return val;
      }
      if (cmd === "get_ankiconnect_config") {
        return { url: "http://127.0.0.1:8765", deck: "English", model: "Basic" };
      }
      if (cmd === "check_ankiconnect_status") {
        return {
          connected: true,
          version: 6,
          decks: ["Default", "English"],
          models: ["Basic"],
          error: null,
        };
      }
      if (cmd === "sync_words_to_ankiconnect") {
        return { added: 2, updated: 1, skipped: 0 };
      }
      return [];
    });

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          formatTimestamp: () => "刚刚",
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    const slider = container.querySelector<HTMLInputElement>(
      'input[aria-label="目标记忆保留率"]',
    );
    expect(slider).not.toBeNull();
    expect(slider?.value).toBe("0.9");

    await act(async () => {
      if (slider) {
        const setter = Object.getOwnPropertyDescriptor(
          HTMLInputElement.prototype,
          "value",
        )?.set;
        setter?.call(slider, "0.85");
        slider.dispatchEvent(new Event("input", { bubbles: true }));
        slider.dispatchEvent(new Event("change", { bubbles: true }));
      }
    });
    await flushMicrotasks();
    expect(retentionUpdates).toContain(0.85);
    expect(container.textContent).toContain("85% (0.85)");

    const testBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "测试连接",
    );
    await act(async () => {
      testBtn?.click();
    });
    await flushMicrotasks();
    expect(container.textContent).toContain("已连接 AnkiConnect v6");
    expect(container.textContent).toContain("Default、English");

    const syncBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "同步到 Anki",
    );
    await act(async () => {
      syncBtn?.click();
    });
    await flushMicrotasks();
    expect(container.textContent).toContain("已同步到 Anki：新增 2 · 更新 1 · 跳过 0");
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
      `button[aria-label="${UI_COPY.a11y.wordContexts("ubiquitous")}"]`,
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
      `button[aria-label="${UI_COPY.a11y.wordContexts("ubiquitous")}"]`,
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
      `button[aria-label="${UI_COPY.a11y.deleteWord("ubiquitous")}"]`,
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
      container.querySelector<HTMLButtonElement>(`button[aria-label="${UI_COPY.a11y.deleteWord("ubiquitous")}"]`)?.click();
    });
    act(() => {
      vi.advanceTimersByTime(2_000);
    });
    expect(onDelete).not.toHaveBeenCalled();

    act(() => {
      container.querySelector<HTMLButtonElement>(`button[aria-label="${UI_COPY.a11y.deleteWord("candor")}"]`)?.click();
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
      container.querySelector<HTMLButtonElement>(`button[aria-label="${UI_COPY.a11y.deleteWord("candor")}"]`)?.click();
    });
    expect(onDelete).not.toHaveBeenCalled();

    act(() => {
      root.unmount();
    });
    expect(onDelete).toHaveBeenCalledTimes(1);
    expect(onDelete).toHaveBeenCalledWith("wl-3");
  });

  it("uses auto scrollIntoView behavior when prefers-reduced-motion is reduce and smooth otherwise", async () => {
    invokeMock.mockImplementation(async () => []);
    const originalMatchMedia = window.matchMedia;
    let reducedMotion = true;
    window.matchMedia = vi.fn((query: string) => ({
      matches: query === "(prefers-reduced-motion: reduce)" ? reducedMotion : false,
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => true,
    })) as unknown as typeof window.matchMedia;

    const transport: VocabStoryTransport = {
      runVocabStoryReview: vi.fn(async (_params, onEvent) => {
        onEvent({
          kind: "completed",
          story: "The **ubiquitous** sign appeared.",
          latencyMs: 50,
          modelLabel: "Mock",
        });
      }),
      cancelVocabStoryReview: vi.fn(async () => {}),
    };

    try {
      await act(async () => {
        root.render(
          createElement(VocabTab, {
            wordLookups: sampleEntries,
            formatTimestamp: () => "刚刚",
            storyTransport: transport,
            onClose: () => {},
          }),
        );
      });
      await flushMicrotasks();

      const genBtn = Array.from(container.querySelectorAll("button")).find((btn) =>
        btn.textContent?.includes("生成语境复习短文"),
      );
      await act(async () => {
        genBtn?.click();
      });
      await flushMicrotasks();

      const itemEl = container.querySelector<HTMLElement>('[data-vocab-word="ubiquitous"]');
      const scrollSpy = vi.fn();
      if (itemEl) {
        itemEl.scrollIntoView = scrollSpy;
      }

      const highlightBtn = container.querySelector<HTMLButtonElement>(
        '.vocab-story-highlight[data-story-word="ubiquitous"]',
      );
      expect(highlightBtn).not.toBeNull();

      await act(async () => {
        highlightBtn?.click();
      });
      expect(scrollSpy).toHaveBeenLastCalledWith({ behavior: "auto", block: "nearest" });

      reducedMotion = false;
      await act(async () => {
        highlightBtn?.click();
      });
      expect(scrollSpy).toHaveBeenLastCalledWith({ behavior: "smooth", block: "nearest" });
    } finally {
      window.matchMedia = originalMatchMedia;
    }
  });

  it("supports due filter tab, prioritizes due/high-count words in story review, and sends scoped Anki sync", async () => {
    const syncCalls: Array<Record<string, unknown>> = [];
    const dueRows = [
      {
        ...sampleEntries[2]!,
        fsrs: {
          cardId: "word:candor",
          stability: 1.5,
          difficulty: 5.0,
          dueAt: now - 1_000,
          reps: 2,
          lapses: 0,
          updatedAt: now - 86_400_000,
        },
      },
    ];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_fsrs_desired_retention") return 0.9;
      if (cmd === "get_ankiconnect_config") {
        return { url: "http://127.0.0.1:8765", deck: "Default", model: "Basic" };
      }
      if (cmd === "list_due_review_words") return dueRows;
      if (cmd === "sync_words_to_ankiconnect") {
        syncCalls.push(args ?? {});
        return { added: 1, updated: 0, skipped: 0, failed: 0, errors: [] };
      }
      return [];
    });

    const storyWordsCaptured: string[][] = [];
    const storyTransport: VocabStoryTransport = {
      runVocabStoryReview: vi.fn(async (params, onEvent) => {
        storyWordsCaptured.push(params.words.map((w: { readonly word: string }) => w.word));
        onEvent({
          kind: "completed",
          story: "With **candor** and **ubiquitous** focus.",
          latencyMs: 30,
          modelLabel: "gpt-test",
        });
      }),
      cancelVocabStoryReview: vi.fn(async () => {}),
    };

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: sampleEntries,
          formatTimestamp: () => "刚刚",
          storyTransport,
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    // Story generation on "all" prioritizes due word ("candor") first, then highest lookupCount ("ubiquitous")
    const genBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "生成语境复习短文",
    );
    await act(async () => {
      genBtn?.click();
    });
    await flushMicrotasks();
    expect(storyWordsCaptured[0]).toEqual(["candor", "ubiquitous", "boil the ocean"]);

    // Switch to "due" tab
    const dueTab = container.querySelector<HTMLButtonElement>('[data-vocab-filter="due"]');
    expect(dueTab?.textContent).toContain("待复习 (1)");
    await act(async () => {
      dueTab?.click();
    });
    await flushMicrotasks();
    expect(container.querySelectorAll(".vocab-item-block")).toHaveLength(1);
    expect(container.querySelector('[data-vocab-word="candor"]')).not.toBeNull();

    // Toolbar Anki sync under "due" tab sends scope: { kind: "due" }
    const syncBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "同步到 Anki",
    );
    await act(async () => {
      syncBtn?.click();
    });
    await flushMicrotasks();
    expect(syncCalls[0]?.scope).toEqual({ kind: "due" });
  });
});
