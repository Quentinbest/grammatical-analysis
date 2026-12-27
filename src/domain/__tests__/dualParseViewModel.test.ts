import { describe, expect, it } from "vitest";
import {
  computeParseContrast,
  computePrimaryParseHash,
  resolveActiveParse,
  summarizePrimaryParseForPrompt,
} from "../dualParseViewModel.ts";
import { parseAlternativeParseResponse, parseGrammarCard } from "../parseCard.ts";
import type { StructuredGrammarCard } from "../types.ts";

function buildPrimaryTelescopeCard(): StructuredGrammarCard {
  const parsed = parseGrammarCard(
    {
      sourceText: "I saw the man with the telescope.",
      meaning: "我用望远镜看见了那个男人。",
      sentencePattern: "S+V+O",
      ambiguityNote: "with the telescope 既可修饰 saw（方式状语），也可修饰 the man（后置定语）。",
      parts: [
        { kind: "token", id: "t1", text: "I", role: "subj", note: "主语" },
        { kind: "token", id: "t2", text: "saw", role: "pred", note: "谓语" },
        { kind: "token", id: "t3", text: "the man", role: "obj", note: "宾语" },
        { kind: "token", id: "t4", text: "with the telescope", role: "mod", note: "修饰 saw 的方式状语" },
        { kind: "punct", text: "." },
      ],
      recombination: "主语 + 谓语 + 宾语 + 方式状语。",
      caveatNote: null,
      bookRef: null,
    },
    "I saw the man with the telescope.",
  );
  if (parsed.kind !== "structured") {
    throw new Error(`Expected structured card, got fallback: ${parsed.parseError}`);
  }
  return parsed;
}

describe("dualParseViewModel", () => {
  it("projects primary and alternative parses via resolveActiveParse", () => {
    const primary = buildPrimaryTelescopeCard();
    const altOutcome = parseAlternativeParseResponse(
      {
        hasAlternative: true,
        explanation: "with the telescope 作为后置定语修饰 the man，构成复合宾语名词短语。",
        alternative: {
          label: "介词短语作定语",
          meaning: "我看见了那个拿着望远镜的男人。",
          sentencePattern: "S+V+O+C",
          parts: [
            { kind: "token", id: "at1", text: "I", role: "subj", note: "主语" },
            { kind: "token", id: "at2", text: "saw", role: "pred", note: "谓语" },
            { kind: "token", id: "at3", text: "the man", role: "obj", note: "宾语" },
            {
              kind: "clause",
              id: "ac1",
              badge: "后置定语",
              items: [
                { kind: "sub-token", id: "ast1", text: "with the telescope", role: "comp", note: "修饰 the man" },
              ],
            },
            { kind: "punct", text: "." },
          ],
          recombination: "宾语 the man 后接介词短语作定语。",
        },
      },
      primary.sourceText,
    );
    expect(altOutcome.ok).toBe(true);
    if (!altOutcome.ok || !altOutcome.result.alternative) {
      return;
    }

    const primaryProj = resolveActiveParse(primary, altOutcome.result.alternative, "primary");
    expect(primaryProj.mode).toBe("primary");
    expect(primaryProj.isAlternativeActive).toBe(false);
    expect(primaryProj.card).toBe(primary);

    const altProj = resolveActiveParse(primary, altOutcome.result.alternative, "alternative");
    expect(altProj.mode).toBe("alternative");
    expect(altProj.isAlternativeActive).toBe(true);
    expect(altProj.label).toBe("介词短语作定语");
    expect(altProj.card.meaning).toBe("我看见了那个拿着望远镜的男人。");
    expect(altProj.card.sentencePattern).toBe("S+V+O+C");
    expect(altProj.card.sourceText).toBe(primary.sourceText);

    const fallbackProj = resolveActiveParse(primary, null, "alternative");
    expect(fallbackProj.mode).toBe("primary");
    expect(fallbackProj.card).toBe(primary);
  });

  it("computes patternShift, badgeDelta, and identicalStructure echo guard", () => {
    const primary = buildPrimaryTelescopeCard();

    const distinctAlt = parseAlternativeParseResponse(
      {
        hasAlternative: true,
        explanation: "后置定语视角",
        alternative: {
          label: "介词短语作定语",
          meaning: "我看见了那个拿着望远镜的男人。",
          sentencePattern: "S+V+O+C",
          parts: [
            { kind: "token", id: "at1", text: "I", role: "subj", note: "主语" },
            { kind: "token", id: "at2", text: "saw", role: "pred", note: "谓语" },
            { kind: "token", id: "at3", text: "the man", role: "obj", note: "宾语" },
            {
              kind: "clause",
              id: "ac1",
              badge: "后置定语",
              items: [
                { kind: "sub-token", id: "ast1", text: "with the telescope", role: "comp", note: "定语" },
              ],
            },
            { kind: "punct", text: "." },
          ],
          recombination: "复合宾语结构。",
        },
      },
      primary.sourceText,
    );
    expect(distinctAlt.ok).toBe(true);
    if (distinctAlt.ok && distinctAlt.result.alternative) {
      const contrast = computeParseContrast(primary, distinctAlt.result.alternative);
      expect(contrast.patternShift).toBe("S+V+O → S+V+O+C");
      expect(contrast.badgeDelta).toBe("新增 后置定语");
      expect(contrast.identicalStructure).toBe(false);
    }

    const echoedAlt = parseAlternativeParseResponse(
      {
        hasAlternative: true,
        explanation: "重复了相同树",
        alternative: {
          label: "同构视角",
          meaning: "我用望远镜看见了那个男人。",
          sentencePattern: "S+V+O",
          parts: [
            { kind: "token", id: "x1", text: "I", role: "subj", note: "主语" },
            { kind: "token", id: "x2", text: "saw", role: "pred", note: "谓语" },
            { kind: "token", id: "x3", text: "the man", role: "obj", note: "宾语" },
            { kind: "token", id: "x4", text: "with the telescope", role: "mod", note: "状语" },
            { kind: "punct", text: "." },
          ],
          recombination: "与主解析完全一致。",
        },
      },
      primary.sourceText,
    );
    expect(echoedAlt.ok).toBe(true);
    if (echoedAlt.ok && echoedAlt.result.alternative) {
      const contrast = computeParseContrast(primary, echoedAlt.result.alternative);
      expect(contrast.patternShift).toBeNull();
      expect(contrast.badgeDelta).toBeNull();
      expect(contrast.identicalStructure).toBe(true);
    }
  });

  it("produces deterministic primary hash and prompt summary", () => {
    const primary = buildPrimaryTelescopeCard();
    const h1 = computePrimaryParseHash(primary);
    const h2 = computePrimaryParseHash(primary);
    expect(h1).toBe(h2);
    expect(h1.length).toBe(16);

    const summary = summarizePrimaryParseForPrompt(primary);
    expect(summary).toContain("pattern=S+V+O");
    expect(summary).toContain("with the telescope");
  });
});
