// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, listeners } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class MockChannel {
    onmessage: ((event: unknown) => void) | null = null;
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (eventName: string, handler: (event: { payload: unknown }) => void) => {
    listeners.set(eventName, handler);
    return () => {
      if (listeners.get(eventName) === handler) {
        listeners.delete(eventName);
      }
    };
  }),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    startDragging: vi.fn().mockResolvedValue(undefined),
  }),
}));

import { WordPopover, hasNonEmptySelection } from "../WordPopover.tsx";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe("WordPopover regressions", () => {
  beforeEach(() => {
    listeners.clear();
    invokeMock.mockReset();
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_dictionary_status") {
        return { kind: "ready", wordCount: 80000 };
      }
      if (cmd === "get_kaikki_status") {
        return { kind: "missing" };
      }
      if (cmd === "list_imported_dictionaries") {
        return [
          {
            id: "mdx-oald",
            kind: "mdx",
            title: "Oxford Advanced Learner's Dictionary 10",
            mdxPath: "/tmp/oald10.mdx",
            mddPath: null,
            idxPath: "/tmp/oald10.idx",
            entryCount: 1000,
            enabled: true,
            sortOrder: 0,
            createdAt: 1,
          },
        ];
      }
      if (cmd === "lookup_offline_word") {
        return {
          kind: "hit",
          entry: {
            word: "grim",
            phonetic: "ɡrɪm",
            definition: "forbidding or uninviting",
            translation: "adj. 严肃的",
            pos: "a",
            collins: 3,
            oxford: 1,
            tag: "cet6",
            exchange: "",
            matchedLemma: null,
          },
        };
      }
      if (cmd === "lookup_mdx_entry") {
        return {
          dictId: "mdx-oald",
          headword: "grim",
          html: "<div class='mdx-entry'>forbidding or uninviting</div>",
        };
      }
      return null;
    });
  });

  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it("resets active dictionary tab back to ECDICT on word-popover://dismissed", async () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    act(() => {
      listeners.get("selection://word-lookup")?.({
        payload: {
          word: "grim",
          contextSentence: "She took in his grim expression.",
          sourceApp: "Safari",
        },
      });
    });
    await flushMicrotasks();

    const oaldTab = Array.from(container.querySelectorAll('[role="tab"]')).find((el) =>
      el.textContent?.includes("OALD 10"),
    ) as HTMLButtonElement | undefined;
    expect(oaldTab).toBeDefined();

    act(() => {
      oaldTab!.click();
    });
    await flushMicrotasks();
    expect(oaldTab!.getAttribute("aria-selected")).toBe("true");

    act(() => {
      listeners.get("word-popover://dismissed")?.({ payload: null });
    });
    await flushMicrotasks();

    act(() => {
      listeners.get("selection://word-lookup")?.({
        payload: {
          word: "grim",
          contextSentence: "A grim forecast awaited the crew.",
          sourceApp: "Safari",
        },
      });
    });
    await flushMicrotasks();

    const ecdictTab = Array.from(container.querySelectorAll('[role="tab"]')).find((el) =>
      el.textContent?.includes("ECDICT"),
    ) as HTMLButtonElement | undefined;
    expect(ecdictTab?.getAttribute("aria-selected")).toBe("true");
    expect(container.querySelector(".wp-context-quote")).not.toBeNull();
    expect(container.textContent).toContain("语境精讲");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("focuses word-popover on mouseup when text is selected inside MDX Shadow DOM", async () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    act(() => {
      listeners.get("selection://word-lookup")?.({
        payload: {
          word: "grim",
          contextSentence: null,
          sourceApp: "Safari",
        },
      });
    });
    await flushMicrotasks();

    const oaldTab = Array.from(container.querySelectorAll('[role="tab"]')).find((el) =>
      el.textContent?.includes("OALD 10"),
    ) as HTMLButtonElement;
    act(() => {
      oaldTab.click();
    });
    await flushMicrotasks();

    const host = container.querySelector(".mdict-shadow-host") as HTMLElement;
    const textNode = host.shadowRoot!.querySelector(".mdx-entry")!.firstChild!;
    const selection = window.getSelection()! as Selection & {
      getComposedRanges?: (options?: { shadowRoots?: ShadowRoot[] }) => StaticRange[];
    };
    const originalGetComposedRanges = selection.getComposedRanges;
    selection.getComposedRanges = vi.fn(() => [
      {
        startContainer: textNode,
        startOffset: 0,
        endContainer: textNode,
        endOffset: 10,
        collapsed: false,
      } as StaticRange,
    ]);

    const shell = container.querySelector(".wp-shell") as HTMLElement;
    expect(hasNonEmptySelection(shell)).toBe(true);

    act(() => {
      shell.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
    });
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("focus_word_popover");

    selection.getComposedRanges = originalGetComposedRanges;
    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("focuses word-popover when drag-selecting inside MDX host even without getComposedRanges", async () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    act(() => {
      listeners.get("selection://word-lookup")?.({
        payload: {
          word: "grim",
          contextSentence: null,
          sourceApp: "Safari",
        },
      });
    });
    await flushMicrotasks();

    const oaldTab = Array.from(container.querySelectorAll('[role="tab"]')).find((el) =>
      el.textContent?.includes("OALD 10"),
    ) as HTMLButtonElement;
    act(() => {
      oaldTab.click();
    });
    await flushMicrotasks();

    const host = container.querySelector(".mdict-shadow-host") as HTMLElement;
    act(() => {
      host.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0, clientX: 20, clientY: 40 }));
      host.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, button: 0, clientX: 80, clientY: 40 }));
    });
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("focus_word_popover");

    act(() => {
      root.unmount();
    });
    container.remove();
  });
});
