// @vitest-environment jsdom
import { createElement } from "react";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { parseGrammarCard } from "../../domain/parseCard.ts";
import { OnboardingBanner } from "../OnboardingBanner.tsx";
import { FidelityWarningBanner } from "../UnifiedCard/FidelityWarningBanner.tsx";

const { invokeMock, listenMock, listeners } = vi.hoisted(() => {
  const map = new Map<string, (event: { payload: unknown }) => void>();
  return {
    invokeMock: vi.fn(),
    listenMock: vi.fn((eventName: string, handler: (event: { payload: unknown }) => void) => {
      map.set(eventName, handler);
      return Promise.resolve(() => {
        map.delete(eventName);
      });
    }),
    listeners: map,
  };
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: listenMock,
}));

describe("OnboardingBanner and FidelityWarningBanner", () => {
  let container: HTMLDivElement;

  beforeEach(() => {
    (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    container = document.createElement("div");
    document.body.appendChild(container);
    invokeMock.mockReset();
    listenMock.mockClear();
    listeners.clear();
  });

  afterEach(() => {
    container.remove();
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it("renders readiness checklist when Accessibility is missing and un-dismisses on live revocation", async () => {
    invokeMock.mockResolvedValue({
      accessibilityTrusted: false,
      screenRecordingGranted: false,
      hasReadyProvider: true,
      dictionaryReady: true,
      ocrHotkey: "Alt+S",
      recoveryNotice: null,
    });

    const onOpenSettings = vi.fn();
    const root = createRoot(container);
    await act(async () => {
      root.render(createElement(OnboardingBanner, { onOpenSettings }));
      await Promise.resolve();
    });

    expect(container.textContent).toContain("辅助功能权限");
    expect(container.textContent).toContain("录屏权限（OCR）");

    // Dismiss banner
    const dismissBtn = Array.from(container.querySelectorAll("button")).find((b) =>
      b.textContent?.includes("稍后"),
    );
    await act(async () => {
      dismissBtn?.click();
    });
    expect(container.querySelector(".onboarding-banner")).toBeNull();

    // Simulate live Accessibility revocation event
    const handler = listeners.get("permissions://accessibility-changed");
    expect(handler).toBeDefined();
    await act(async () => {
      handler?.({ payload: { accessibilityTrusted: false } });
      await Promise.resolve();
    });
    expect(container.querySelector(".onboarding-banner")).not.toBeNull();

    await act(async () => {
      root.unmount();
    });
  });

  it("hides OnboardingBanner automatically when all readiness checks pass", async () => {
    invokeMock.mockResolvedValue({
      accessibilityTrusted: true,
      screenRecordingGranted: true,
      hasReadyProvider: true,
      dictionaryReady: true,
      ocrHotkey: "Alt+S",
      recoveryNotice: null,
    });

    const root = createRoot(container);
    await act(async () => {
      root.render(createElement(OnboardingBanner, { onOpenSettings: () => {} }));
      await Promise.resolve();
    });
    expect(container.querySelector(".onboarding-banner")).toBeNull();
    await act(async () => {
      root.unmount();
    });
  });

  it("renders FidelityWarningBanner on word drop and triggers onRepair on click", async () => {
    const card = parseGrammarCard(
      {
        sourceText: "The committee approved the revised budget.",
        meaning: "委员会批准了修订预算。",
        parts: [
          { kind: "token", id: "t1", text: "The committee", role: "subj", note: "s" },
          { kind: "token", id: "t2", text: "approved", role: "pred", note: "v" },
          { kind: "token", id: "t3", text: "the budget", role: "obj", note: "o" },
        ],
        recombination: "重组。",
        caveatNote: null,
        bookRef: null,
      },
      "The committee approved the revised budget.",
    );
    expect(card.kind).toBe("structured");
    if (card.kind !== "structured") return;

    const onRepair = vi.fn();
    const root = createRoot(container);
    await act(async () => {
      root.render(createElement(FidelityWarningBanner, { card, onRepair }));
    });
    expect(container.textContent).toContain("revised");
    const repairBtn = container.querySelector("button");
    await act(async () => {
      repairBtn?.click();
    });
    expect(onRepair).toHaveBeenCalledTimes(1);

    await act(async () => {
      root.unmount();
    });
  });
});
