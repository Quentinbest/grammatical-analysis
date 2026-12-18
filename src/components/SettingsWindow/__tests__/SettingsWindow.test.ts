// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CustomAction, ProviderConfig, ProviderId } from "../../../domain/types.ts";
import type { WordLookupEntry } from "../../../domain/wordLookup.ts";

const invokeMock = vi.fn();
const listenMock = vi.fn();
const emitMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  Channel: class MockChannel {
    onmessage: ((event: unknown) => void) | null = null;
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
  emit: (...args: unknown[]) => emitMock(...args),
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: vi.fn(async () => () => {}),
  }),
}));

import { SettingsWindow } from "../SettingsWindow.tsx";

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe("SettingsWindow", () => {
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
    listenMock.mockReset();
    emitMock.mockReset();
    listenMock.mockResolvedValue(() => {});
    emitMock.mockResolvedValue(undefined);
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  it("passes persisted selected_provider_id to VocabTab story review instead of hardcoded providers[0]", async () => {
    const providers: ProviderConfig[] = [
      {
        kind: "ollama",
        id: "prov-ollama" as ProviderId,
        name: "Local Ollama",
        baseUrl: "http://127.0.0.1:11434",
        model: "qwen2.5:7b",
      },
      {
        kind: "openai-compatible",
        id: "prov-openai" as ProviderId,
        name: "OpenAI",
        baseUrl: "https://api.openai.com/v1",
        apiKeyRef: "key:openai",
        model: "gpt-4.1-mini",
      },
    ];
    const actions: CustomAction[] = [];
    const wordLookups: WordLookupEntry[] = [
      {
        id: "wl-1",
        word: "ephemeral",
        wordLower: "ephemeral",
        lemma: "ephemeral",
        contextNote: "短暂的",
        sourceSentence: "Trends are ephemeral.",
        sourceApp: "Safari",
        lookupCount: 3,
        firstLookedUpAt: Date.now() - 10_000,
        lastLookedUpAt: Date.now() - 1_000,
      },
    ];

    const storyRequests: Array<{ providerId: string | null }> = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_providers") return providers;
      if (cmd === "list_api_key_refs") return ["key:openai"];
      if (cmd === "list_actions") return actions;
      if (cmd === "list_history") return [];
      if (cmd === "list_word_lookups") return wordLookups;
      if (cmd === "get_selected_provider_id") return "prov-openai";
      if (cmd === "list_due_review_words") return [];
      if (cmd === "run_vocab_story_review") {
        const req = args?.request as { providerId: string | null } | undefined;
        storyRequests.push({ providerId: req?.providerId ?? null });
        return undefined;
      }
      return [];
    });

    await act(async () => {
      root.render(createElement(SettingsWindow));
    });
    await flushMicrotasks();

    const vocabTabBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.includes("查词记录"),
    );
    expect(vocabTabBtn).not.toBeNull();
    await act(async () => {
      vocabTabBtn?.click();
    });
    await flushMicrotasks();

    const generateBtn = Array.from(container.querySelectorAll<HTMLButtonElement>("button")).find(
      (b) => b.textContent?.trim() === "生成语境复习短文",
    );
    expect(generateBtn).not.toBeNull();
    await act(async () => {
      generateBtn?.click();
    });
    await flushMicrotasks();

    expect(storyRequests).toEqual([{ providerId: "prov-openai" }]);
  });

  it("renders a retryable error banner when initial load rejects", async () => {
    let shouldFail = true;
    invokeMock.mockImplementation(async (cmd: string) => {
      if (shouldFail) {
        throw new Error(`sqlite locked on ${cmd}`);
      }
      if (cmd === "list_providers") return [];
      if (cmd === "list_api_key_refs") return [];
      if (cmd === "list_actions") return [];
      if (cmd === "list_history") return [];
      if (cmd === "list_word_lookups") return [];
      if (cmd === "get_selected_provider_id") return null;
      return [];
    });

    await act(async () => {
      root.render(createElement(SettingsWindow));
    });
    await flushMicrotasks();

    const alert = container.querySelector('[role="alert"]');
    expect(alert).not.toBeNull();
    expect(alert?.textContent).toContain("sqlite locked");

    const retryBtn = Array.from(alert?.querySelectorAll<HTMLButtonElement>("button") ?? []).find(
      (b) => b.textContent?.trim() === "重试",
    );
    expect(retryBtn).toBeDefined();

    shouldFail = false;
    await act(async () => {
      retryBtn?.click();
    });
    await flushMicrotasks();

    expect(container.querySelector('[role="alert"]')).toBeNull();
  });
});
