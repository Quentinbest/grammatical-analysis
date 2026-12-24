import { describe, expect, it } from "vitest";
import { GOLDEN_100_SENTENCES } from "../../../scripts/eval-structured-outputs.mjs";
import { parseGrammarCard } from "../parseCard.ts";
import type { ClauseGroup, SentencePart, TokenId } from "../types.ts";

const tid = (s: string) => s as TokenId;

function buildStructuredCardForSentence(sentence: string, dropLastWord = false, mutateFirstWord = false) {
  const words = sentence.split(/\s+/).filter(Boolean);
  const adjusted = dropLastWord && words.length > 1 ? words.slice(0, -1) : [...words];
  if (mutateFirstWord && adjusted.length > 0) {
    adjusted[0] = `${adjusted[0]}Hallucinated`;
  }
  const splitIdx = Math.max(1, Math.floor(adjusted.length / 2));
  const headText = adjusted.slice(0, splitIdx).join(" ");
  const tailText = adjusted.slice(splitIdx).join(" ");

  const parts: SentencePart[] = [
    {
      kind: "token",
      id: tid("t1"),
      text: headText,
      role: "subj",
      antecedentIndex: 1,
      note: "head",
    },
  ];
  if (tailText.length > 0) {
    parts.push({
      kind: "clause",
      id: "c1" as ClauseGroup["id"],
      badge: "从句",
      items: [
        { kind: "sub-token", id: tid("s1"), text: tailText, role: "pred", note: "tail" },
        { kind: "gap", id: tid("g1"), index: 1, note: "elided trace" },
      ],
    });
  }

  return {
    sourceText: sentence,
    meaning: "测试译文。",
    parts,
    recombination: "测试重组。",
    caveatNote: null,
    bookRef: null,
  };
}

describe("100-sentence golden set through real parseGrammarCard and verifySurfaceFidelity", () => {
  it("achieves 100% exact fidelity with GapSlot elisions and 100% catch rate on dropped/mutated words", () => {
    expect(GOLDEN_100_SENTENCES).toHaveLength(100);

    for (const sentence of GOLDEN_100_SENTENCES) {
      const exactCard = parseGrammarCard(buildStructuredCardForSentence(sentence), sentence);
      expect(exactCard.kind).toBe("structured");
      if (exactCard.kind === "structured") {
        expect(exactCard.fidelity?.ok, `false positive on: ${sentence}`).toBe(true);
        expect(exactCard.fidelity?.divergenceRatio).toBe(0);
      }

      const droppedCard = parseGrammarCard(
        buildStructuredCardForSentence(sentence, true, false),
        sentence,
      );
      expect(droppedCard.kind).toBe("structured");
      if (droppedCard.kind === "structured") {
        expect(droppedCard.fidelity?.ok, `missed drop on: ${sentence}`).toBe(false);
      }

      const mutatedCard = parseGrammarCard(
        buildStructuredCardForSentence(sentence, false, true),
        sentence,
      );
      expect(mutatedCard.kind).toBe("structured");
      if (mutatedCard.kind === "structured") {
        expect(mutatedCard.fidelity?.ok, `missed mutation on: ${sentence}`).toBe(false);
      }
    }
  });
});
