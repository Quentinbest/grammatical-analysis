// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UI_COPY } from "../../../domain/copy.ts";
import type { ActionId, CustomAction, ProviderConfig, ProviderId } from "../../../domain/types.ts";
import { MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY } from "../../../domain/windowAppearance.ts";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  Channel: class MockChannel {
    onmessage: ((event: unknown) => void) | null = null;
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

import { App } from "../../../App.tsx";
import { SelectionPill } from "../../SelectionPill/index.ts";
import { SettingsDrawer } from "../SettingsDrawer.tsx";

function setNativeValue(el: HTMLInputElement | HTMLSelectElement, value: string): void {
  const proto =
    el instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
  setter?.call(el, value);
  el.dispatchEvent(new Event("input", { bubbles: true }));
  el.dispatchEvent(new Event("change", { bubbles: true }));
}

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

async function clickSettingsTab(container: HTMLElement, labelPrefix: string): Promise<void> {
  const tabBtn = Array.from(container.querySelectorAll<HTMLButtonElement>(".drawer-tabs button")).find(
    (b) => b.textContent?.trim().startsWith(labelPrefix),
  );
  expect(tabBtn).toBeDefined();
  await act(async () => {
    tabBtn?.click();
  });
}

describe("SettingsDrawer and App regressions", () => {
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
    listenMock.mockResolvedValue(() => {});
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  it("syncs SettingsDrawer draft when persisted SQLite providers load asynchronously", async () => {
    const persistedProviders: ProviderConfig[] = [
      {
        kind: "ollama",
        id: "prov-ollama" as ProviderId,
        name: "Local Ollama Custom",
        baseUrl: "http://127.0.0.1:11434",
        model: "llama3.2:latest",
      },
    ];
    const persistedActions: CustomAction[] = [
      {
        id: "act-english-structure" as ActionId,
        name: "English Structure Analysis",
        systemPrompt: "Persisted prompt",
        isBuiltIn: true,
        renderMode: "unified-3layer",
        htmlTemplate: null,
        cssTemplate: null,
      },
    ];
    const upserted: ProviderConfig[] = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_providers") return persistedProviders;
      if (cmd === "list_actions") return persistedActions;
      if (cmd === "list_history") return [];
      if (cmd === "list_api_key_refs") return [];
      if (cmd === "upsert_provider") {
        upserted.push(args?.config as ProviderConfig);
        return undefined;
      }
      return undefined;
    });

    await act(async () => {
      root.render(createElement(App));
    });
    await flushMicrotasks();

    const settingsBtn = Array.from(container.querySelectorAll("button")).find(
      (b) => b.textContent?.trim() === "设置",
    );
    await act(async () => {
      settingsBtn?.click();
    });

    const modelInput = container.querySelector(
      'input[placeholder="qwen2.5:14b"]',
    ) as HTMLInputElement | null;
    expect(modelInput?.value).toBe("llama3.2:latest");

    const form = container.querySelector(".drawer-form") as HTMLFormElement | null;
    await act(async () => {
      form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    await flushMicrotasks();

    expect(upserted[0]?.model).toBe("llama3.2:latest");
  });

  it("Quick Preset selects preset provider ID instead of overwriting prov-ollama", async () => {
    const persistedProviders: ProviderConfig[] = [
      {
        kind: "ollama",
        id: "prov-ollama" as ProviderId,
        name: "Local Ollama",
        baseUrl: "http://localhost:11434",
        model: "qwen2.5:14b",
      },
      {
        kind: "openai-compatible",
        id: "provider-deepseek" as ProviderId,
        name: "Cloud · DeepSeek (deepseek-chat)",
        baseUrl: "https://api.deepseek.com/v1",
        apiKeyRef: "deepseek",
        model: "deepseek-chat",
      },
    ];
    const upsertedIds: string[] = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_providers") return persistedProviders;
      if (cmd === "list_actions") return [];
      if (cmd === "list_history") return [];
      if (cmd === "list_api_key_refs") return [];
      if (cmd === "upsert_provider") {
        upsertedIds.push((args?.config as ProviderConfig).id);
        return undefined;
      }
      return undefined;
    });

    await act(async () => {
      root.render(createElement(App));
    });
    await flushMicrotasks();

    const settingsBtn = Array.from(container.querySelectorAll("button")).find(
      (b) => b.textContent?.trim() === "设置",
    );
    await act(async () => {
      settingsBtn?.click();
    });

    const deepseekBtn = Array.from(container.querySelectorAll(".drawer-presets button")).find(
      (b) => b.textContent?.trim() === "DeepSeek",
    ) as HTMLButtonElement | undefined;
    await act(async () => {
      deepseekBtn?.click();
    });

    const form = container.querySelector(".drawer-form") as HTMLFormElement | null;
    await act(async () => {
      form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    await flushMicrotasks();

    expect(upsertedIds[0]).toBe("provider-deepseek");
  });

  it("auto-assigns apiKeyRef and persists secret when saving API key for LM Studio", async () => {
    const persistedProviders: ProviderConfig[] = [
      {
        kind: "openai-compatible",
        id: "prov-lmstudio" as ProviderId,
        name: "Local LM Studio",
        baseUrl: "http://localhost:1234/v1",
        apiKeyRef: "",
        model: "qwen2.5-14b-instruct",
      },
    ];
    const setApiKeyCalls: Array<{ keyRef: string; secretValue: string }> = [];

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_providers") return persistedProviders;
      if (cmd === "list_actions") return [];
      if (cmd === "list_history") return [];
      if (cmd === "list_api_key_refs") return [];
      if (cmd === "set_api_key") {
        setApiKeyCalls.push({
          keyRef: String(args?.keyRef ?? ""),
          secretValue: String(args?.secretValue ?? ""),
        });
      }
      return undefined;
    });

    await act(async () => {
      root.render(createElement(App));
    });
    await flushMicrotasks();

    const settingsBtn = Array.from(container.querySelectorAll("button")).find(
      (b) => b.textContent?.trim() === "设置",
    );
    await act(async () => {
      settingsBtn?.click();
    });

    const secretInput = container.querySelector('input[type="password"]') as HTMLInputElement | null;
    expect(secretInput).not.toBeNull();
    await act(async () => {
      if (secretInput) setNativeValue(secretInput, "sk-local-secret");
    });

    const form = container.querySelector(".drawer-form") as HTMLFormElement | null;
    await act(async () => {
      form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    await flushMicrotasks();

    expect(setApiKeyCalls).toEqual([
      { keyRef: "key:prov-lmstudio", secretValue: "sk-local-secret" },
    ]);
  });

  it("preserves $', {{content}}, and <T> in custom HTML templates and keeps result bound to its action", async () => {
    const persistedProviders: ProviderConfig[] = [
      {
        kind: "ollama",
        id: "prov-ollama" as ProviderId,
        name: "Local Ollama",
        baseUrl: "http://localhost:11434",
        model: "qwen2.5:14b",
      },
    ];
    const persistedActions: CustomAction[] = [
      {
        id: "act-compact-html" as ActionId,
        name: "Compact HTML Card",
        systemPrompt: "Output HTML",
        isBuiltIn: true,
        renderMode: "custom-html",
        htmlTemplate:
          '<section><header class="hdr">{{sourceText}}</header><div class="body">{{content}}</div></section>',
        cssTemplate: null,
      },
      {
        id: "act-english-structure" as ActionId,
        name: "English Structure Analysis",
        systemPrompt: "Output JSON",
        isBuiltIn: true,
        renderMode: "unified-3layer",
        htmlTemplate: null,
        cssTemplate: null,
      },
    ];

    const trickySentence = "Cost is $' and placeholder {{content}} with <T> generic.";

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_providers") return persistedProviders;
      if (cmd === "list_actions") return persistedActions;
      if (cmd === "list_history") return [];
      if (cmd === "list_api_key_refs") return [];
      if (cmd === "run_analysis") {
        const channel = args?.channel as { onmessage?: (e: unknown) => void } | undefined;
        channel?.onmessage?.({
          kind: "completed",
          rawJson: "<p>INJECTED_LLM_OUTPUT</p>",
          latencyMs: 42,
        });
      }
      return undefined;
    });

    await act(async () => {
      root.render(createElement(App));
    });
    await flushMicrotasks();

    const actionSelect = container.querySelector(
      `select[aria-label="${UI_COPY.a11y.actionSelect}"]`,
    ) as HTMLSelectElement | null;
    await act(async () => {
      if (actionSelect) setNativeValue(actionSelect, "act-compact-html");
    });

    const sentenceInput = container.querySelector(".sentence-input") as HTMLInputElement | null;
    await act(async () => {
      if (sentenceInput) setNativeValue(sentenceInput, trickySentence);
    });

    const topForm = container.querySelector(".topbar-input-row") as HTMLFormElement | null;
    await act(async () => {
      topForm?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    await flushMicrotasks();

    const sandboxHost = container.querySelector('[data-sandbox="custom-template"]');
    const headerText = sandboxHost?.shadowRoot?.querySelector(".hdr")?.textContent ?? "";
    expect(headerText).toBe(trickySentence);

    await act(async () => {
      if (actionSelect) setNativeValue(actionSelect, "act-english-structure");
    });

    expect(container.querySelector('[data-card-kind="fallback"]')).toBeNull();
    expect(container.querySelector('[data-sandbox="custom-template"]')).not.toBeNull();
  });

  it("supports 2026 vendor/model selection in footer ModelPicker, SettingsDrawer model chips, and Background Selection Assistant switch", async () => {
    const persistedProviders: ProviderConfig[] = [
      {
        kind: "openai-compatible",
        id: "prov-openai" as ProviderId,
        name: "OpenAI · GPT-6.2 Sol",
        baseUrl: "https://api.openai.com/v1",
        apiKeyRef: "key:openai",
        model: "gpt-6.2-sol",
      },
      {
        kind: "anthropic",
        id: "prov-anthropic-haiku-55" as ProviderId,
        name: "Anthropic · Claude Haiku 5.5",
        baseUrl: "https://api.anthropic.com",
        apiKeyRef: "key:anthropic",
        model: "claude-haiku-5-5",
      },
      {
        kind: "openai-compatible",
        id: "prov-gemini-4-hydrogen" as ProviderId,
        name: "Google · Gemini 4 Hydrogen",
        baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
        apiKeyRef: "gemini",
        model: "gemini-4-hydrogen",
      },
    ];
    const persistedActions: CustomAction[] = [
      {
        id: "act-english-structure" as ActionId,
        name: "English Structure Analysis",
        systemPrompt: "Output JSON",
        isBuiltIn: true,
        renderMode: "unified-3layer",
        htmlTemplate: null,
        cssTemplate: null,
      },
    ];
    const analyzedProviders: string[] = [];
    const upsertedProviders: ProviderConfig[] = [];
    const setApiKeyCalls: Array<{ keyRef: string; secretValue: string }> = [];
    const popupToggleCalls: boolean[] = [];
    let openPrivacyCalls = 0;
    let assistantStatusHandler: ((event: { payload: unknown }) => void) | null = null;

    listenMock.mockImplementation(async (eventName: string, cb: (event: { payload: unknown }) => void) => {
      if (eventName === "assistant://status") {
        assistantStatusHandler = cb;
      }
      return () => {};
    });

    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_providers") return persistedProviders;
      if (cmd === "list_actions") return persistedActions;
      if (cmd === "list_history") return [];
      if (cmd === "list_api_key_refs") return ["key:anthropic"];
      if (cmd === "get_selection_assistant_status") {
        return {
          popupEnabled: true,
          accessibilityTrusted: false,
          eventTapActive: false,
          residentInTray: true,
        };
      }
      if (cmd === "open_macos_privacy_settings") {
        openPrivacyCalls += 1;
        return undefined;
      }
      if (cmd === "set_selection_popup_enabled") {
        popupToggleCalls.push(Boolean(args?.enabled));
        return {
          popupEnabled: Boolean(args?.enabled),
          accessibilityTrusted: false,
          eventTapActive: false,
          residentInTray: true,
        };
      }
      if (cmd === "upsert_provider") {
        upsertedProviders.push(args?.config as ProviderConfig);
        return undefined;
      }
      if (cmd === "set_api_key") {
        setApiKeyCalls.push({
          keyRef: String(args?.keyRef ?? ""),
          secretValue: String(args?.secretValue ?? ""),
        });
        return undefined;
      }
      if (cmd === "run_analysis") {
        const req = args?.request as { providerId?: string } | undefined;
        analyzedProviders.push(String(req?.providerId ?? ""));
      }
      return undefined;
    });

    await act(async () => {
      root.render(createElement(App));
    });
    await flushMicrotasks();

    // Footer ModelPicker displays short label + vendor SVG icon
    const pickerTrigger = container.querySelector<HTMLButtonElement>(
      `.app-footer-bar button[aria-label="${UI_COPY.a11y.providerSelect}"]`,
    );
    expect(pickerTrigger).not.toBeNull();
    expect(pickerTrigger?.textContent).toContain("GPT-6.2 Sol");
    expect(pickerTrigger?.querySelector('[data-vendor="openai"]')).not.toBeNull();

    await act(async () => {
      pickerTrigger?.click();
    });

    const haikuOption = container.querySelector<HTMLButtonElement>(
      '[data-provider-id="prov-anthropic-haiku-55"]',
    );
    expect(haikuOption?.textContent).toContain("Claude Haiku 5.5");
    await act(async () => {
      haikuOption?.click();
    });

    expect(pickerTrigger?.textContent).toContain("Claude Haiku 5.5");
    expect(pickerTrigger?.querySelector('[data-vendor="anthropic"]')).not.toBeNull();

    const sentenceInput = container.querySelector<HTMLInputElement>(".sentence-input");
    await act(async () => {
      if (sentenceInput) setNativeValue(sentenceInput, "Syntax matters.");
    });
    const topForm = container.querySelector<HTMLFormElement>(".topbar-input-row");
    await act(async () => {
      topForm?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    await flushMicrotasks();
    expect(analyzedProviders).toEqual(["prov-anthropic-haiku-55"]);

    // Open SettingsDrawer, test Background Selection Assistant toggle on 通用 tab, then model chips on Providers tab
    const settingsBtn = Array.from(
      container.querySelectorAll<HTMLButtonElement>(".app-footer-bar button"),
    ).find((b) => b.textContent?.trim() === "设置");
    await act(async () => {
      settingsBtn?.click();
    });
    await flushMicrotasks();

    await clickSettingsTab(container, "通用");
    const permissionBanner = container.querySelector(".drawer-permission-banner");
    expect(permissionBanner?.textContent).toContain("未获得 macOS 辅助功能权限");
    const openPrivacyBtn = Array.from(
      container.querySelectorAll<HTMLButtonElement>(".drawer-permission-actions button"),
    ).find((b) => b.textContent?.trim() === "打开系统设置");
    await act(async () => {
      openPrivacyBtn?.click();
    });
    expect(openPrivacyCalls).toBe(1);

    const assistantSwitch = container.querySelector<HTMLButtonElement>(
      `button[role="switch"][aria-label="${UI_COPY.a11y.backgroundSelectionAssistant}"]`,
    );
    expect(assistantSwitch?.getAttribute("aria-checked")).toBe("true");
    await act(async () => {
      assistantSwitch?.click();
    });
    await flushMicrotasks();
    expect(popupToggleCalls).toEqual([false]);
    expect(assistantSwitch?.getAttribute("aria-checked")).toBe("false");

    await act(async () => {
      assistantStatusHandler?.({
        payload: {
          popupEnabled: true,
          accessibilityTrusted: true,
          eventTapActive: false,
          residentInTray: true,
        },
      });
    });
    expect(assistantSwitch?.getAttribute("aria-checked")).toBe("true");
    expect(container.querySelector(".drawer-permission-banner")?.textContent).toContain(
      "事件监听尚未就绪",
    );

    await act(async () => {
      assistantStatusHandler?.({
        payload: {
          popupEnabled: true,
          accessibilityTrusted: true,
          eventTapActive: true,
          residentInTray: true,
        },
      });
    });
    expect(container.querySelector(".drawer-permission-banner")).toBeNull();

    await clickSettingsTab(container, "模型服务");
    const geminiPresetBtn = Array.from(
      container.querySelectorAll<HTMLButtonElement>(".drawer-presets button"),
    ).find((b) => b.textContent?.trim() === "Gemini");
    await act(async () => {
      geminiPresetBtn?.click();
    });

    const secretInput = container.querySelector<HTMLInputElement>('input[type="password"]');
    await act(async () => {
      if (secretInput) setNativeValue(secretInput, "sk-gemini-shared-secret");
    });

    const hydrogenChip = container.querySelector<HTMLButtonElement>(
      '[data-model-preset="prov-gemini-4-hydrogen"]',
    );
    expect(hydrogenChip?.textContent).toBe("Gemini 4 Hydrogen");
    await act(async () => {
      hydrogenChip?.click();
    });
    expect(secretInput?.value).toBe("sk-gemini-shared-secret");

    const drawerForm = container.querySelector<HTMLFormElement>(".drawer-form");
    await act(async () => {
      drawerForm?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    await flushMicrotasks();

    expect(upsertedProviders[0]).toMatchObject({
      id: "prov-gemini-4-hydrogen",
      model: "gemini-4-hydrogen",
      apiKeyRef: "gemini",
    });
    expect(setApiKeyCalls).toEqual([
      { keyRef: "gemini", secretValue: "sk-gemini-shared-secret" },
    ]);

    await act(async () => {
      if (secretInput) setNativeValue(secretInput, "sk-gemini-unsaved-secret");
    });
    expect(secretInput?.value).toBe("sk-gemini-unsaved-secret");

    const deepseekPresetBtn = Array.from(
      container.querySelectorAll<HTMLButtonElement>(".drawer-presets button"),
    ).find((b) => b.textContent?.trim() === "DeepSeek");
    await act(async () => {
      deepseekPresetBtn?.click();
    });
    expect(secretInput?.value).toBe("");
  });

  it("renders Prototype C SelectionPill with inline labels, SVG icons, no keydown listener, and dispatches commands", async () => {
    const invokedCalls: Array<{ cmd: string; args: unknown }> = [];
    invokeMock.mockImplementation(async (cmd: string, args?: unknown) => {
      invokedCalls.push({ cmd, args });
      return undefined;
    });

    await act(async () => {
      root.render(createElement(SelectionPill));
    });
    await flushMicrotasks();

    const wordBtn = container.querySelector<HTMLButtonElement>(
      '.selection-pill-action[data-mode="word"]',
    );
    const grammarBtn = container.querySelector<HTMLButtonElement>(
      '.selection-pill-action[data-mode="grammar"]',
    );
    expect(wordBtn?.getAttribute("aria-label")).toBe("查词");
    expect(grammarBtn?.getAttribute("aria-label")).toBe("句型");
    expect(wordBtn?.getAttribute("title")).toBeNull();
    expect(grammarBtn?.getAttribute("title")).toBeNull();
    expect(wordBtn?.querySelector(".selection-pill-label")?.textContent).toBe("查词");
    expect(grammarBtn?.querySelector(".selection-pill-label")?.textContent).toBe("句型");
    expect(wordBtn?.querySelector("svg")).not.toBeNull();
    expect(grammarBtn?.querySelector("svg")).not.toBeNull();

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    });
    expect(invokedCalls).toEqual([]);

    await act(async () => {
      wordBtn?.click();
      grammarBtn?.click();
    });

    const dismissBtn = container.querySelector<HTMLButtonElement>(".selection-pill-dismiss");
    expect(dismissBtn?.querySelector("svg")).not.toBeNull();
    await act(async () => {
      dismissBtn?.click();
    });

    expect(invokedCalls).toEqual([
      { cmd: "confirm_selection_pill", args: { mode: "word" } },
      { cmd: "confirm_selection_pill", args: { mode: "grammar" } },
      { cmd: "dismiss_selection_pill", args: undefined },
    ]);
  });

  it("tracks SelectionPill hover via selection-pill://pointer and resets hovered/focus state on candidate and confirm", async () => {
    const handlers = new Map<string, (event: { payload: unknown }) => void>();
    listenMock.mockImplementation(
      async (eventName: string, handler: (event: { payload: unknown }) => void) => {
        handlers.set(eventName, handler);
        return () => {
          handlers.delete(eventName);
        };
      },
    );
    invokeMock.mockResolvedValue(undefined);

    await act(async () => {
      root.render(createElement(SelectionPill));
    });
    await flushMicrotasks();

    const wordBtn = container.querySelector<HTMLButtonElement>(
      '.selection-pill-action[data-mode="word"]',
    )!;
    const grammarBtn = container.querySelector<HTMLButtonElement>(
      '.selection-pill-action[data-mode="grammar"]',
    )!;
    const originalElementFromPoint = document.elementFromPoint;
    const elementFromPointMock = vi.fn((x: number, _y: number) => {
      if (x < 40) return wordBtn.querySelector("svg");
      if (x < 80) return grammarBtn;
      return container.querySelector(".selection-pill-dismiss");
    });
    document.elementFromPoint = elementFromPointMock as unknown as typeof document.elementFromPoint;

    try {
      await act(async () => {
        handlers.get("selection-pill://pointer")?.({ payload: { inside: true, x: 18, y: 16 } });
      });
      expect(wordBtn.classList.contains("is-hovered")).toBe(true);
      expect(grammarBtn.classList.contains("is-hovered")).toBe(false);

      await act(async () => {
        handlers.get("selection-pill://pointer")?.({ payload: { inside: true, x: 52, y: 16 } });
      });
      expect(wordBtn.classList.contains("is-hovered")).toBe(false);
      expect(grammarBtn.classList.contains("is-hovered")).toBe(true);

      grammarBtn.focus();
      expect(document.activeElement).toBe(grammarBtn);

      await act(async () => {
        handlers.get("selection://candidate")?.({
          payload: { previewText: null, recommendedMode: "grammar" },
        });
      });
      expect(wordBtn.classList.contains("is-recommended")).toBe(false);
      expect(grammarBtn.classList.contains("is-recommended")).toBe(false);

      await act(async () => {
        handlers.get("selection://candidate")?.({
          payload: { previewText: "sanction", recommendedMode: "word" },
        });
      });
      expect(grammarBtn.classList.contains("is-hovered")).toBe(false);
      expect(wordBtn.classList.contains("is-hovered")).toBe(false);
      expect(wordBtn.classList.contains("is-recommended")).toBe(true);
      expect(document.activeElement).not.toBe(grammarBtn);

      await act(async () => {
        handlers.get("selection-pill://pointer")?.({ payload: { inside: true, x: 18, y: 16 } });
      });
      expect(wordBtn.classList.contains("is-hovered")).toBe(true);

      wordBtn.focus();
      await act(async () => {
        wordBtn.click();
      });
      expect(wordBtn.classList.contains("is-hovered")).toBe(false);
      expect(document.activeElement).not.toBe(wordBtn);

      await act(async () => {
        handlers.get("selection-pill://pointer")?.({ payload: { inside: true, x: 18, y: 16 } });
      });
      expect(wordBtn.classList.contains("is-hovered")).toBe(true);
      await act(async () => {
        handlers.get("selection-pill://pointer")?.({ payload: { inside: false, x: -1, y: -1 } });
      });
      expect(wordBtn.classList.contains("is-hovered")).toBe(false);
    } finally {
      document.elementFromPoint = originalElementFromPoint;
    }
  });

  it("marks both standalone SettingsDrawer header and h2 title as Tauri Overlay drag regions", async () => {
    invokeMock.mockResolvedValue(undefined);

    await act(async () => {
      root.render(
        createElement(SettingsDrawer, {
          isOpen: true,
          standalone: true,
          theme: "oxford-navy",
          providers: [],
          configuredKeyRefs: [],
          actions: [],
          history: [],
          onClose: () => {},
          onSaveProvider: async () => {},
          onSaveAction: async () => {},
          onSelectHistory: () => {},
          onRefreshHistory: async () => {},
        }),
      );
    });
    await flushMicrotasks();

    const header = container.querySelector<HTMLElement>(".drawer-panel.is-standalone .drawer-header");
    const heading = container.querySelector<HTMLElement>(
      ".drawer-panel.is-standalone .drawer-header h2",
    );
    expect(header?.hasAttribute("data-tauri-drag-region")).toBe(true);
    expect(heading?.hasAttribute("data-tauri-drag-region")).toBe(true);
  });

  it("renders all 3 main window size presets, highlights active preset, and invokes set_main_window_size_preset", async () => {
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_main_window_size_preset") return "dual";
      if (cmd === "set_main_window_size_preset") return args?.preset;
      return undefined;
    });

    await act(async () => {
      root.render(
        createElement(SettingsDrawer, {
          isOpen: true,
          standalone: true,
          theme: "oxford-navy",
          providers: [],
          configuredKeyRefs: [],
          actions: [],
          history: [],
          onClose: () => {},
          onSaveProvider: async () => {},
          onSaveAction: async () => {},
          onSelectHistory: () => {},
          onRefreshHistory: async () => {},
        }),
      );
    });
    await flushMicrotasks();

    await clickSettingsTab(container, "通用");
    const group = container.querySelector(`[role="group"][aria-label="${UI_COPY.a11y.mainWindowSizePreset}"]`);
    expect(group).not.toBeNull();
    const buttons = Array.from(group?.querySelectorAll("button") ?? []);
    expect(buttons.map((btn) => btn.textContent?.trim())).toEqual([
      "单栏 (680×540)",
      "双栏 (860×620)",
      "最大化 (1040×740)",
    ]);
    expect(buttons[0]?.getAttribute("aria-pressed")).toBe("false");
    expect(buttons[1]?.getAttribute("aria-pressed")).toBe("true");
    expect(buttons[2]?.getAttribute("aria-pressed")).toBe("false");

    await act(async () => {
      buttons[2]?.click();
    });
    await flushMicrotasks();

    expect(invokeMock).toHaveBeenCalledWith("set_main_window_size_preset", { preset: "max" });
    expect(buttons[1]?.getAttribute("aria-pressed")).toBe("false");
    expect(buttons[2]?.getAttribute("aria-pressed")).toBe("true");
  });

  it("re-reads stored main window size preset when reopened in non-Tauri mode", async () => {
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    const originalLocalStorage = Object.getOwnPropertyDescriptor(window, "localStorage");
    const store = new Map<string, string>();
    Object.defineProperty(window, "localStorage", {
      configurable: true,
      writable: true,
      value: {
        get length() {
          return store.size;
        },
        clear: () => store.clear(),
        getItem: (key: string) => store.get(key) ?? null,
        key: (index: number) => Array.from(store.keys())[index] ?? null,
        removeItem: (key: string) => store.delete(key),
        setItem: (key: string, value: string) => store.set(key, String(value)),
      } satisfies Storage,
    });

    try {
      window.localStorage.setItem(MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY, "single");

      const baseProps = {
        theme: "oxford-navy" as const,
        providers: [],
        configuredKeyRefs: [],
        actions: [],
        history: [],
        onClose: () => {},
        onSaveProvider: async () => {},
        onSaveAction: async () => {},
        onSelectHistory: () => {},
        onRefreshHistory: async () => {},
      };

      await act(async () => {
        root.render(createElement(SettingsDrawer, { ...baseProps, isOpen: false }));
      });
      await flushMicrotasks();

      window.localStorage.setItem(MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY, "max");

      await act(async () => {
        root.render(createElement(SettingsDrawer, { ...baseProps, isOpen: true }));
      });
      await flushMicrotasks();

      await clickSettingsTab(container, "通用");
      const buttons = Array.from(
        container.querySelectorAll(`[role="group"][aria-label="${UI_COPY.a11y.mainWindowSizePreset}"] button`),
      );
      expect(buttons[0]?.getAttribute("aria-pressed")).toBe("false");
      expect(buttons[1]?.getAttribute("aria-pressed")).toBe("false");
      expect(buttons[2]?.getAttribute("aria-pressed")).toBe("true");
    } finally {
      if (originalLocalStorage) {
        Object.defineProperty(window, "localStorage", originalLocalStorage);
      } else {
        Reflect.deleteProperty(window, "localStorage");
      }
    }
  });

  it("renders the 3 global settings rows only on the 通用 tab and not on Providers or History", async () => {
    invokeMock.mockResolvedValue(undefined);

    await act(async () => {
      root.render(
        createElement(SettingsDrawer, {
          isOpen: true,
          standalone: true,
          theme: "oxford-navy",
          providers: [],
          configuredKeyRefs: [],
          actions: [],
          history: [],
          onClose: () => {},
          onSaveProvider: async () => {},
          onSaveAction: async () => {},
          onSelectHistory: () => {},
          onRefreshHistory: async () => {},
        }),
      );
    });
    await flushMicrotasks();

    const tabLabels = Array.from(container.querySelectorAll(".drawer-tabs button")).map((b) =>
      b.textContent?.trim(),
    );
    expect(tabLabels[0]).toBe("通用");
    expect(tabLabels[1]).toBe("模型服务 (0)");

    expect(container.querySelectorAll(".drawer-assistant-row").length).toBe(0);

    await clickSettingsTab(container, "通用");
    expect(container.querySelectorAll(".drawer-assistant-row").length).toBe(11);
    expect(
      container.querySelector(`button[role="switch"][aria-label="${UI_COPY.a11y.backgroundSelectionAssistant}"]`),
    ).not.toBeNull();
    expect(
      container.querySelector(`button[role="switch"][aria-label="${UI_COPY.a11y.frostedGlassWindow}"]`),
    ).not.toBeNull();
    expect(
      container.querySelector(`[role="group"][aria-label="${UI_COPY.a11y.mainWindowSizePreset}"]`),
    ).not.toBeNull();

    await clickSettingsTab(container, "分析历史");
    expect(container.querySelectorAll(".drawer-assistant-row").length).toBe(0);
  });

  it("groups providers by vendor with VendorIcon data-vendor on rows, presets, and editor header, and collapses Advanced fields", async () => {
    invokeMock.mockResolvedValue(undefined);
    const providers: ProviderConfig[] = [
      {
        kind: "ollama",
        id: "prov-ollama" as ProviderId,
        name: "Local Ollama",
        baseUrl: "http://localhost:11434",
        model: "qwen2.5:14b",
      },
      {
        kind: "anthropic",
        id: "prov-anthropic" as ProviderId,
        name: "Anthropic · Claude",
        baseUrl: "https://api.anthropic.com",
        apiKeyRef: "key:anthropic",
        model: "claude-haiku-5-5",
      },
      {
        kind: "openai-compatible",
        id: "prov-openai" as ProviderId,
        name: "OpenAI · GPT-6.2 Sol",
        baseUrl: "https://api.openai.com/v1",
        apiKeyRef: "key:openai",
        model: "gpt-6.2-sol",
      },
    ];

    await act(async () => {
      root.render(
        createElement(SettingsDrawer, {
          isOpen: true,
          standalone: true,
          theme: "oxford-navy",
          providers,
          configuredKeyRefs: ["key:openai"],
          actions: [],
          history: [],
          onClose: () => {},
          onSaveProvider: async () => {},
          onSaveAction: async () => {},
          onSelectHistory: () => {},
          onRefreshHistory: async () => {},
        }),
      );
    });
    await flushMicrotasks();

    const groupLabels = Array.from(container.querySelectorAll(".providers-group-label")).map((el) =>
      el.textContent?.trim(),
    );
    expect(groupLabels).toEqual(["OpenAI", "Anthropic", "Local"]);

    const rows = Array.from(container.querySelectorAll<HTMLButtonElement>(".providers-list-item"));
    expect(rows.map((r) => r.querySelector("[data-vendor]")?.getAttribute("data-vendor"))).toEqual([
      "openai",
      "anthropic",
      "ollama",
    ]);

    const presetButtons = Array.from(container.querySelectorAll(".drawer-presets button"));
    expect(presetButtons.length).toBeGreaterThan(0);
    expect(presetButtons.every((btn) => btn.querySelector("[data-vendor]") !== null)).toBe(true);

    expect(
      container.querySelector('.providers-editor-header [data-vendor]')?.getAttribute("data-vendor"),
    ).toBe("ollama");

    await act(async () => {
      rows[0]?.click();
    });
    expect(
      container.querySelector('.providers-editor-header [data-vendor]')?.getAttribute("data-vendor"),
    ).toBe("openai");

    const advanced = container.querySelector<HTMLDetailsElement>("details.provider-advanced");
    expect(advanced).not.toBeNull();
    expect(advanced?.open).toBe(false);
    expect(advanced?.querySelector("select")).not.toBeNull();
    expect(advanced?.textContent).toContain("API Key 引用");
  });

  it("shows a non-blocking role=status warning for remote http:// Base URLs and clears it for loopback or https://", async () => {
    invokeMock.mockResolvedValue(undefined);
    const savedConfigs: ProviderConfig[] = [];
    const providers: ProviderConfig[] = [
      {
        kind: "ollama",
        id: "prov-ollama" as ProviderId,
        name: "Local Ollama",
        baseUrl: "http://localhost:11434",
        model: "qwen2.5:14b",
      },
    ];

    await act(async () => {
      root.render(
        createElement(SettingsDrawer, {
          isOpen: true,
          standalone: true,
          theme: "oxford-navy",
          providers,
          configuredKeyRefs: [],
          actions: [],
          history: [],
          onClose: () => {},
          onSaveProvider: async (config) => {
            savedConfigs.push(config);
          },
          onSaveAction: async () => {},
          onSelectHistory: () => {},
          onRefreshHistory: async () => {},
        }),
      );
    });
    await flushMicrotasks();

    const baseUrlInput = container.querySelector<HTMLInputElement>(
      'input[placeholder="http://localhost:11434"]',
    );
    expect(baseUrlInput).not.toBeNull();
    expect(container.querySelector('.drawer-url-warning[role="status"]')).toBeNull();

    await act(async () => {
      if (baseUrlInput) setNativeValue(baseUrlInput, "http://example.com/v1");
    });
    const warning = container.querySelector<HTMLElement>('.drawer-url-warning[role="status"]');
    expect(warning).not.toBeNull();
    expect(warning?.textContent).toContain("HTTP");

    // Non-blocking: saving still succeeds
    const form = container.querySelector<HTMLFormElement>(".drawer-form");
    await act(async () => {
      form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
    await flushMicrotasks();
    expect(savedConfigs).toHaveLength(1);
    expect(savedConfigs[0]?.baseUrl).toBe("http://example.com/v1");

    for (const safeUrl of [
      "http://localhost:11434",
      "http://127.0.0.1:11434",
      "http://[::1]:11434",
      "https://example.com/v1",
    ]) {
      await act(async () => {
        if (baseUrlInput) setNativeValue(baseUrlInput, safeUrl);
      });
      expect(
        container.querySelector('.drawer-url-warning[role="status"]'),
        `expected no warning for ${safeUrl}`,
      ).toBeNull();
    }
  });
});
