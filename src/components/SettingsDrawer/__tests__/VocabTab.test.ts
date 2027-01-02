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

  it("switches across all, blindspot, and weekly filters, removes legacy inline ratings, and creates sense flashcards", async () => {
    const createdCards: Array<Record<string, unknown>> = [];
    const openedReviewWindow = vi.fn();
    const savedFlashcardSettings: Array<Record<string, unknown>> = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_fsrs_desired_retention") return 0.9;
      if (cmd === "get_flashcard_settings") {
        return {
          ratingMode: "4-key",
          learningStepsEnabled: true,
          dailyNewLimit: 20,
          desiredRetention: 0.9,
        };
      }
      if (cmd === "set_flashcard_settings") {
        savedFlashcardSettings.push((args?.settings as Record<string, unknown>) ?? {});
        return args?.settings;
      }
      if (cmd === "open_flashcard_review_window") {
        openedReviewWindow();
        return null;
      }
      if (cmd === "quick_create_flashcard") {
        const input = (args?.input as Record<string, unknown>) ?? {};
        createdCards.push(input);
        return {
          card: {
            id: "fc-new-1",
            word: String(input.word ?? ""),
            wordLower: String(input.word ?? "").toLowerCase(),
            lemma: String(input.lemma ?? ""),
            pos: "",
            phonetic: "",
            sourceSentence: String(input.sourceSentence ?? ""),
            contextHash: "h2",
            senseMeaning: String(input.senseMeaning ?? ""),
            dictGloss: "",
            sourceApp: String(input.sourceApp ?? ""),
            status: "active",
            learningStep: null,
            createdAt: now,
            updatedAt: now,
          },
          generatedExample: false,
        };
      }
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
    // Legacy inline FSRS_RATINGS buttons must be removed
    expect(container.querySelectorAll(".vocab-review-actions")).toHaveLength(0);
    expect(container.querySelectorAll(".vocab-rate-btn")).toHaveLength(0);

    // Open flashcard review window button
    const openReviewBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "打开闪卡复习",
    );
    await act(async () => {
      openReviewBtn?.click();
    });
    expect(openedReviewWindow).toHaveBeenCalledTimes(1);

    // Toggle 2-key rating mode in FlashcardSettingsPanel
    const twoKeyBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "2 键 Mochi",
    );
    await act(async () => {
      twoKeyBtn?.click();
    });
    await flushMicrotasks();
    expect(savedFlashcardSettings).toContainEqual(
      expect.objectContaining({ ratingMode: "2-key" }),
    );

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

    // One-click add flashcard for ubiquitous without opening a modal form
    const addFlashcardBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.addWordToFlashcard("ubiquitous")}"]`,
    );
    expect(addFlashcardBtn).not.toBeNull();
    await act(async () => {
      addFlashcardBtn?.click();
    });
    await flushMicrotasks();

    expect(createdCards).toHaveLength(1);
    expect(createdCards[0]).toMatchObject({
      word: "ubiquitous",
      senseMeaning: "无处不在的",
      sourceSentence: "Smartphones are ubiquitous in modern offices.",
    });
    expect(addFlashcardBtn?.textContent?.trim()).toBe("已加入 ✓");
    expect(container.textContent).toContain("已加入「ubiquitous」到闪卡");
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

  it("supports one-click add with auto-generated example, bulk vocab add, and bulk text import", async () => {
    const quickCalls: Array<Record<string, unknown>> = [];
    const bulkCalls: Array<Record<string, unknown>> = [];

    const entriesWithContextless: WordLookupEntry[] = [
      ...sampleEntries,
      {
        id: "wl-no-ctx",
        word: "ephemeral",
        wordLower: "ephemeral",
        lemma: "ephemeral",
        contextNote: "短暂的",
        sourceSentence: null,
        sourceApp: "Notes",
        lookupCount: 2,
        firstLookedUpAt: now - 1_000,
        lastLookedUpAt: now - 1_000,
      },
    ];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_fsrs_desired_retention") return 0.9;
      if (cmd === "get_flashcard_settings") {
        return {
          ratingMode: "4-key",
          learningStepsEnabled: true,
          dailyNewLimit: 20,
          desiredRetention: 0.9,
        };
      }
      if (cmd === "get_ankiconnect_config") {
        return { url: "http://127.0.0.1:8765", deck: "Default", model: "Basic" };
      }
      if (cmd === "list_due_review_words") return [];
      if (cmd === "quick_create_flashcard") {
        const input = (args?.input as Record<string, unknown>) ?? {};
        quickCalls.push(input);
        const missingSentence = !String(input.sourceSentence ?? "").trim();
        return {
          card: {
            id: "fc-gen-1",
            word: String(input.word ?? ""),
            wordLower: String(input.word ?? "").toLowerCase(),
            lemma: String(input.lemma ?? ""),
            pos: "",
            phonetic: "",
            sourceSentence: missingSentence
              ? "Her ephemeral fame faded before autumn arrived."
              : String(input.sourceSentence ?? ""),
            contextHash: "h-gen",
            senseMeaning: String(input.senseMeaning ?? ""),
            dictGloss: "",
            sourceApp: String(input.sourceApp ?? ""),
            status: "active",
            learningStep: null,
            createdAt: now,
            updatedAt: now,
          },
          generatedExample: missingSentence,
        };
      }
      if (cmd === "bulk_create_flashcards") {
        bulkCalls.push(args ?? {});
        const items = (args?.items as Array<Record<string, unknown>>) ?? [];
        const generated = args?.generateMissingExamples
          ? items.filter((i) => !String(i.sourceSentence ?? "").trim()).length
          : 0;
        return {
          createdCount: Math.max(0, items.length - 1),
          skippedCount: items.length > 0 ? 1 : 0,
          generatedExamplesCount: generated,
          failedCount: 0,
        };
      }
      return [];
    });

    await act(async () => {
      root.render(
        createElement(VocabTab, {
          wordLookups: entriesWithContextless,
          formatTimestamp: () => "刚刚",
          onClose: () => {},
        }),
      );
    });
    await flushMicrotasks();

    // 1. One-click add on contextless word triggers generated example notice
    const ephemeralBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.addWordToFlashcard("ephemeral")}"]`,
    );
    expect(ephemeralBtn).not.toBeNull();
    await act(async () => {
      ephemeralBtn?.click();
    });
    await flushMicrotasks();

    expect(quickCalls).toHaveLength(1);
    expect(quickCalls[0]).toMatchObject({
      word: "ephemeral",
      sourceSentence: "",
      senseMeaning: "短暂的",
    });
    expect(ephemeralBtn?.textContent?.trim()).toBe("已加入 ✓");
    expect(container.textContent).toContain("已加入「ephemeral」到闪卡（已自动生成示例句）");

    // 2. Bulk add filtered vocab list
    const bulkAddBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.bulkAddVocabToFlashcard}"]`,
    );
    expect(bulkAddBtn).not.toBeNull();
    await act(async () => {
      bulkAddBtn?.click();
    });
    await flushMicrotasks();

    expect(bulkCalls).toHaveLength(1);
    expect(bulkCalls[0]?.generateMissingExamples).toBe(true);
    expect((bulkCalls[0]?.items as unknown[]) ?? []).toHaveLength(4);
    expect(container.textContent).toContain("已导入 3 张闪卡（自动生成 1 条例句，跳过 1 张重复）");

    // 3. Bulk text import via FlashcardBulkImportSheet
    const openBulkTextBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.toggleBulkFlashcardImport}"]`,
    );
    await act(async () => {
      openBulkTextBtn?.click();
    });
    await flushMicrotasks();

    const textarea = container.querySelector<HTMLTextAreaElement>(
      `textarea[aria-label="${UI_COPY.a11y.flashcardBulkImportTextarea}"]`,
    );
    expect(textarea).not.toBeNull();

    await act(async () => {
      if (textarea) {
        const setter = Object.getOwnPropertyDescriptor(
          HTMLTextAreaElement.prototype,
          "value",
        )?.set;
        setter?.call(
          textarea,
          "sanction\t批准\tThe board will sanction the plan.\nmitigate\t缓解\ncandor",
        );
        textarea.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });
    await flushMicrotasks();
    expect(container.textContent).toContain("已识别 3 条");

    const submitBulkBtn = container.querySelector<HTMLButtonElement>(".fc-create-save-btn");
    expect(submitBulkBtn?.disabled).toBe(false);
    await act(async () => {
      submitBulkBtn?.click();
    });
    await flushMicrotasks();

    expect(bulkCalls).toHaveLength(2);
    expect(bulkCalls[1]?.items).toEqual([
      {
        word: "sanction",
        senseMeaning: "批准",
        sourceSentence: "The board will sanction the plan.",
      },
      {
        word: "mitigate",
        senseMeaning: "缓解",
      },
      {
        word: "candor",
      },
    ]);
    expect(container.textContent).toContain("已导入 2 张闪卡（自动生成 2 条例句，跳过 1 张重复）");
  });

  it("disables row add button after saving, reports alreadyExisted, caps bulk import at 200, and lets daily limit clear", async () => {
    let quickCreateCalls = 0;
    const savedSettings: Array<Record<string, unknown>> = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_fsrs_desired_retention") return 0.9;
      if (cmd === "get_flashcard_settings") {
        return {
          ratingMode: "4-key",
          learningStepsEnabled: true,
          dailyNewLimit: 20,
          desiredRetention: 0.9,
        };
      }
      if (cmd === "set_flashcard_settings") {
        savedSettings.push((args?.settings as Record<string, unknown>) ?? {});
        return args?.settings;
      }
      if (cmd === "get_ankiconnect_config") {
        return { url: "http://127.0.0.1:8765", deck: "Default", model: "Basic" };
      }
      if (cmd === "list_due_review_words") return [];
      if (cmd === "quick_create_flashcard") {
        quickCreateCalls += 1;
        const input = (args?.input as Record<string, unknown>) ?? {};
        const word = String(input.word ?? "");
        const alreadyExisted = word === "candor";
        return {
          card: {
            id: `fc-${word}`,
            word,
            wordLower: word.toLowerCase(),
            lemma: String(input.lemma ?? ""),
            pos: "",
            phonetic: "",
            sourceSentence: String(input.sourceSentence ?? ""),
            contextHash: `h-${word}`,
            senseMeaning: String(input.senseMeaning ?? ""),
            dictGloss: "",
            sourceApp: String(input.sourceApp ?? ""),
            status: "active",
            learningStep: null,
            createdAt: now,
            updatedAt: now,
          },
          generatedExample: false,
          alreadyExisted,
        };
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

    // 1. Row button disables after saving and blocks duplicate submit
    const ubiBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.addWordToFlashcard("ubiquitous")}"]`,
    );
    await act(async () => {
      ubiBtn?.click();
    });
    await flushMicrotasks();

    expect(ubiBtn?.textContent?.trim()).toBe("已加入 ✓");
    expect(ubiBtn?.disabled).toBe(true);
    await act(async () => {
      ubiBtn?.click();
    });
    await flushMicrotasks();
    expect(quickCreateCalls).toBe(1);

    // 2. alreadyExisted displays "已在闪卡中" and disables button
    const candorBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.addWordToFlashcard("candor")}"]`,
    );
    await act(async () => {
      candorBtn?.click();
    });
    await flushMicrotasks();

    expect(candorBtn?.textContent?.trim()).toBe("已在闪卡中");
    expect(candorBtn?.disabled).toBe(true);
    expect(container.textContent).toContain("「candor」已在闪卡中");

    // 3. FlashcardBulkImportSheet disables submit and warns when > 200 items pasted
    const openBulkTextBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.toggleBulkFlashcardImport}"]`,
    );
    await act(async () => {
      openBulkTextBtn?.click();
    });
    await flushMicrotasks();

    const textarea = container.querySelector<HTMLTextAreaElement>(
      `textarea[aria-label="${UI_COPY.a11y.flashcardBulkImportTextarea}"]`,
    );
    const setter = Object.getOwnPropertyDescriptor(
      HTMLTextAreaElement.prototype,
      "value",
    )?.set;
    const overLimitLines = Array.from({ length: 201 }, (_, i) => `word${i + 1}`).join("\n");
    await act(async () => {
      if (textarea) {
        setter?.call(textarea, overLimitLines);
        textarea.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });
    await flushMicrotasks();

    const submitBulkBtn = container.querySelector<HTMLButtonElement>(".fc-create-save-btn");
    expect(submitBulkBtn?.disabled).toBe(true);
    expect(container.textContent).toContain("单次最多导入 200 条（当前已识别 201 条），请分批导入");

    const exactLimitLines = Array.from({ length: 200 }, (_, i) => `word${i + 1}`).join("\n");
    await act(async () => {
      if (textarea) {
        setter?.call(textarea, exactLimitLines);
        textarea.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });
    await flushMicrotasks();
    expect(submitBulkBtn?.disabled).toBe(false);
    expect(container.textContent).not.toContain("单次最多导入 200 条");

    // 4. FlashcardSettingsPanel allows clearing #fc-daily-new-limit to "" and typing a new value
    const limitInput = container.querySelector<HTMLInputElement>("#fc-daily-new-limit");
    expect(limitInput?.value).toBe("20");
    const inputSetter = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )?.set;
    await act(async () => {
      if (limitInput) {
        inputSetter?.call(limitInput, "");
        limitInput.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });
    await flushMicrotasks();
    expect(limitInput?.value).toBe("");

    await act(async () => {
      if (limitInput) {
        inputSetter?.call(limitInput, "35");
        limitInput.dispatchEvent(new Event("input", { bubbles: true }));
      }
    });
    await flushMicrotasks();
    expect(limitInput?.value).toBe("35");
    expect(savedSettings).toContainEqual(expect.objectContaining({ dailyNewLimit: 35 }));
  });
});
