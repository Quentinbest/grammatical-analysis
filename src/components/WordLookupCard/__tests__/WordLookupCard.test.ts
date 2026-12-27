// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { WordLookupState } from "../../../hooks/useWordLookup.ts";

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

import { WordSettingsTab } from "../../SettingsDrawer/WordSettingsTab.tsx";
import { WordPopoverContent } from "../../WordPopover/WordPopoverContent.tsx";
import { UI_COPY } from "../../../domain/copy.ts";
import { WordLookupCard } from "../WordLookupCard.tsx";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

const SAMPLE_STATE: Extract<WordLookupState, { readonly kind: "active" }> = {
  kind: "active",
  requestId: "req-variant-test-1",
  word: "sanction",
  contextSentence: "The board refused to sanction the overrun.",
  sourceApp: "Preview",
  lookupCount: 2,
  previousLookup: null,
  offline: {
    kind: "hit",
    entry: {
      word: "sanction",
      matchedLemma: "sanction",
      phonetic: "ˈsæŋkʃn",
      translation: "v. 批准；制裁\nn. 制裁；认可",
      definition: "v. give official permission or approval for an action",
      exchange: "p:sanctioned/i:sanctioning",
      pos: "v",
      collins: 4,
      oxford: true,
      tag: "cet6 ielts",
    },
  },
  llm: {
    kind: "ready",
    card: {
      kind: "structured",
      word: "sanction",
      lemma: "sanction",
      pos: "v.",
      contextMeaning: "批准；认可",
      note: "在正式机构语境中表示官方批准。",
      senseIndex: 1,
      englishHint: "officially approve or authorize",
    },
    rawJson: "{}",
    latencyMs: 320,
    cached: false,
    modelLabel: "gpt-4.1-mini",
  },
  escalation: { kind: "idle" },
};

const READY_DICT = { kind: "ready" as const, entryCount: 80000, sizeBytes: 6_500_000 };

describe("Variant C, Variant D, and heuristic gloss mode", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    try {
      window.localStorage?.clear?.();
    } catch {}
  });

  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it("renders Variant D two-column editorial layout and reveals Chinese gloss on click in heuristic mode", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(
        createElement(WordLookupCard, {
          state: SAMPLE_STATE,
          dictStatus: READY_DICT,
          heuristicGlossMode: true,
          onSpeak: () => {},
          onRetryLlm: () => {},
          onDownloadDict: () => {},
          onAnalyzeContextSentence: () => {},
          onSubmitManualContext: () => {},
        }),
      );
    });

    const card = container.querySelector(
      `article.word-lookup-card[aria-label="${UI_COPY.a11y.wordLookupResult}"]`,
    );
    expect(card).not.toBeNull();
    expect(container.querySelector(".word-editorial-grid")).not.toBeNull();
    expect(container.querySelector(".word-col-primary")).not.toBeNull();
    expect(container.querySelector(".word-col-reference")).not.toBeNull();

    expect(container.textContent).toContain("officially approve or authorize");
    expect(container.querySelector(".word-context-meaning")).toBeNull();

    const revealBtn = container.querySelector(
      '[data-testid="reveal-chinese-gloss"]',
    ) as HTMLButtonElement | null;
    expect(revealBtn).not.toBeNull();

    act(() => {
      revealBtn!.click();
    });

    expect(container.querySelector(".word-context-meaning")?.textContent).toBe("批准；认可");
    expect(container.textContent).toContain("义项 #1");

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("renders Variant C compact micro-gloss with expandable dictionary drawer and heuristic reveal", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(
        createElement(WordPopoverContent, {
          state: SAMPLE_STATE,
          dictStatus: READY_DICT,
          activeDictTabId: "ecdict",
          heuristicGlossMode: true,
          onSpeak: () => {},
          onRetryLlm: () => {},
          onDownloadDict: () => {},
          onAnalyzeContextSentence: () => {},
          onSubmitManualContext: () => {},
        }),
      );
    });

    expect(container.querySelector(".wp-micro-gloss")).not.toBeNull();
    expect(container.querySelector(".wp-context-meaning")).toBeNull();
    expect(container.textContent).toContain("officially approve or authorize");

    const drawerToggle = container.querySelector(".wp-drawer-toggle") as HTMLButtonElement | null;
    expect(drawerToggle).not.toBeNull();
    expect(drawerToggle?.getAttribute("aria-expanded")).toBe("false");
    expect(container.querySelector(".wp-drawer-body")).toBeNull();

    act(() => {
      drawerToggle!.click();
    });
    expect(drawerToggle?.getAttribute("aria-expanded")).toBe("true");
    expect(container.querySelector(".wp-drawer-body")).not.toBeNull();

    const revealBtn = container.querySelector(
      '[data-testid="reveal-chinese-gloss"]',
    ) as HTMLButtonElement | null;
    expect(revealBtn).not.toBeNull();
    act(() => {
      revealBtn!.click();
    });
    expect(container.querySelector(".wp-context-meaning")?.textContent).toBe("批准；认可");
    const timelineToggle = container.querySelector<HTMLButtonElement>(
      '[data-testid="word-encounter-toggle"]',
    );
    expect(timelineToggle).not.toBeNull();
    expect(timelineToggle?.getAttribute("aria-expanded")).toBe("false");
    expect(container.querySelector('[data-testid="anki-quick-sync-btn"]')).not.toBeNull();

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("persists heuristic_gloss_mode toggle from WordSettingsTab", async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_app_preferences") {
        return { heuristic_gloss_mode: "false" };
      }
      if (cmd === "get_privacy_blacklist") {
        return [];
      }
      if (cmd === "list_imported_dictionaries") {
        return [];
      }
      if (cmd === "get_kaikki_status") {
        return { kind: "missing" };
      }
      return null;
    });

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(createElement(WordSettingsTab, { providers: [] }));
    });
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });

    const toggle = container.querySelector(
      `button[role="switch"][aria-label="${UI_COPY.a11y.heuristicGlossMode}"]`,
    ) as HTMLButtonElement | null;
    expect(toggle).not.toBeNull();
    expect(toggle?.getAttribute("aria-checked")).toBe("false");

    await act(async () => {
      toggle!.click();
      await Promise.resolve();
    });

    expect(toggle?.getAttribute("aria-checked")).toBe("true");
    expect(invokeMock).toHaveBeenCalledWith("set_app_preference", {
      key: "heuristic_gloss_mode",
      value: "true",
    });

    act(() => {
      root.unmount();
    });
    container.remove();
  });
});
