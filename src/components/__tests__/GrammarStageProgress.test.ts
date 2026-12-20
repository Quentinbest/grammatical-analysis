// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { RetrievalHit } from "../../domain/types.ts";
import { GrammarStage } from "../GrammarStage.tsx";
import { GrammarStageProgress } from "../GrammarStageProgress.tsx";

const SAMPLE_HITS: readonly RetrievalHit[] = [
  { chapter: "第3章", section: "关系子句", excerpt: "who / which", score: 0.92 },
  { chapter: "第7章", section: "倒装", excerpt: "Never have I", score: 0.81 },
];

describe("GrammarStageProgress", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-01-01T00:00:00.000Z"));
    Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    vi.useRealTimers();
  });

  it("renders connecting state with 3 skeleton lines and hides raw details when empty", () => {
    act(() => {
      root.render(
        createElement(GrammarStageProgress, {
          streamedText: "",
          hits: [],
          startedAtMs: Date.now(),
        }),
      );
    });

    expect(container.querySelector(".gsp-status")?.textContent).toContain("正在等待模型响应…");
    expect(container.querySelector(".gsp-meta")?.textContent).toContain("0.0s");
    expect(container.querySelector(".gsp-meta")?.textContent).not.toContain("字符");
    expect(container.querySelectorAll(".gsp-skel")).toHaveLength(3);
    expect(container.querySelector(".stream-hits")).toBeNull();
    expect(container.querySelector(".gsp-raw-details")).toBeNull();
    expect(container.querySelector(".gsp-slow-note")).toBeNull();
  });

  it("renders streaming state with character count and collapsed raw JSON details", () => {
    const raw = '{"meaning":"测试"}';
    act(() => {
      root.render(
        createElement(GrammarStageProgress, {
          streamedText: raw,
          hits: [],
          startedAtMs: Date.now(),
        }),
      );
    });

    expect(container.querySelector(".gsp-status")?.textContent).toContain("正在接收模型输出…");
    expect(container.querySelector(".gsp-meta")?.textContent).toContain(`${raw.length} 字符`);

    const details = container.querySelector<HTMLDetailsElement>(".gsp-raw-details");
    expect(details).not.toBeNull();
    expect(details?.open).toBe(false);
    expect(details?.querySelector("summary")?.textContent).toBe("查看原始 JSON 流");
    expect(details?.querySelector("pre.stream-preview")?.textContent).toBe(raw);
  });

  it("advances elapsed timer and shows calm slow note at 10.0s", () => {
    act(() => {
      root.render(
        createElement(GrammarStageProgress, {
          streamedText: "",
          hits: [],
          startedAtMs: Date.now(),
        }),
      );
    });

    expect(container.querySelector(".gsp-meta")?.textContent).toContain("0.0s");

    act(() => {
      vi.advanceTimersByTime(1200);
    });
    expect(container.querySelector(".gsp-meta")?.textContent).toContain("1.2s");
    expect(container.querySelector(".gsp-slow-note")).toBeNull();

    act(() => {
      vi.advanceTimersByTime(8800);
    });
    expect(container.querySelector(".gsp-meta")?.textContent).toContain("10.0s");
    expect(container.querySelector(".gsp-slow-note")?.textContent).toBe(
      "耗时较长，可继续等待或点击取消",
    );
  });

  it("renders textbook hit chips when passed", () => {
    act(() => {
      root.render(
        createElement(GrammarStageProgress, {
          streamedText: "",
          hits: SAMPLE_HITS,
          startedAtMs: Date.now(),
        }),
      );
    });

    const chips = Array.from(container.querySelectorAll(".book-chip")).map((el) => el.textContent);
    expect(chips).toEqual(["第3章 · 关系子句", "第7章 · 倒装"]);
  });

  it("wires GrammarStage streaming state and resets timer when leaving and re-entering streaming", () => {
    const baseProps = {
      actions: [],
      activeAction: null,
      theme: "oxford-navy" as const,
      onAnalyzeClipboard: () => {},
      onRetry: () => {},
      onSpeak: () => {},
    };

    act(() => {
      root.render(
        createElement(GrammarStage, {
          ...baseProps,
          state: {
            kind: "streaming",
            requestId: "req-1",
            sourceText: "Hello world.",
            hits: SAMPLE_HITS,
            streamedText: "",
          },
        }),
      );
    });

    act(() => {
      vi.advanceTimersByTime(2500);
    });
    expect(container.querySelector(".gsp-meta")?.textContent).toContain("2.5s");

    act(() => {
      root.render(
        createElement(GrammarStage, {
          ...baseProps,
          state: { kind: "idle" },
        }),
      );
    });
    expect(container.querySelector(".gsp-card")).toBeNull();

    act(() => {
      root.render(
        createElement(GrammarStage, {
          ...baseProps,
          state: {
            kind: "streaming",
            requestId: "req-2",
            sourceText: "Another sentence.",
            hits: [],
            streamedText: "{",
          },
        }),
      );
    });
    expect(container.querySelector(".gsp-meta")?.textContent).toContain("0.0s");
    expect(container.querySelector(".gsp-meta")?.textContent).toContain("1 字符");
  });
});
