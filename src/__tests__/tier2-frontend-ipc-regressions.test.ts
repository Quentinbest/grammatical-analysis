// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { parseGrammarCard } from "../domain/parseCard.ts";
import { verifySurfaceFidelity } from "../domain/surfaceFidelity.ts";
import type { ActionId, ClauseGroup, CustomAction, ProviderConfig, ProviderId, SentencePart, TokenId } from "../domain/types.ts";

const { invokeMock, listenMock, channelState } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(),
  channelState: { onmessage: null as ((event: unknown) => void) | null },
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  Channel: class MockChannel {
    set onmessage(fn: ((event: unknown) => void) | null) {
      channelState.onmessage = fn;
    }
    get onmessage() {
      return channelState.onmessage;
    }
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

import { App } from "../App.tsx";
import { GeneralTab } from "../components/SettingsDrawer/GeneralTab.tsx";
import { UnifiedCard } from "../components/UnifiedCard/UnifiedCard.tsx";

const tid = (s: string) => s as TokenId;
const cid = (s: string) => s as ClauseGroup["id"];

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe("Tier 2 Frontend & IPC Adversary Repros", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    (window as unknown as { __TAURI_INTERNALS__: Record<string, unknown> }).__TAURI_INTERNALS__ = {};
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
    invokeMock.mockReset();
    listenMock.mockReset();
    listenMock.mockResolvedValue(() => {});
    channelState.onmessage = null;
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  it("BUG 1: split contractions like `that` + `'d be` trigger false-positive fidelity failures", () => {
    const source = "I don't think it is the only lab that can build what matters, and that'd be risky.";
    const parts: SentencePart[] = [
      { kind: "token", id: tid("t1"), text: "I", role: "subj", note: "s" },
      { kind: "token", id: tid("t2"), text: "don't think", role: "pred", note: "v" },
      { kind: "token", id: tid("t3"), text: "it is the only lab that can build what matters", role: "obj", note: "o" },
      { kind: "punct", text: "," },
      { kind: "connector", id: tid("cn1"), text: "and", badge: "并列连词", note: "c" },
      { kind: "token", id: tid("t4"), text: "that", role: "subj", note: "指示代词作主语" },
      { kind: "token", id: tid("t5"), text: "'d be", role: "pred", note: "虚拟系动词" },
      { kind: "token", id: tid("t6"), text: "risky", role: "comp", note: "主语补语" },
      { kind: "punct", text: "." },
    ];

    const report = verifySurfaceFidelity(source, parts);
    expect(report.ok, JSON.stringify(report)).toBe(true);
  });

  it("BUG 2: unspaced em-dash in sourceText fuses adjacent words when card uses PunctuationPart", () => {
    const source = "She’d sworn she wouldn’t go back—yet there she was, standing in the rain.";
    const parts: SentencePart[] = [
      { kind: "token", id: tid("t1"), text: "She’d sworn she wouldn’t go back", role: "subj", note: "first clause" },
      { kind: "punct", text: "—" },
      { kind: "token", id: tid("t2"), text: "yet there she was, standing in the rain", role: "pred", note: "second clause" },
      { kind: "punct", text: "." },
    ];

    const report = verifySurfaceFidelity(source, parts);
    expect(report.ok, JSON.stringify(report)).toBe(true);
  });

  it("BUG 3a: ClauseGroup.connector + matching sub-token renders duplicate word in UnifiedCard while verifySurfaceFidelity says ok=true", async () => {
    const source = "The person who called left.";
    const card = parseGrammarCard(
      {
        meaning: "打电话的那个人离开了。",
        parts: [
          { kind: "token", id: "t1", text: "The person", role: "subj", note: "s" },
          {
            kind: "clause",
            id: "c1",
            badge: "定语从句",
            connector: "who",
            items: [
              { kind: "sub-token", id: "st1", text: "who", role: "subj", note: "关系代词作主语" },
              { kind: "sub-token", id: "st2", text: "called", role: "pred", note: "谓语" },
            ],
          },
          { kind: "token", id: "t2", text: "left", role: "pred", note: "v" },
          { kind: "punct", text: "." },
        ],
        recombination: "重组。",
      },
      source,
    );

    expect(card.kind).toBe("structured");
    if (card.kind !== "structured") return;

    await act(async () => {
      root.render(createElement(UnifiedCard, { card }));
    });
    const renderedText = container.querySelector(".sent-body")?.textContent ?? "";
    expect(renderedText).toContain("who");

    // UnifiedCard rendered "who" twice ("who who called"), so fidelity MUST NOT say ok=true!
    expect(card.fidelity?.ok, `renderedText=${JSON.stringify(renderedText)}`).toBe(false);
  });

  it("BUG 3b: ClauseGroup.connector hidden by UnifiedCard when items[0] is InlineConnector causes false positive when text differs", () => {
    const source = "The book that fell.";
    const parts: SentencePart[] = [
      { kind: "token", id: tid("t1"), text: "The book", role: "subj", note: "s" },
      {
        kind: "clause",
        id: cid("c1"),
        badge: "定语从句",
        connector: "which",
        items: [
          { kind: "connector", id: tid("cn1"), text: "that", badge: "关系代词", note: "连接词" },
          { kind: "sub-token", id: tid("st1"), text: "fell", role: "pred", note: "谓语" },
        ],
      },
      { kind: "punct", text: "." },
    ];

    const report = verifySurfaceFidelity(source, parts);
    expect(report.ok, JSON.stringify(report)).toBe(true);
  });

  it("BUG 4: ASCII-only tokenizer drops accented Unicode letters so `café` -> `cafè` or `caf` passes silently", () => {
    const source = "To anyone watching from the café window, they looked like old friends rather than reluctant rivals.";
    const mutatedParts: SentencePart[] = [
      {
        kind: "token",
        id: tid("t1"),
        text: "To anyone watching from the cafè window, they looked like old friends rather than reluctant rivals",
        role: "subj",
        note: "mutated accent",
      },
      { kind: "punct", text: "." },
    ];

    const report = verifySurfaceFidelity(source, mutatedParts);
    expect(report.ok, JSON.stringify(report)).toBe(false);
  });

  it("BUG 5: GeneralTab trigger_ocr_capture silently ignores PermissionRequired outcome", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "get_app_preferences") return {};
      if (cmd === "trigger_ocr_capture") {
        return {
          kind: "permission-required",
          message: "需要在「系统设置 → 隐私与安全性 → 录屏与系统录音」中授权 Grammatical Analysis。",
        };
      }
      return undefined;
    });

    await act(async () => {
      root.render(
        createElement(GeneralTab, {
          selectionPopupEnabled: true,
          onToggleSelectionPopup: () => {},
          windowMaterial: "popover",
          lastGlassMaterial: "popover",
          mainWindowSizePreset: "dual",
          onSelectMainWindowSizePreset: () => {},
        }),
      );
    });
    await flushMicrotasks();

    const ocrBtn = Array.from(container.querySelectorAll("button")).find((b) =>
      b.textContent?.includes("截图识别"),
    );
    expect(ocrBtn).toBeDefined();

    await act(async () => {
      ocrBtn?.click();
    });
    await flushMicrotasks();

    const status = container.querySelector('[role="status"]');
    expect(status?.textContent ?? "").toContain("录屏");
  });

  it("BUG 6: exporting diagnostics with includeLastFailingSentence checked never sends lastFailingSentence from UI", async () => {
    const providers: ProviderConfig[] = [
      {
        kind: "ollama",
        id: "prov-ollama" as ProviderId,
        name: "Ollama",
        baseUrl: "http://127.0.0.1:11434",
        model: "qwen2.5:7b",
      },
    ];
    const actions: CustomAction[] = [
      {
        id: "act-english-structure" as ActionId,
        name: "English Structure Analysis",
        systemPrompt: "Analyze",
        isBuiltIn: true,
        renderMode: "unified-3layer",
        htmlTemplate: null,
        cssTemplate: null,
      },
    ];

    let capturedExportRequest: unknown = null;
    invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "list_providers") return providers;
      if (cmd === "list_actions") return actions;
      if (cmd === "list_history") return [];
      if (cmd === "list_api_key_refs") return [];
      if (cmd === "list_word_lookups") return [];
      if (cmd === "get_selected_provider_id") return "prov-ollama";
      if (cmd === "get_dictionary_status") return { kind: "missing" };
      if (cmd === "get_onboarding_readiness") {
        return {
          accessibilityTrusted: true,
          screenRecordingGranted: true,
          hasReadyProvider: true,
          dictionaryReady: true,
          ocrHotkey: "Alt+S",
          recoveryNotice: null,
        };
      }
      if (cmd === "get_app_preferences") return {};
      if (cmd === "open_settings_window") throw new Error("fallback to inline drawer");
      if (cmd === "run_analysis") throw new Error("Simulated provider 500 failure");
      if (cmd === "export_diagnostics_bundle") {
        capturedExportRequest = args?.request;
        return {
          zipPath: "/tmp/diag.zip",
          includedLogFiles: 1,
          includedFailingSentence: false,
          sizeBytes: 128,
        };
      }
      return undefined;
    });

    await act(async () => {
      root.render(createElement(App));
    });
    await flushMicrotasks();

    // Trigger an analysis that fails on "The failing sentence for diagnostics."
    const input = container.querySelector<HTMLInputElement>("input.sentence-input");
    expect(input).not.toBeNull();
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
    await act(async () => {
      setter?.call(input, "The failing sentence for diagnostics.");
      input?.dispatchEvent(new Event("input", { bubbles: true }));
    });
    const submitBtn = container.querySelector<HTMLButtonElement>('form button[type="submit"]');
    expect(submitBtn).not.toBeNull();
    await act(async () => {
      submitBtn?.click();
    });
    await flushMicrotasks();

    // Open Settings -> General tab
    const settingsBtn = Array.from(container.querySelectorAll("button")).find(
      (b) => b.textContent?.trim() === "设置",
    );
    await act(async () => {
      settingsBtn?.click();
    });
    await flushMicrotasks();

    const generalTabBtn = Array.from(container.querySelectorAll(".drawer-tabs button")).find((b) =>
      b.textContent?.includes("通用"),
    );
    await act(async () => {
      (generalTabBtn as HTMLButtonElement | null)?.click();
    });
    await flushMicrotasks();

    const diagnosticsLabel = Array.from(container.querySelectorAll("label")).find((l) =>
      l.textContent?.includes("附带最近一次失败的句子"),
    );
    const checkbox = diagnosticsLabel?.querySelector<HTMLInputElement>('input[type="checkbox"]') ?? null;
    expect(checkbox).not.toBeNull();
    await act(async () => {
      checkbox?.click();
    });

    const exportBtn = Array.from(container.querySelectorAll("button")).find((b) =>
      b.textContent?.includes("导出诊断"),
    );
    await act(async () => {
      exportBtn?.click();
    });
    await flushMicrotasks();

    expect(capturedExportRequest).toEqual({
      includeLastFailingSentence: true,
      lastFailingSentence: "The failing sentence for diagnostics.",
    });
  });
});
