import { describe, expect, it } from "vitest";
import { parseGrammarCard } from "../parseCard.ts";
import { verifySurfaceFidelity } from "../surfaceFidelity.ts";
import type { ClauseGroup, SentencePart, TokenId } from "../types.ts";

const tid = (s: string) => s as TokenId;

function makeCardJson(parts: SentencePart[], sourceText: string) {
  return {
    sourceText,
    meaning: "测试句意。",
    parts,
    recombination: "测试重组。",
    caveatNote: null,
    bookRef: null,
  };
}

describe("verifySurfaceFidelity & parseGrammarCard integration", () => {
  it("reports 0% divergence on valid cards containing GapSlot elisions and typographic normalization", () => {
    const source = "The “book” — which she’d read — ﬁnally arrived…";
    const parts: SentencePart[] = [
      { kind: "token", id: tid("t1"), text: "The book", role: "subj", antecedentIndex: 1, note: "subject" },
      {
        kind: "clause",
        id: "c1" as ClauseGroup["id"],
        badge: "定语从句",
        connector: "which",
        items: [
          { kind: "sub-token", id: tid("s1"), text: "she'd", role: "subj", note: "sub" },
          { kind: "sub-token", id: tid("s2"), text: "read", role: "pred", note: "verb" },
          { kind: "gap", id: tid("g1"), index: 1, note: "elided object" },
        ],
      },
      { kind: "token", id: tid("t2"), text: "finally arrived", role: "pred", note: "predicate" },
    ];

    const card = parseGrammarCard(makeCardJson(parts, source), source);
    expect(card.kind).toBe("structured");
    if (card.kind === "structured") {
      expect(card.fidelity?.ok).toBe(true);
      expect(card.fidelity?.divergenceRatio).toBe(0);
      expect(card.fidelity?.missingTokens).toEqual([]);
      expect(card.fidelity?.extraTokens).toEqual([]);
      expect(card.fidelity?.mutatedPairs).toEqual([]);
    }
  });

  it("catches 100% of dropped, mutated, and hallucinated extra words", () => {
    const source = "The committee approved the revised budget yesterday.";
    const droppedParts: SentencePart[] = [
      { kind: "token", id: tid("t1"), text: "The committee", role: "subj", note: "s" },
      { kind: "token", id: tid("t2"), text: "approved", role: "pred", note: "v" },
      { kind: "token", id: tid("t3"), text: "the budget", role: "obj", note: "o" },
      { kind: "token", id: tid("t4"), text: "yesterday", role: "mod", note: "m" },
    ];
    const droppedReport = verifySurfaceFidelity(source, droppedParts);
    expect(droppedReport.ok).toBe(false);
    expect(droppedReport.missingTokens).toEqual(["revised"]);

    const mutatedParts: SentencePart[] = [
      { kind: "token", id: tid("t1"), text: "The committee", role: "subj", note: "s" },
      { kind: "token", id: tid("t2"), text: "rejected", role: "pred", note: "v" },
      { kind: "token", id: tid("t3"), text: "the revised budget", role: "obj", note: "o" },
      { kind: "token", id: tid("t4"), text: "yesterday", role: "mod", note: "m" },
    ];
    const mutatedReport = verifySurfaceFidelity(source, mutatedParts);
    expect(mutatedReport.ok).toBe(false);
    expect(mutatedReport.mutatedPairs).toEqual([{ expected: "approved", actual: "rejected" }]);

    const extraParts: SentencePart[] = [
      { kind: "token", id: tid("t1"), text: "The committee unanimously", role: "subj", note: "s" },
      { kind: "token", id: tid("t2"), text: "approved", role: "pred", note: "v" },
      { kind: "token", id: tid("t3"), text: "the revised budget", role: "obj", note: "o" },
      { kind: "token", id: tid("t4"), text: "yesterday", role: "mod", note: "m" },
    ];
    const extraReport = verifySurfaceFidelity(source, extraParts);
    expect(extraReport.ok).toBe(false);
    expect(extraReport.extraTokens).toEqual(["unanimously"]);
  });
});
