// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { parseGrammarCard } from "../../domain/parseCard.ts";
import type {
  AlternativeParseStreamEvent,
  ProviderId,
  StructuredGrammarCard,
} from "../../domain/types.ts";
import {
  type AlternativeParseTransport,
  type UseAlternativeParseResult,
  useAlternativeParse,
} from "../useAlternativeParse.ts";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

function makeCard(sourceText: string, ambiguityNote: string | null = "PP attachment"): StructuredGrammarCard {
  const parsed = parseGrammarCard(
    {
      sourceText,
      meaning: "测试句意。",
      sentencePattern: "S+V+O",
      ambiguityNote,
      parts: [
        { kind: "token", id: "t1", text: sourceText.replace(/\.$/, ""), role: "subj", note: "主语" },
        { kind: "punct", text: "." },
      ],
      recombination: "主干。",
      caveatNote: null,
      bookRef: null,
    },
    sourceText,
  );
  if (parsed.kind !== "structured") {
    throw new Error("expected structured card");
  }
  return parsed;
}

const VALID_ALT_JSON = JSON.stringify({
  hasAlternative: true,
  explanation: "介词短语可作定语修饰名词。",
  alternative: {
    label: "后置定语",
    meaning: "我看见了拿望远镜的人。",
    sentencePattern: "S+V+O",
    parts: [
      { kind: "token", id: "at1", text: "I saw the man with the telescope", role: "subj", note: "主语" },
      { kind: "punct", text: "." },
    ],
    recombination: "定语修饰宾语。",
  },
});

describe("useAlternativeParse", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("auto-loads cached alternative parse on card mount", async () => {
    const card = makeCard("I saw the man with the telescope.");
    const transport: AlternativeParseTransport = {
      getCached: vi.fn().mockResolvedValue({ rawJson: VALID_ALT_JSON }),
      runAlternativeParse: vi.fn().mockResolvedValue(undefined),
      cancelAlternativeParse: vi.fn().mockResolvedValue(undefined),
    };

    let latest: UseAlternativeParseResult | null = null;
    function Harness() {
      latest = useAlternativeParse(card, {
        providerId: "prov-openai" as ProviderId,
        transport,
      });
      return null;
    }

    await act(async () => {
      root.render(createElement(Harness));
      await Promise.resolve();
    });

    expect(transport.getCached).toHaveBeenCalledTimes(1);
    expect(latest!.state.kind).toBe("ready");
    if (latest!.state.kind === "ready") {
      expect(latest!.state.cached).toBe(true);
      expect(latest!.state.result.hasAlternative).toBe(true);
      expect(latest!.state.result.alternative?.label).toBe("后置定语");
    }
  });

  it("uses module-level monotonic request IDs across remounts and ignores stale card events", async () => {
    const card1 = makeCard("I saw the man with the telescope.");
    const card2 = makeCard("Visiting relatives can be annoying.");
    const seenRequestIds: string[] = [];
    let emitCard1Event: ((ev: AlternativeParseStreamEvent) => void) | null = null;

    const transport: AlternativeParseTransport = {
      getCached: vi.fn().mockResolvedValue(null),
      runAlternativeParse: vi.fn(async (params, onEvent) => {
        seenRequestIds.push(params.requestId);
        if (params.sourceText === card1.sourceText) {
          emitCard1Event = onEvent;
          await new Promise<void>(() => {});
        } else {
          onEvent({
            kind: "completed",
            rawJson: JSON.stringify({
              hasAlternative: false,
              explanation: "无真正歧义。",
              alternative: null,
            }),
            latencyMs: 55,
            cached: false,
          });
        }
      }),
      cancelAlternativeParse: vi.fn().mockResolvedValue(undefined),
    };

    let latest: UseAlternativeParseResult | null = null;
    function Harness({ activeCard }: { readonly activeCard: StructuredGrammarCard }) {
      latest = useAlternativeParse(activeCard, { transport });
      return null;
    }

    await act(async () => {
      root.render(createElement(Harness, { activeCard: card1 }));
      await Promise.resolve();
    });

    act(() => {
      void latest!.generate();
    });
    expect(latest!.state.kind).toBe("loading");

    // Switch to card2 while card1 is still in flight -> cancels card1 and resets state
    await act(async () => {
      root.render(createElement(Harness, { activeCard: card2 }));
      await Promise.resolve();
    });
    expect(transport.cancelAlternativeParse).toHaveBeenCalledWith(seenRequestIds[0]);
    expect(latest!.state.kind).toBe("idle");

    // Late event arriving for card1 must be ignored
    act(() => {
      emitCard1Event?.({
        kind: "completed",
        rawJson: VALID_ALT_JSON,
        latencyMs: 99,
        cached: false,
      });
    });
    expect(latest!.state.kind).toBe("idle");

    // Remount fresh instance and generate -> requestId must strictly increase
    act(() => {
      root.unmount();
    });
    root = createRoot(container);
    await act(async () => {
      root.render(createElement(Harness, { activeCard: card2 }));
      await Promise.resolve();
    });
    await act(async () => {
      await latest!.generate();
    });

    expect(seenRequestIds.length).toBe(2);
    expect(seenRequestIds[0]).toMatch(/^alt-parse-\d+$/);
    expect(seenRequestIds[1]).toMatch(/^alt-parse-\d+$/);
    const seq1 = Number(seenRequestIds[0]!.replace("alt-parse-", ""));
    const seq2 = Number(seenRequestIds[1]!.replace("alt-parse-", ""));
    expect(seq2).toBeGreaterThan(seq1);
    expect(latest!.state.kind).toBe("ready");
    if (latest!.state.kind === "ready") {
      expect(latest!.state.result.hasAlternative).toBe(false);
    }
  });
});
