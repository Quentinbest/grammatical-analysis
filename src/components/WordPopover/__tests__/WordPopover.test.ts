// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UI_COPY } from "../../../domain/copy.ts";

const { invokeMock, listeners, setEffectsMock, clearEffectsMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listeners: new Map<string, Set<(event: { payload: unknown }) => void>>(),
  setEffectsMock: vi.fn().mockResolvedValue(undefined),
  clearEffectsMock: vi.fn().mockResolvedValue(undefined),
}));

function emitEvent(eventName: string, payload: unknown): void {
  const handlers = listeners.get(eventName);
  if (!handlers) {
    return;
  }
  for (const handler of handlers) {
    handler({ payload });
  }
}

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class MockChannel {
    onmessage: ((event: unknown) => void) | null = null;
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (eventName: string, handler: (event: { payload: unknown }) => void) => {
    let set = listeners.get(eventName);
    if (!set) {
      set = new Set();
      listeners.set(eventName, set);
    }
    set.add(handler);
    return () => {
      listeners.get(eventName)?.delete(handler);
    };
  }),
}));

vi.mock("@tauri-apps/api/window", () => ({
  Effect: {
    Popover: "popover",
    HudWindow: "hudWindow",
    Sidebar: "sidebar",
    UnderWindowBackground: "underWindowBackground",
  },
  EffectState: {
    Active: "active",
  },
  getCurrentWindow: () => ({
    startDragging: vi.fn().mockResolvedValue(undefined),
    setEffects: setEffectsMock,
    clearEffects: clearEffectsMock,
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
    setEffectsMock.mockClear();
    clearEffectsMock.mockClear();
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
      emitEvent("selection://word-lookup", {
        word: "grim",
        contextSentence: "She took in his grim expression.",
        sourceApp: "Safari",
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
      emitEvent("word-popover://dismissed", null);
    });
    await flushMicrotasks();

    act(() => {
      emitEvent("selection://word-lookup", {
        word: "grim",
        contextSentence: "A grim forecast awaited the crew.",
        sourceApp: "Safari",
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
      emitEvent("selection://word-lookup", {
        word: "grim",
        contextSentence: null,
        sourceApp: "Safari",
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
      emitEvent("selection://word-lookup", {
        word: "grim",
        contextSentence: null,
        sourceApp: "Safari",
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

  it("syncs selected_provider_id on mount and preferences://updated for run_word_followup", async () => {
    const baseImpl = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_selected_provider_id") {
        return "prov-strong-1";
      }
      if (cmd === "run_word_followup") {
        return null;
      }
      return baseImpl(cmd, args);
    });

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    act(() => {
      emitEvent("selection://word-lookup", {
        word: "grim",
        contextSentence: "She took in his grim expression.",
        sourceApp: "Safari",
      });
    });
    await flushMicrotasks();

    const followupToggle = container.querySelector(
      '[data-testid="wp-followup-toggle"]',
    ) as HTMLButtonElement | null;
    expect(followupToggle).not.toBeNull();

    act(() => {
      followupToggle!.click();
    });
    await flushMicrotasks();

    const chips = Array.from(container.querySelectorAll(".wp-followup-chip")) as HTMLButtonElement[];
    expect(chips.length).toBeGreaterThanOrEqual(2);

    act(() => {
      chips[0]!.click();
    });
    await flushMicrotasks();

    const firstFollowupCall = invokeMock.mock.calls.find(
      ([cmd]) => cmd === "run_word_followup",
    );
    expect(firstFollowupCall).toBeDefined();
    expect((firstFollowupCall![1] as { request: { providerId: string | null } }).request.providerId).toBe(
      "prov-strong-1",
    );

    act(() => {
      emitEvent("preferences://updated", {
        key: "selected_provider_id",
        value: "prov-claude-sonnet",
      });
    });
    await flushMicrotasks();

    act(() => {
      chips[1]!.click();
    });
    await flushMicrotasks();

    const followupCalls = invokeMock.mock.calls.filter(
      ([cmd]) => cmd === "run_word_followup",
    );
    expect(followupCalls.length).toBe(2);
    expect((followupCalls[1]![1] as { request: { providerId: string | null } }).request.providerId).toBe(
      "prov-claude-sonnet",
    );

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("passes synced selectedProviderId to run_word_lookup and run_word_escalation", async () => {
    const baseImpl = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_selected_provider_id") {
        return "prov-openai";
      }
      if (cmd === "run_word_lookup") {
        const channel = (args as { channel?: { onmessage?: ((event: unknown) => void) | null } })
          ?.channel;
        channel?.onmessage?.({
          kind: "completed",
          rawJson: JSON.stringify({
            word: "boil",
            lemma: "boil",
            pos: "v.",
            context_meaning: "煮沸",
            note: "字面义",
            escalate: "IDIOM_METAPHOR",
          }),
          latencyMs: 40,
          cached: false,
          modelLabel: "gpt-4.1-mini",
          escalationAvailable: true,
          l2ProviderId: "prov-ollama",
        });
        return null;
      }
      if (cmd === "run_word_escalation") {
        return null;
      }
      return baseImpl(cmd, args);
    });

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    act(() => {
      emitEvent("selection://word-lookup", {
        word: "boil",
        contextSentence: "We shouldn't try to boil the ocean in v1.",
        sourceApp: "Safari",
      });
    });
    await flushMicrotasks();

    const lookupCall = invokeMock.mock.calls.find(([cmd]) => cmd === "run_word_lookup");
    expect(lookupCall).toBeDefined();
    expect((lookupCall![1] as { request: { providerId: string | null } }).request.providerId).toBe(
      "prov-openai",
    );

    act(() => {
      emitEvent("preferences://updated", {
        key: "selected_provider_id",
        value: "prov-claude-sonnet",
      });
    });
    await flushMicrotasks();

    const escalateBtn = container.querySelector(
      '[data-testid="word-escalate-btn"]',
    ) as HTMLButtonElement | null;
    expect(escalateBtn).not.toBeNull();

    act(() => {
      escalateBtn!.click();
    });
    await flushMicrotasks();

    const escalationCall = invokeMock.mock.calls.find(([cmd]) => cmd === "run_word_escalation");
    expect(escalationCall).toBeDefined();
    expect(
      (escalationCall![1] as { request: { mainProviderId: string | null } }).request.mainProviderId,
    ).toBe("prov-claude-sonnet");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("toggles pin state, blocks Escape dismiss while pinned, and resets on word-popover://dismissed", async () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    const pinBtn = container.querySelector('[data-testid="wp-pin-btn"]') as HTMLButtonElement;
    expect(pinBtn).not.toBeNull();
    expect(pinBtn.getAttribute("aria-pressed")).toBe("false");
    expect(container.querySelector(".wp-pin-status")).toBeNull();

    act(() => {
      pinBtn.click();
    });
    await flushMicrotasks();

    expect(pinBtn.getAttribute("aria-pressed")).toBe("true");
    expect(container.querySelector(".wp-pin-status")?.textContent).toBe("已固定");
    expect(invokeMock).toHaveBeenCalledWith("set_word_popover_pinned", { pinned: true });

    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    });
    await flushMicrotasks();
    expect(invokeMock).not.toHaveBeenCalledWith("dismiss_word_popover");

    act(() => {
      emitEvent("word-popover://dismissed", null);
    });
    await flushMicrotasks();
    expect(pinBtn.getAttribute("aria-pressed")).toBe("false");
    expect(container.querySelector(".wp-pin-status")).toBeNull();

    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    });
    await flushMicrotasks();
    expect(invokeMock).toHaveBeenCalledWith("dismiss_word_popover");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("hides .wp-footer when only ECDICT is installed and switches side-by-side drawers exclusively", async () => {
    const baseImpl = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_imported_dictionaries") {
        return [];
      }
      if (cmd === "run_word_lookup") {
        const channel = (args as { channel?: { onmessage?: ((event: unknown) => void) | null } })
          ?.channel;
        channel?.onmessage?.({
          kind: "offline-ready",
          dictStatus: { kind: "ready", entryCount: 80000, sizeBytes: 1024 },
          outcome: {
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
          },
          lookupCount: 2,
          previousLookup: null,
          llmSkipped: false,
        });
        channel?.onmessage?.({
          kind: "completed",
          rawJson: JSON.stringify({
            word: "grim",
            lemma: "grim",
            pos: "adj.",
            context_meaning: "严峻的；严肃的",
            note: "形容神情凝重",
          }),
          latencyMs: 32,
          cached: false,
          modelLabel: "gpt-4.1-mini",
        });
        return null;
      }
      return baseImpl(cmd, args);
    });

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    act(() => {
      emitEvent("selection://word-lookup", {
        word: "grim",
        contextSentence: "She took in his grim expression.",
        sourceApp: "Safari",
      });
    });
    await flushMicrotasks();

    expect(container.querySelector(".wp-footer")).toBeNull();
    expect(container.querySelector(".wp-close-btn svg")).not.toBeNull();
    expect(container.querySelector(".wp-micro-gloss .wp-section-header")).toBeNull();

    const metaDisclosure = container.querySelector(".wp-meta-disclosure") as HTMLElement;
    const metaTrigger = container.querySelector('[data-testid="wp-meta-trigger"]') as HTMLButtonElement;
    expect(metaDisclosure.classList.contains("is-open")).toBe(false);
    expect(metaTrigger.getAttribute("aria-expanded")).toBe("false");

    act(() => {
      metaTrigger.click();
    });
    expect(metaDisclosure.classList.contains("is-open")).toBe(true);
    expect(metaTrigger.getAttribute("aria-expanded")).toBe("true");

    act(() => {
      metaTrigger.click();
    });
    expect(metaDisclosure.classList.contains("is-open")).toBe(false);
    expect(metaTrigger.getAttribute("aria-expanded")).toBe("false");

    const dictToggle = container.querySelector('[data-testid="wp-dict-toggle"]') as HTMLButtonElement;
    const followupToggle = container.querySelector(
      '[data-testid="wp-followup-toggle"]',
    ) as HTMLButtonElement;
    expect(dictToggle.getAttribute("aria-expanded")).toBe("false");
    expect(followupToggle.getAttribute("aria-expanded")).toBe("false");

    act(() => {
      dictToggle.click();
    });
    expect(dictToggle.getAttribute("aria-expanded")).toBe("true");
    expect(followupToggle.getAttribute("aria-expanded")).toBe("false");

    act(() => {
      followupToggle.click();
    });
    expect(dictToggle.getAttribute("aria-expanded")).toBe("false");
    expect(followupToggle.getAttribute("aria-expanded")).toBe("true");

    const input = container.querySelector(
      `input[aria-label="${UI_COPY.a11y.customFollowupQuestion}"]`,
    ) as HTMLInputElement;
    act(() => {
      input.focus();
    });
    expect(invokeMock).toHaveBeenCalledWith("set_word_popover_input_active", { active: true });

    act(() => {
      input.blur();
    });
    expect(invokeMock).toHaveBeenCalledWith("set_word_popover_input_active", { active: false });

    act(() => {
      followupToggle.click();
    });
    expect(dictToggle.getAttribute("aria-expanded")).toBe("false");
    expect(followupToggle.getAttribute("aria-expanded")).toBe("false");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("invokes resize_word_popover via ResizeObserver on ECDICT tab and skips external MDX tabs", async () => {
    vi.useFakeTimers();
    let observerCallback: ResizeObserverCallback | null = null;
    const originalResizeObserver = globalThis.ResizeObserver;
    class MockResizeObserver {
      constructor(cb: ResizeObserverCallback) {
        observerCallback = cb;
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    globalThis.ResizeObserver = MockResizeObserver as unknown as typeof ResizeObserver;

    try {
      const container = document.createElement("div");
      document.body.appendChild(container);
      const root = createRoot(container);

      act(() => {
        root.render(createElement(WordPopover));
      });
      await flushMicrotasks();

      act(() => {
        emitEvent("selection://word-lookup", {
          word: "grim",
          contextSentence: "She took in his grim expression.",
          sourceApp: "Safari",
        });
      });
      await flushMicrotasks();

      const measureInner = container.querySelector(".wp-measure-inner") as HTMLDivElement;
      expect(measureInner).not.toBeNull();
      Object.defineProperty(measureInner, "scrollHeight", {
        configurable: true,
        value: 260,
      });

      act(() => {
        observerCallback?.([], {} as ResizeObserver);
        vi.advanceTimersByTime(50);
      });

      expect(invokeMock).toHaveBeenCalledWith("resize_word_popover", {
        height: Math.ceil(42 + 260 + 46 + 18),
      });

      const resizeCallsBeforeMdx = invokeMock.mock.calls.filter(
        ([cmd]) => cmd === "resize_word_popover",
      ).length;

      const oaldTab = Array.from(container.querySelectorAll('[role="tab"]')).find((el) =>
        el.textContent?.includes("OALD 10"),
      ) as HTMLButtonElement;
      act(() => {
        oaldTab.click();
        vi.advanceTimersByTime(60);
      });
      await flushMicrotasks();

      const resizeCallsAfterMdx = invokeMock.mock.calls.filter(
        ([cmd]) => cmd === "resize_word_popover",
      ).length;
      expect(resizeCallsAfterMdx).toBe(resizeCallsBeforeMdx);

      act(() => {
        root.unmount();
      });
      container.remove();
    } finally {
      globalThis.ResizeObserver = originalResizeObserver;
      vi.useRealTimers();
    }
  });

  it("keeps input_active synced across follow-up submit, MDX tab switch, drawer toggles, and ignores local Escape while typing", async () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    const inputActiveCalls = () =>
      invokeMock.mock.calls
        .filter(([cmd]) => cmd === "set_word_popover_input_active")
        .map(([, args]) => (args as { active: boolean }).active);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    act(() => {
      emitEvent("selection://word-lookup", {
        word: "sanction",
        contextSentence: null,
        sourceApp: "Safari",
      });
    });
    await flushMicrotasks();

    const followupToggle = container.querySelector(
      '[data-testid="wp-followup-toggle"]',
    ) as HTMLButtonElement;
    act(() => {
      followupToggle.click();
    });
    const followupInput = container.querySelector(
      `input[aria-label="${UI_COPY.a11y.customFollowupQuestion}"]`,
    ) as HTMLInputElement;
    act(() => {
      followupInput.focus();
      followupInput.dispatchEvent(new FocusEvent("focus", { bubbles: true }));
    });
    expect(inputActiveCalls()).toEqual([true]);

    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(invokeMock).not.toHaveBeenCalledWith("dismiss_word_popover");

    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
    act(() => {
      setter?.call(followupInput, "用法是什么");
      followupInput.dispatchEvent(new Event("input", { bubbles: true }));
      followupInput.form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    expect(inputActiveCalls()).toEqual([true, false]);

    const manualToggle = Array.from(container.querySelectorAll("button")).find((b) =>
      b.textContent?.includes("补充原句"),
    ) as HTMLButtonElement;
    act(() => {
      manualToggle.click();
    });
    const manualInput = container.querySelector(
      'input[placeholder*="原句"]',
    ) as HTMLInputElement;
    act(() => {
      manualInput.focus();
      manualInput.dispatchEvent(new FocusEvent("focus", { bubbles: true }));
    });
    expect(inputActiveCalls()).toEqual([true, false, true]);

    const dictToggle = Array.from(container.querySelectorAll(".wp-drawer-tab")).find((b) =>
      b.textContent?.includes("词典释义"),
    ) as HTMLButtonElement;
    if (dictToggle) {
      act(() => {
        dictToggle.click();
      });
      expect(inputActiveCalls()).toEqual([true, false, true]);
    }

    const oaldTab = Array.from(container.querySelectorAll('[role="tab"]')).find((el) =>
      el.textContent?.includes("OALD 10"),
    ) as HTMLButtonElement | undefined;
    if (oaldTab) {
      act(() => {
        oaldTab.click();
      });
      await flushMicrotasks();
      expect(inputActiveCalls()).toEqual([true, false, true, false]);
    }

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("defers claim_pending_deep_links(word-popover) until get_selected_provider_id settles and dispatches claimed lookup", async () => {
    let resolveProvider!: (value: string | null) => void;
    const providerPromise = new Promise<string | null>((resolve) => {
      resolveProvider = resolve;
    });

    const baseImpl = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_selected_provider_id") {
        return providerPromise;
      }
      if (cmd === "claim_pending_deep_links") {
        return Promise.resolve([
          {
            kind: "lookup",
            payload: {
              word: "sanction",
              contextSentence: "The board refused to sanction the overrun.",
              sourceApp: "PopClip",
              cursor: { x: 120, y: 140 },
              latencyMs: 0,
            },
          },
        ]);
      }
      if (cmd === "run_word_lookup") {
        return Promise.resolve(null);
      }
      return baseImpl(cmd, args);
    });

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    expect(invokeMock).not.toHaveBeenCalledWith("claim_pending_deep_links", expect.anything());

    resolveProvider("prov-persisted-wp");
    await flushMicrotasks();
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("claim_pending_deep_links", {
      windowLabel: "word-popover",
    });

    const lookupCall = invokeMock.mock.calls.find(([cmd]) => cmd === "run_word_lookup");
    expect(lookupCall).toBeDefined();
    expect(
      (lookupCall![1] as { request: { word: string; providerId: string | null } }).request,
    ).toMatchObject({
      word: "sanction",
      providerId: "prov-persisted-wp",
    });

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("renders collapsed encounter timeline when lookupCount > 1 and syncs via AnkiSyncButton", async () => {
    const baseImpl = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_imported_dictionaries") return [];
      if (cmd === "run_word_lookup") {
        const channel = (args as { channel?: { onmessage?: ((event: unknown) => void) | null } })
          ?.channel;
        channel?.onmessage?.({
          kind: "offline-ready",
          dictStatus: { kind: "ready", entryCount: 80000, sizeBytes: 1024 },
          outcome: { kind: "not-found" },
          lookupCount: 3,
          previousLookup: {
            sourceApp: "Notes",
            lastSeenAt: Date.now() - 60_000,
            sourceSentence: "Earlier grim sentence.",
          },
          llmSkipped: false,
        });
        channel?.onmessage?.({
          kind: "completed",
          rawJson: JSON.stringify({
            word: "grim",
            lemma: "grim",
            pos: "adj.",
            context_meaning: "严峻的",
            note: "神情凝重",
          }),
          latencyMs: 25,
          cached: false,
          modelLabel: "gpt-4.1-mini",
        });
        return null;
      }
      if (cmd === "sync_words_to_ankiconnect") {
        return { added: 1, updated: 0, skipped: 0, failed: 0, errors: [] };
      }
      return baseImpl(cmd, args);
    });

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    act(() => {
      emitEvent("selection://word-lookup", {
        word: "grim",
        contextSentence: "She took in his grim expression.",
        sourceApp: "Safari",
      });
    });
    await flushMicrotasks();

    const toggle = container.querySelector<HTMLButtonElement>('[data-testid="word-encounter-toggle"]');
    expect(toggle).not.toBeNull();
    expect(toggle?.getAttribute("aria-expanded")).toBe("false");
    expect(toggle?.textContent).toContain("已遇 3 次 · 展开时间线");

    const syncBtn = container.querySelector<HTMLButtonElement>('[data-testid="anki-quick-sync-btn"]');
    expect(syncBtn).not.toBeNull();
    expect(syncBtn?.disabled).toBe(false);
    await act(async () => {
      syncBtn?.click();
    });
    await flushMicrotasks();
    expect(invokeMock).toHaveBeenCalledWith("sync_words_to_ankiconnect", {
      scope: { kind: "words", words: ["grim"] },
    });

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("preserves the 16px macOS corner radius when syncing hudWindow material on mount", async () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordPopover));
    });
    await flushMicrotasks();

    expect(setEffectsMock).toHaveBeenCalledWith({
      effects: ["hudWindow"],
      state: "active",
      radius: 16,
    });

    act(() => {
      root.unmount();
    });
    container.remove();
  });
});
