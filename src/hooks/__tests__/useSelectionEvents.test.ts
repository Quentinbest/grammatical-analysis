// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ActionId, ProviderConfig, ProviderId } from "../../domain/types.ts";

const { invokeMock, listenMock, listeners } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(),
  listeners: new Map<string, Set<(event: { payload: unknown }) => void>>(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: listenMock,
}));

import {
  type SelectionErrorEvent,
  type UseSelectionEventsOptions,
  useSelectionEvents,
} from "../useSelectionEvents.ts";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

function createDeferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

function Harness(props: UseSelectionEventsOptions) {
  useSelectionEvents(props);
  return null;
}

describe("useSelectionEvents deep-link bootstrap gating", () => {
  beforeEach(() => {
    listeners.clear();
    invokeMock.mockReset();
    listenMock.mockReset();
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    listenMock.mockImplementation(
      async (eventName: string, handler: (event: { payload: unknown }) => void) => {
        let set = listeners.get(eventName);
        if (!set) {
          set = new Set();
          listeners.set(eventName, set);
        }
        set.add(handler);
        return () => {
          listeners.get(eventName)?.delete(handler);
        };
      },
    );
  });

  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it("defers claim_pending_deep_links until listeners and provider bootstrap settle, then dispatches with persisted provider", async () => {
    const providersDeferred = createDeferred<ProviderConfig[]>();
    const selectedProviderDeferred = createDeferred<string | null>();

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_providers") {
        return providersDeferred.promise;
      }
      if (cmd === "list_actions") {
        return Promise.resolve([
          {
            id: "act-english-structure",
            name: "English Structure Analysis",
            systemPrompt: "Analyze",
            isBuiltIn: true,
            renderMode: "unified-3layer",
            htmlTemplate: null,
            cssTemplate: null,
          },
        ]);
      }
      if (cmd === "get_selected_provider_id") {
        return selectedProviderDeferred.promise;
      }
      if (cmd === "claim_pending_deep_links") {
        return Promise.resolve([
          {
            kind: "analyze",
            payload: {
              text: "I saw the man with the telescope.",
              hotkey: "DeepLink",
              latencyMs: 0,
            },
          },
        ]);
      }
      return Promise.resolve(null);
    });

    const startAnalysis = vi.fn().mockResolvedValue(undefined);
    const onCaptureError = vi.fn<(error: SelectionErrorEvent | null) => void>();
    const onChangeView = vi.fn();
    const onSetSentence = vi.fn();

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(
        createElement(Harness, {
          selectedProviderId: "prov-unhydrated-default" as ProviderId,
          selectedActionId: "act-english-structure" as ActionId,
          providersCount: 1,
          onCaptureError,
          onChangeView,
          onSetSentence,
          onSetWordQuery: vi.fn(),
          startAnalysis,
          loadAnalysisSnapshot: vi.fn(),
          startWordLookup: vi.fn().mockResolvedValue(undefined),
          loadWordHistoryEntry: vi.fn().mockResolvedValue(undefined),
        }),
      );
    });
    await flushMicrotasks();

    // Must not claim while provider bootstrap is still pending.
    expect(invokeMock).not.toHaveBeenCalledWith("claim_pending_deep_links", expect.anything());

    providersDeferred.resolve([
      {
        id: "prov-default" as ProviderId,
        kind: "ollama",
        name: "Ollama",
        baseUrl: "http://127.0.0.1:11434",
        model: "qwen2.5:7b",
      },
      {
        id: "prov-persisted" as ProviderId,
        kind: "anthropic",
        name: "Claude",
        baseUrl: "https://api.anthropic.com",
        apiKeyRef: "key:anthropic",
        model: "claude-sonnet-4",
      },
    ]);
    await flushMicrotasks();
    expect(invokeMock).not.toHaveBeenCalledWith("claim_pending_deep_links", expect.anything());

    selectedProviderDeferred.resolve("prov-persisted");
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("claim_pending_deep_links", {
      windowLabel: "main",
    });
    expect(onChangeView).toHaveBeenCalledWith("grammar");
    expect(onSetSentence).toHaveBeenCalledWith("I saw the man with the telescope.");
    expect(startAnalysis).toHaveBeenCalledWith({
      sourceText: "I saw the man with the telescope.",
      providerId: "prov-persisted",
      actionId: "act-english-structure",
    });

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("shows a provider-not-configured notice instead of silently dropping when providers is empty after bootstrap", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_providers") {
        return Promise.resolve([]);
      }
      if (cmd === "list_actions") {
        return Promise.resolve([
          {
            id: "act-english-structure",
            name: "English Structure Analysis",
            systemPrompt: "Analyze",
            isBuiltIn: true,
            renderMode: "unified-3layer",
            htmlTemplate: null,
            cssTemplate: null,
          },
        ]);
      }
      if (cmd === "get_selected_provider_id") {
        return Promise.resolve(null);
      }
      if (cmd === "claim_pending_deep_links") {
        return Promise.resolve([
          {
            kind: "analyze",
            payload: {
              text: "Queued before onboarding.",
              hotkey: "DeepLink",
              latencyMs: 0,
            },
          },
        ]);
      }
      return Promise.resolve(null);
    });

    const startAnalysis = vi.fn().mockResolvedValue(undefined);
    const onCaptureError = vi.fn<(error: SelectionErrorEvent | null) => void>();
    const onSetSentence = vi.fn();

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(
        createElement(Harness, {
          selectedProviderId: "prov-unhydrated-default" as ProviderId,
          selectedActionId: "act-english-structure" as ActionId,
          providersCount: 0,
          onCaptureError,
          onChangeView: vi.fn(),
          onSetSentence,
          onSetWordQuery: vi.fn(),
          startAnalysis,
          loadAnalysisSnapshot: vi.fn(),
          startWordLookup: vi.fn().mockResolvedValue(undefined),
          loadWordHistoryEntry: vi.fn().mockResolvedValue(undefined),
        }),
      );
    });
    await flushMicrotasks();

    expect(onSetSentence).toHaveBeenCalledWith("Queued before onboarding.");
    expect(startAnalysis).not.toHaveBeenCalled();
    expect(onCaptureError).toHaveBeenCalledWith(
      expect.objectContaining({
        code: "provider-not-configured",
        hotkey: "DeepLink",
      }),
    );

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("still claims pending deep links inside .finally() even if bootstrap IPC rejects", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "list_providers") {
        return Promise.reject(new Error("storage busy"));
      }
      if (cmd === "list_actions") {
        return Promise.resolve([]);
      }
      if (cmd === "get_selected_provider_id") {
        return Promise.resolve(null);
      }
      if (cmd === "claim_pending_deep_links") {
        return Promise.resolve([]);
      }
      return Promise.resolve(null);
    });

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);

    act(() => {
      root.render(
        createElement(Harness, {
          selectedProviderId: null,
          selectedActionId: null,
          providersCount: 0,
          onCaptureError: vi.fn(),
          onChangeView: vi.fn(),
          onSetSentence: vi.fn(),
          onSetWordQuery: vi.fn(),
          startAnalysis: vi.fn().mockResolvedValue(undefined),
          loadAnalysisSnapshot: vi.fn(),
          startWordLookup: vi.fn().mockResolvedValue(undefined),
          loadWordHistoryEntry: vi.fn().mockResolvedValue(undefined),
        }),
      );
    });
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("claim_pending_deep_links", {
      windowLabel: "main",
    });

    act(() => {
      root.unmount();
    });
    container.remove();
  });
});
