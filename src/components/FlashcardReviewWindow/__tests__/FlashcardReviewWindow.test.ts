// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UI_COPY } from "../../../domain/copy.ts";
import { buildDemoFlashcardQueue } from "../../../domain/flashcard.ts";

const invokeMock = vi.fn();
const listenMock = vi.fn(async (..._args: unknown[]) => () => {});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

import { FlashcardReviewWindow } from "../FlashcardReviewWindow.tsx";
import { FsrsTelemetryDrawer } from "../FsrsTelemetryDrawer.tsx";

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe("FlashcardReviewWindow", () => {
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
    listenMock.mockClear();
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  it("renders front card, flips to revealed, rates 4-key, and supports undo", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    let currentQueue = [...demo.queue];
    const submittedRatings: Array<{ id: string; rating: number }> = [];
    const undoneReceipts: unknown[] = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_flashcard_settings") return demo.settings;
      if (cmd === "get_flashcard_queue_summary") {
        return {
          ...demo.summary,
          dueCount: currentQueue.filter((q) => q.fsrs !== null).length,
          newAvailableToday: currentQueue.filter((q) => q.fsrs === null).length,
        };
      }
      if (cmd === "list_due_flashcard_queue") return [...currentQueue];
      if (cmd === "submit_flashcard_review") {
        const id = String(args?.id ?? "");
        const rating = Number(args?.rating ?? 0);
        submittedRatings.push({ id, rating });
        const removed = currentQueue.find((q) => q.card.id === id);
        currentQueue = currentQueue.filter((q) => q.card.id !== id);
        return {
          nextState: {
            cardId: `sense:${id}`,
            stability: 14,
            difficulty: 4.9,
            dueAt: 1_700_000_000_000 + 14 * 86_400_000,
            reps: 4,
            lapses: 0,
            updatedAt: 1_700_000_000_000,
          },
          nextLearningStep: null,
          requeueInSession: false,
          receipt: {
            cardId: id,
            logId: 501,
            prevFsrs: removed?.fsrs ?? null,
            prevLearningStep: removed?.card.learningStep ?? null,
          },
        };
      }
      if (cmd === "undo_flashcard_review") {
        undoneReceipts.push(args?.receipt);
        currentQueue = [...demo.queue];
        return null;
      }
      return null;
    });

    await act(async () => {
      root.render(createElement(FlashcardReviewWindow));
    });
    await flushMicrotasks();

    // Front state: word visible, meaning hidden, rating bar not rendered
    expect(container.textContent).toContain("execute");
    expect(container.textContent).not.toContain("签署并使（法律文件、协议）正式生效");
    expect(container.querySelectorAll(".fc-rate-btn")).toHaveLength(0);

    // Flip card
    const revealBtn = container.querySelector<HTMLButtonElement>(".fc-reveal-btn");
    await act(async () => {
      revealBtn?.click();
    });

    expect(container.textContent).toContain("签署并使（法律文件、协议）正式生效");
    expect(container.querySelectorAll(".fc-rate-btn")).toHaveLength(4);
    expect(container.textContent).toContain("14 天");

    // Rate Good (3)
    const goodBtn = container.querySelector<HTMLButtonElement>('.fc-rate-btn[data-rating="3"]');
    await act(async () => {
      goodBtn?.click();
    });
    await flushMicrotasks();

    expect(submittedRatings).toEqual([{ id: "demo-fc-1", rating: 3 }]);
    expect(container.textContent).toContain("tempered");

    // Undo brings back card 1
    const undoBtn = Array.from(container.querySelectorAll<HTMLButtonElement>(".fc-tool-btn")).find(
      (b) => b.textContent?.includes("撤销"),
    );
    expect(undoBtn?.disabled).toBe(false);
    await act(async () => {
      undoBtn?.click();
    });
    await flushMicrotasks();

    expect(undoneReceipts).toHaveLength(1);
    expect(container.textContent).toContain("execute");
  });

  it("renders 2-key rating bar when ratingMode is 2-key and maps key 2 to Good (3)", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    const submittedRatings: number[] = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_flashcard_settings") {
        return { ...demo.settings, ratingMode: "2-key" as const };
      }
      if (cmd === "get_flashcard_queue_summary") return demo.summary;
      if (cmd === "list_due_flashcard_queue") return [demo.queue[0]!];
      if (cmd === "submit_flashcard_review") {
        submittedRatings.push(Number(args?.rating ?? 0));
        return {
          nextState: {
            cardId: "sense:demo-fc-1",
            stability: 14,
            difficulty: 4.9,
            dueAt: 1_700_000_000_000 + 14 * 86_400_000,
            reps: 4,
            lapses: 0,
            updatedAt: 1_700_000_000_000,
          },
          nextLearningStep: null,
          requeueInSession: false,
          receipt: { cardId: "demo-fc-1", logId: 502, prevFsrs: null, prevLearningStep: null },
        };
      }
      return null;
    });

    await act(async () => {
      root.render(createElement(FlashcardReviewWindow));
    });
    await flushMicrotasks();

    // Space flips
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: " " }));
    });

    const rateButtons = container.querySelectorAll(".fc-rate-btn");
    expect(rateButtons).toHaveLength(2);
    expect(container.textContent).toContain("忘记");
    expect(container.textContent).toContain("记得");
    expect(container.textContent).not.toContain("困难 (2)");

    // Key "2" maps to Good (3)
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "2" }));
    });
    await flushMicrotasks();

    expect(submittedRatings).toEqual([3]);
  });

  it("navigates to next and previous cards via ArrowRight/ArrowLeft and [/] shortcuts", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_flashcard_settings") return demo.settings;
      if (cmd === "get_flashcard_queue_summary") return demo.summary;
      if (cmd === "list_due_flashcard_queue") return [...demo.queue];
      return null;
    });

    await act(async () => {
      root.render(createElement(FlashcardReviewWindow));
    });
    await flushMicrotasks();

    expect(container.textContent).toContain("execute");
    expect(container.textContent).toContain("1 / 2");

    // Flip card 1, then press ArrowRight to jump to card 2 (should reset to front)
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: " " }));
    });
    expect(container.querySelectorAll(".fc-rate-btn")).toHaveLength(4);

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight" }));
    });
    expect(container.textContent).toContain("tempered");
    expect(container.textContent).toContain("2 / 2");
    expect(container.querySelectorAll(".fc-rate-btn")).toHaveLength(0);

    // Pressing ArrowRight at end stays clamped on card 2
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight" }));
    });
    expect(container.textContent).toContain("tempered");

    // ArrowLeft returns to card 1
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft" }));
    });
    expect(container.textContent).toContain("execute");
    expect(container.textContent).toContain("1 / 2");

    // Bracket shortcuts ] and [ also navigate
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "]" }));
    });
    expect(container.textContent).toContain("tempered");
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "[" }));
    });
    expect(container.textContent).toContain("execute");
  });

  it("ignores rapid double keypress so submit_flashcard_review is called only once", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    let submitCalls = 0;
    let resolveSubmit: ((val: unknown) => void) | null = null;

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_flashcard_settings") return Promise.resolve(demo.settings);
      if (cmd === "get_flashcard_queue_summary") return Promise.resolve(demo.summary);
      if (cmd === "list_due_flashcard_queue") return Promise.resolve([...demo.queue]);
      if (cmd === "submit_flashcard_review") {
        submitCalls += 1;
        return new Promise((resolve) => {
          resolveSubmit = resolve;
        });
      }
      return Promise.resolve(null);
    });

    await act(async () => {
      root.render(createElement(FlashcardReviewWindow));
    });
    await flushMicrotasks();

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: " " }));
    });
    expect(container.querySelectorAll(".fc-rate-btn")).toHaveLength(4);

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "3" }));
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "3" }));
    });
    expect(submitCalls).toBe(1);

    await act(async () => {
      resolveSubmit?.({
        nextState: {
          cardId: "sense:demo-fc-1",
          stability: 14,
          difficulty: 4.9,
          dueAt: 1_700_000_000_000 + 14 * 86_400_000,
          reps: 4,
          lapses: 0,
          updatedAt: 1_700_000_000_000,
        },
        nextLearningStep: null,
        requeueInSession: false,
        receipt: { cardId: "demo-fc-1", logId: 601, prevFsrs: null, prevLearningStep: null },
      });
    });
    await flushMicrotasks();
    expect(submitCalls).toBe(1);
  });

  it("preserves revealed card #2 when external flashcards://updated event fires", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    let updatedHandler: (() => void) | null = null;
    listenMock.mockImplementationOnce(async (eventName: unknown, cb: unknown) => {
      if (eventName === "flashcards://updated" && typeof cb === "function") {
        updatedHandler = cb as () => void;
      }
      return () => {};
    });

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_flashcard_settings") return demo.settings;
      if (cmd === "get_flashcard_queue_summary") return demo.summary;
      if (cmd === "list_due_flashcard_queue") return [...demo.queue];
      return null;
    });

    await act(async () => {
      root.render(createElement(FlashcardReviewWindow));
    });
    await flushMicrotasks();

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight" }));
    });
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: " " }));
    });
    expect(container.textContent).toContain("tempered");
    expect(container.querySelectorAll(".fc-rate-btn")).toHaveLength(4);

    await act(async () => {
      updatedHandler?.();
    });
    await flushMicrotasks();

    expect(container.textContent).toContain("tempered");
    expect(container.querySelectorAll(".fc-rate-btn")).toHaveLength(4);
  });

  it("prunes undoStack on external delete so pressing Z does not call undo_flashcard_review", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    let currentQueue = [...demo.queue];
    let existingCards = demo.queue.map((q) => q.card);
    let undoCalls = 0;
    let updatedHandler: (() => void) | null = null;

    listenMock.mockImplementationOnce(async (eventName: unknown, cb: unknown) => {
      if (eventName === "flashcards://updated" && typeof cb === "function") {
        updatedHandler = cb as () => void;
      }
      return () => {};
    });

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_flashcard_settings") return demo.settings;
      if (cmd === "get_flashcard_queue_summary") return demo.summary;
      if (cmd === "list_due_flashcard_queue") return [...currentQueue];
      if (cmd === "list_all_flashcards") return [...existingCards];
      if (cmd === "submit_flashcard_review") {
        const id = String(args?.id ?? "");
        const removed = currentQueue.find((q) => q.card.id === id);
        currentQueue = currentQueue.filter((q) => q.card.id !== id);
        updatedHandler?.();
        return {
          nextState: {
            cardId: `sense:${id}`,
            stability: 14,
            difficulty: 4.9,
            dueAt: 1_700_000_000_000 + 14 * 86_400_000,
            reps: 4,
            lapses: 0,
            updatedAt: 1_700_000_000_000,
          },
          nextLearningStep: null,
          requeueInSession: false,
          receipt: {
            cardId: id,
            logId: 701,
            prevFsrs: removed?.fsrs ?? null,
            prevLearningStep: removed?.card.learningStep ?? null,
          },
        };
      }
      if (cmd === "undo_flashcard_review") {
        undoCalls += 1;
        return null;
      }
      return null;
    });

    await act(async () => {
      root.render(createElement(FlashcardReviewWindow));
    });
    await flushMicrotasks();

    // Flip and rate card 1
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: " " }));
    });
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "3" }));
    });
    await flushMicrotasks();

    const undoBtn = () =>
      Array.from(container.querySelectorAll<HTMLButtonElement>(".fc-tool-btn")).find((b) =>
        b.textContent?.includes("撤销"),
      );
    expect(undoBtn()?.disabled).toBe(false);

    // Externally delete card 1 and trigger flashcards://updated
    existingCards = [demo.queue[1]!.card];
    await act(async () => {
      updatedHandler?.();
    });
    await flushMicrotasks();

    expect(undoBtn()?.disabled).toBe(true);
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "z" }));
    });
    await flushMicrotasks();
    expect(undoCalls).toBe(0);
  });

  it("drops stale receipt from undoStack when undo_flashcard_review rejects with deleted error", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    let currentQueue = [...demo.queue];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_flashcard_settings") return demo.settings;
      if (cmd === "get_flashcard_queue_summary") return demo.summary;
      if (cmd === "list_due_flashcard_queue") return [...currentQueue];
      if (cmd === "submit_flashcard_review") {
        const id = String(args?.id ?? "");
        const removed = currentQueue.find((q) => q.card.id === id);
        currentQueue = currentQueue.filter((q) => q.card.id !== id);
        return {
          nextState: {
            cardId: `sense:${id}`,
            stability: 14,
            difficulty: 4.9,
            dueAt: 1_700_000_000_000 + 14 * 86_400_000,
            reps: 4,
            lapses: 0,
            updatedAt: 1_700_000_000_000,
          },
          nextLearningStep: null,
          requeueInSession: false,
          receipt: {
            cardId: id,
            logId: 702,
            prevFsrs: removed?.fsrs ?? null,
            prevLearningStep: removed?.card.learningStep ?? null,
          },
        };
      }
      if (cmd === "undo_flashcard_review") {
        throw new Error("flashcard no longer exists");
      }
      return null;
    });

    await act(async () => {
      root.render(createElement(FlashcardReviewWindow));
    });
    await flushMicrotasks();

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: " " }));
    });
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "3" }));
    });
    await flushMicrotasks();

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "z" }));
    });
    await flushMicrotasks();

    const undoBtn = Array.from(container.querySelectorAll<HTMLButtonElement>(".fc-tool-btn")).find(
      (b) => b.textContent?.includes("撤销"),
    );
    expect(undoBtn?.disabled).toBe(true);
    expect(container.textContent).toContain("flashcard no longer exists");
  });

  it("does not flip card when pressing Enter on focused speak sentence button", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_flashcard_settings") return demo.settings;
      if (cmd === "get_flashcard_queue_summary") return demo.summary;
      if (cmd === "list_due_flashcard_queue") return [...demo.queue];
      return null;
    });

    await act(async () => {
      root.render(createElement(FlashcardReviewWindow));
    });
    await flushMicrotasks();

    const speakBtn = container.querySelector<HTMLButtonElement>(
      `button[aria-label="${UI_COPY.a11y.speakFlashcardSentence}"]`,
    );
    expect(speakBtn).not.toBeNull();
    speakBtn?.focus();

    const enterEvent = new KeyboardEvent("keydown", {
      key: "Enter",
      bubbles: true,
      cancelable: true,
    });
    await act(async () => {
      speakBtn?.dispatchEvent(enterEvent);
    });

    expect(enterEvent.defaultPrevented).toBe(false);
    expect(container.querySelectorAll(".fc-rate-btn")).toHaveLength(0);
  });

  it("renders sub-hour scheduled interval in minutes inside FsrsTelemetryDrawer", async () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    const baseItem = demo.queue[0]!;
    const itemWithMinuteLog = {
      ...baseItem,
      recentLogs: [
        {
          ...baseItem.recentLogs[0]!,
          scheduledDays: 1 / 1440,
        },
      ],
    };

    await act(async () => {
      root.render(
        createElement(FsrsTelemetryDrawer, {
          item: itemWithMinuteLog,
          desiredRetention: 0.9,
        }),
      );
    });

    expect(container.textContent).toContain("1 分钟");
    expect(container.textContent).not.toContain("1 小时");
  });
});
