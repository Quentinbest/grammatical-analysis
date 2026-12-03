import { describe, expect, it } from "vitest";
import {
  IDLE_CONSTITUENT_FOCUS,
  areAllClausesFolded,
  createEmptyFoldState,
  deriveSentencePatternSummary,
  findTokenNote,
  hasFoldableClauses,
  hasGapSlots,
  hasLineBreakTargets,
  hasOmittedHints,
  hoverConstituent,
  isConstituentLocked,
  isTokenVisible,
  leaveConstituent,
  pruneConstituentFocus,
  resolveActiveConstituentId,
  setAllClausesFolded,
  shouldDrawGapArc,
  toggleClauseFold,
  toggleLockConstituent,
} from "../../domain/cardViewModel.ts";
import { parseGrammarCard } from "../../domain/parseCard.ts";
import {
  COMPLEX_34_WORD_CARD,
  SIMPLE_CARD,
  SINGLE_GAP_CARD,
  toClauseId,
  toTokenId,
} from "./fixtures.ts";

describe("cardViewModel", () => {
  it("detects foldable clauses, gap slots, and omitted hints accurately", () => {
    expect(hasFoldableClauses(SIMPLE_CARD)).toBe(false);
    expect(hasGapSlots(SIMPLE_CARD)).toBe(false);
    expect(hasOmittedHints(SIMPLE_CARD)).toBe(false);

    expect(hasFoldableClauses(SINGLE_GAP_CARD)).toBe(true);
    expect(hasGapSlots(SINGLE_GAP_CARD)).toBe(true);
    expect(hasOmittedHints(SINGLE_GAP_CARD)).toBe(true);

    expect(hasFoldableClauses(COMPLEX_34_WORD_CARD)).toBe(true);
    expect(hasGapSlots(COMPLEX_34_WORD_CARD)).toBe(true);
    expect(hasOmittedHints(COMPLEX_34_WORD_CARD)).toBe(true);
  });

  it("toggles individual clauses and checks all-folded state immutably", () => {
    const empty = createEmptyFoldState();
    expect(areAllClausesFolded(SIMPLE_CARD, empty)).toBe(false);
    expect(areAllClausesFolded(COMPLEX_34_WORD_CARD, empty)).toBe(false);

    const c1 = toClauseId("c1");
    const c2 = toClauseId("c2");

    const foldC1 = toggleClauseFold(empty, c1);
    expect(empty.size).toBe(0);
    expect(foldC1.has(c1)).toBe(true);
    expect(areAllClausesFolded(COMPLEX_34_WORD_CARD, foldC1)).toBe(false);

    const foldAll = setAllClausesFolded(COMPLEX_34_WORD_CARD, true);
    expect(areAllClausesFolded(COMPLEX_34_WORD_CARD, foldAll)).toBe(true);
    expect(foldAll.size).toBe(3);

    const unfoldC2 = toggleClauseFold(foldAll, c2);
    expect(unfoldC2.has(c2)).toBe(false);
    expect(areAllClausesFolded(COMPLEX_34_WORD_CARD, unfoldC2)).toBe(false);

    const unfoldAll = setAllClausesFolded(COMPLEX_34_WORD_CARD, false);
    expect(unfoldAll.size).toBe(0);
    expect(areAllClausesFolded(COMPLEX_34_WORD_CARD, unfoldAll)).toBe(false);
  });

  it("draws gap arcs on same line by default and cross-line only when selected", () => {
    expect(shouldDrawGapArc(true, false)).toBe(true);
    expect(shouldDrawGapArc(true, true)).toBe(true);
    expect(shouldDrawGapArc(false, false)).toBe(false);
    expect(shouldDrawGapArc(false, true)).toBe(true);
  });

  it("finds notes for main tokens, sub-tokens, gap slots, and inline connectors", () => {
    expect(findTokenNote(COMPLEX_34_WORD_CARD, null)).toBeNull();

    expect(findTokenNote(COMPLEX_34_WORD_CARD, toTokenId("t5"))).toEqual({
      title: "the novel",
      note: "全句主语，先行词 1。",
      role: "subj",
    });
    expect(findTokenNote(COMPLEX_34_WORD_CARD, toTokenId("t6"))).toEqual({
      title: "Elena",
      note: "子句主语。",
      role: "subj",
    });
    expect(findTokenNote(COMPLEX_34_WORD_CARD, toTokenId("g1"))).toEqual({
      title: "空位 □1",
      note: "省略关系代词指代 the novel。",
      role: "gap",
    });
    expect(findTokenNote(COMPLEX_34_WORD_CARD, toTokenId("t1"))).toEqual({
      title: "Although",
      note: "引出省略主语和 be 动词的让步分句。",
      role: "conn",
    });
    expect(findTokenNote(COMPLEX_34_WORD_CARD, toTokenId("missing"))).toBeNull();
  });

  it("checks token visibility across folded clauses and gap layer toggle", () => {
    const empty = createEmptyFoldState();
    const foldC1 = toggleClauseFold(empty, toClauseId("c1"));

    expect(isTokenVisible(SINGLE_GAP_CARD, toTokenId("t1"), foldC1, false)).toBe(true);

    expect(isTokenVisible(SINGLE_GAP_CARD, toTokenId("t2"), empty, true)).toBe(true);
    expect(isTokenVisible(SINGLE_GAP_CARD, toTokenId("t2"), foldC1, true)).toBe(false);

    expect(isTokenVisible(SINGLE_GAP_CARD, toTokenId("g1"), empty, true)).toBe(true);
    expect(isTokenVisible(SINGLE_GAP_CARD, toTokenId("g1"), empty, false)).toBe(false);
    expect(isTokenVisible(SINGLE_GAP_CARD, toTokenId("g1"), foldC1, true)).toBe(false);
  });

  it("recurses across nested ClauseGroup items and top-level InlineConnector parts", () => {
    const parsed = parseGrammarCard(
      {
        meaning: "我不认为它是唯一能做到这一点的实验室，而且那样做很冒险。",
        parts: [
          { kind: "token", id: "t1", text: "I", role: "subj", note: "主语。" },
          { kind: "token", id: "t2", text: "don't think", role: "pred", note: "谓语。" },
          {
            kind: "clause",
            id: "c-outer",
            badge: "宾语从句",
            items: [
              { kind: "sub-token", id: "st1", text: "it", role: "subj", note: "从句主语。" },
              { kind: "sub-token", id: "st2", text: "is", role: "pred", note: "系动词。" },
              {
                kind: "sub-token",
                id: "st3",
                text: "the only lab",
                role: "comp",
                antecedentIndex: 1,
                note: "补语。",
              },
              {
                kind: "clause",
                id: "c-inner",
                badge: "定语从句",
                omittedHint: "(that)",
                items: [
                  { kind: "sub-token", id: "st-inner", text: "we", role: "subj", note: "内层主语说明。" },
                  { kind: "sub-token", id: "st-pred", text: "trust", role: "pred", note: "内层谓语。" },
                  { kind: "gap", id: "g-inner", index: 1, note: "内层空位说明。" },
                ],
              },
            ],
          },
          { kind: "punct", text: "," },
          { kind: "connector", id: "cn-top", text: "and", badge: "并列连词", note: "并列连接说明。" },
          { kind: "token", id: "t3", text: "that", role: "subj", note: "并列主语。" },
          { kind: "token", id: "t4", text: "matters", role: "pred", note: "并列谓语。" },
          { kind: "punct", text: "." },
        ],
        recombination: "嵌套从句与并列连词测试。",
      },
      "I don't think it is the only lab we trust, and that matters.",
    );

    expect(parsed.kind).toBe("structured");
    if (parsed.kind !== "structured") {
      return;
    }

    expect(hasLineBreakTargets(SIMPLE_CARD)).toBe(false);
    expect(hasLineBreakTargets(parsed)).toBe(true);
    expect(hasGapSlots(parsed)).toBe(true);
    expect(hasOmittedHints(parsed)).toBe(true);

    const foldAll = setAllClausesFolded(parsed, true);
    expect(foldAll.has(toClauseId("c-outer"))).toBe(true);
    expect(foldAll.has(toClauseId("c-inner"))).toBe(true);
    expect(areAllClausesFolded(parsed, foldAll)).toBe(true);

    const foldOuterOnly = toggleClauseFold(createEmptyFoldState(), toClauseId("c-outer"));
    expect(areAllClausesFolded(parsed, foldOuterOnly)).toBe(true);
    expect(isTokenVisible(parsed, toTokenId("st-inner"), foldOuterOnly, true)).toBe(false);
    expect(isTokenVisible(parsed, toTokenId("g-inner"), foldOuterOnly, true)).toBe(false);
    expect(isTokenVisible(parsed, toTokenId("cn-top"), foldOuterOnly, true)).toBe(true);

    expect(findTokenNote(parsed, toTokenId("st-inner"))).toEqual({
      title: "we",
      note: "内层主语说明。",
      role: "subj",
    });
    expect(findTokenNote(parsed, toTokenId("g-inner"))).toEqual({
      title: "空位 □1",
      note: "内层空位说明。",
      role: "gap",
    });
    expect(findTokenNote(parsed, toTokenId("cn-top"))).toEqual({
      title: "and",
      note: "并列连接说明。",
      role: "conn",
    });
  });

  it("derives sentence pattern summary for simple, complex, nested, explicit, and all 5 textbook patterns", () => {
    const simpleSummary = deriveSentencePatternSummary(SIMPLE_CARD);
    expect(simpleSummary).toEqual({
      sentenceKind: "simple",
      mainPattern: "S+V+O",
      mainSkeleton: "The students · finished · the assignment",
      clauses: [],
    });

    const singleGapSummary = deriveSentencePatternSummary(SINGLE_GAP_CARD);
    expect(singleGapSummary).toEqual({
      sentenceKind: "complex",
      mainPattern: "S+V+O",
      mainSkeleton: "The book · won · a prize",
      clauses: [
        {
          clauseId: toClauseId("c1"),
          badge: "关系子句",
          pattern: "S+V+O",
          skeleton: "Maya · recommended · □1",
          depth: 1,
        },
      ],
    });

    const makeCard = (
      parts: ReadonlyArray<Record<string, unknown>>,
      sentencePattern?: string,
    ) => {
      const parsed = parseGrammarCard(
        {
          meaning: "测试句型。",
          ...(sentencePattern ? { sentencePattern } : {}),
          parts,
          recombination: "测试。",
        },
        "Test.",
      );
      if (parsed.kind !== "structured") {
        throw new Error(`Expected structured card, got fallback: ${parsed.parseError}`);
      }
      return parsed;
    };

    const svCard = makeCard([
      { kind: "token", id: "t1", text: "Birds", role: "subj", note: "s" },
      { kind: "token", id: "t2", text: "fly", role: "pred", note: "v" },
      { kind: "token", id: "t3", text: "south", role: "mod", note: "m" },
    ]);
    expect(deriveSentencePatternSummary(svCard).mainPattern).toBe("S+V");

    const svcCard = makeCard([
      { kind: "token", id: "t1", text: "She", role: "subj", note: "s" },
      { kind: "token", id: "t2", text: "became", role: "pred", note: "v" },
      { kind: "token", id: "t3", text: "a doctor", role: "comp", note: "c" },
    ]);
    expect(deriveSentencePatternSummary(svcCard).mainPattern).toBe("S+V+C");

    const svooCard = makeCard([
      { kind: "token", id: "t1", text: "She", role: "subj", note: "s" },
      { kind: "token", id: "t2", text: "gave", role: "pred", note: "v" },
      { kind: "token", id: "t3", text: "him", role: "obj", note: "o1" },
      { kind: "token", id: "t4", text: "a book", role: "obj", note: "o2" },
    ]);
    expect(deriveSentencePatternSummary(svooCard).mainPattern).toBe("S+V+O+O");

    const svocCard = makeCard([
      { kind: "token", id: "t1", text: "They", role: "subj", note: "s" },
      { kind: "token", id: "t2", text: "elected", role: "pred", note: "v" },
      { kind: "token", id: "t3", text: "her", role: "obj", note: "o" },
      { kind: "token", id: "t4", text: "captain", role: "comp", note: "c" },
    ]);
    expect(deriveSentencePatternSummary(svocCard).mainPattern).toBe("S+V+O+C");

    const explicitNestedCard = makeCard(
      [
        { kind: "token", id: "t1", text: "I", role: "subj", note: "s" },
        { kind: "token", id: "t2", text: "think", role: "pred", note: "v" },
        {
          kind: "clause",
          id: "c1",
          badge: "宾语从句",
          pattern: "S+V+C",
          items: [
            { kind: "sub-token", id: "st1", text: "it", role: "subj", note: "s" },
            { kind: "sub-token", id: "st2", text: "is", role: "pred", note: "v" },
            { kind: "sub-token", id: "st3", text: "clear", role: "comp", note: "c" },
            {
              kind: "clause",
              id: "c2",
              badge: "定语从句",
              pattern: "S+V+O",
              items: [
                { kind: "sub-token", id: "st4", text: "we", role: "subj", note: "s" },
                { kind: "sub-token", id: "st5", text: "need", role: "pred", note: "v" },
                { kind: "sub-token", id: "st6", text: "help", role: "obj", note: "o" },
              ],
            },
          ],
        },
      ],
      "S+V+O",
    );

    expect(deriveSentencePatternSummary(explicitNestedCard)).toEqual({
      sentenceKind: "complex",
      mainPattern: "S+V+O",
      mainSkeleton: "I · think",
      clauses: [
        {
          clauseId: toClauseId("c1"),
          badge: "宾语从句",
          pattern: "S+V+C",
          skeleton: "it · is · clear",
          depth: 1,
        },
        {
          clauseId: toClauseId("c2"),
          badge: "定语从句",
          pattern: "S+V+O",
          skeleton: "we · need · help",
          depth: 2,
        },
      ],
    });
  });

  it("handles coordinate connectors, ditransitive gap clauses, and object/noun clauses in fallback derivation", () => {
    const makeCard = (parts: ReadonlyArray<Record<string, unknown>>) => {
      const parsed = parseGrammarCard(
        {
          meaning: "回退推导回归测试。",
          parts,
          recombination: "测试。",
        },
        "Test.",
      );
      if (parsed.kind !== "structured") {
        throw new Error(`Expected structured card, got fallback: ${parsed.parseError}`);
      }
      return parsed;
    };

    const compoundSvo = makeCard([
      { kind: "token", id: "t1", text: "I", role: "subj", note: "s" },
      { kind: "token", id: "t2", text: "read", role: "pred", note: "v" },
      { kind: "token", id: "t3", text: "the book", role: "obj", note: "o" },
      { kind: "connector", id: "cn1", text: "and", badge: "并列连词", note: "c" },
      { kind: "token", id: "t4", text: "she", role: "subj", note: "s" },
      { kind: "token", id: "t5", text: "wrote", role: "pred", note: "v" },
      { kind: "token", id: "t6", text: "a review", role: "obj", note: "o" },
    ]);
    expect(deriveSentencePatternSummary(compoundSvo).mainPattern).toBe("S+V+O");

    const compoundSvoSvc = makeCard([
      { kind: "token", id: "t1", text: "He", role: "subj", note: "s" },
      { kind: "token", id: "t2", text: "bought", role: "pred", note: "v" },
      { kind: "token", id: "t3", text: "a book", role: "obj", note: "o" },
      { kind: "connector", id: "cn1", text: "and", badge: "并列连词", note: "c" },
      { kind: "token", id: "t4", text: "became", role: "pred", note: "v" },
      { kind: "token", id: "t5", text: "famous", role: "comp", note: "c" },
    ]);
    expect(deriveSentencePatternSummary(compoundSvoSvc).mainPattern).toBe("S+V+O");

    const ditransitiveGap = makeCard([
      { kind: "token", id: "t1", text: "The book", role: "subj", antecedentIndex: 1, note: "s" },
      {
        kind: "clause",
        id: "c1",
        badge: "关系子句",
        items: [
          { kind: "sub-token", id: "st1", text: "Maya", role: "subj", note: "s" },
          { kind: "sub-token", id: "st2", text: "gave", role: "pred", note: "v" },
          { kind: "sub-token", id: "st3", text: "him", role: "obj", note: "o1" },
          { kind: "gap", id: "g1", index: 1, note: "o2" },
        ],
      },
      { kind: "token", id: "t2", text: "vanished", role: "pred", note: "v" },
    ]);
    expect(deriveSentencePatternSummary(ditransitiveGap).clauses[0]?.pattern).toBe("S+V+O+O");

    const nounObjectClause = makeCard([
      { kind: "token", id: "t1", text: "The committee", role: "subj", note: "s" },
      { kind: "token", id: "t2", text: "announced", role: "pred", note: "v" },
      {
        kind: "clause",
        id: "c1",
        badge: "名词子句",
        items: [
          { kind: "sub-token", id: "st1", text: "he", role: "subj", note: "s" },
          { kind: "sub-token", id: "st2", text: "knew", role: "pred", note: "v" },
          {
            kind: "clause",
            id: "c2",
            badge: "宾语从句",
            items: [
              { kind: "sub-token", id: "st3", text: "she", role: "subj", note: "s" },
              { kind: "sub-token", id: "st4", text: "left", role: "pred", note: "v" },
            ],
          },
        ],
      },
    ]);
    const nounSummary = deriveSentencePatternSummary(nounObjectClause);
    expect(nounSummary.mainPattern).toBe("S+V+O");
    expect(nounSummary.clauses[0]?.pattern).toBe("S+V+O");

    const ditransitiveObjectClause = makeCard([
      { kind: "token", id: "t1", text: "She", role: "subj", note: "s" },
      { kind: "token", id: "t2", text: "told", role: "pred", note: "v" },
      { kind: "token", id: "t3", text: "me", role: "obj", note: "o1" },
      {
        kind: "clause",
        id: "c1",
        badge: "宾语从句",
        items: [
          { kind: "sub-token", id: "st1", text: "she", role: "subj", note: "s" },
          { kind: "sub-token", id: "st2", text: "was", role: "pred", note: "v" },
          { kind: "sub-token", id: "st3", text: "tired", role: "comp", note: "c" },
        ],
      },
    ]);
    expect(deriveSentencePatternSummary(ditransitiveObjectClause).mainPattern).toBe("S+V+O+O");
  });

  it("transitions ConstituentFocusState cleanly across hover preview, click lock, hover suppression, and visibility pruning", () => {
    const t1 = toTokenId("t1");
    const t2 = toTokenId("t2");

    expect(resolveActiveConstituentId(IDLE_CONSTITUENT_FOCUS)).toBeNull();
    expect(isConstituentLocked(IDLE_CONSTITUENT_FOCUS)).toBe(false);

    const hoveredT1 = hoverConstituent(IDLE_CONSTITUENT_FOCUS, t1);
    expect(resolveActiveConstituentId(hoveredT1)).toBe(t1);
    expect(isConstituentLocked(hoveredT1)).toBe(false);

    const leftT1 = leaveConstituent(hoveredT1, t1);
    expect(resolveActiveConstituentId(leftT1)).toBeNull();

    const lockedT1 = toggleLockConstituent(hoveredT1, t1);
    expect(resolveActiveConstituentId(lockedT1)).toBe(t1);
    expect(isConstituentLocked(lockedT1)).toBe(true);

    const lockedAfterLeave = leaveConstituent(lockedT1, t1);
    expect(resolveActiveConstituentId(lockedAfterLeave)).toBe(t1);
    expect(isConstituentLocked(lockedAfterLeave)).toBe(true);

    const previewT2WhileLockedT1 = hoverConstituent(lockedAfterLeave, t2);
    expect(resolveActiveConstituentId(previewT2WhileLockedT1)).toBe(t2);
    expect(isConstituentLocked(previewT2WhileLockedT1)).toBe(false);

    const returnToLockedT1 = leaveConstituent(previewT2WhileLockedT1, t2);
    expect(resolveActiveConstituentId(returnToLockedT1)).toBe(t1);
    expect(isConstituentLocked(returnToLockedT1)).toBe(true);

    const unlockedT1 = toggleLockConstituent(lockedT1, t1);
    expect(resolveActiveConstituentId(unlockedT1)).toBeNull();
    expect(isConstituentLocked(unlockedT1)).toBe(false);
    expect(unlockedT1.suppressedHoverId).toBe(t1);

    const suppressedHover = hoverConstituent(unlockedT1, t1);
    expect(resolveActiveConstituentId(suppressedHover)).toBeNull();

    const hoverOtherClearsSuppression = hoverConstituent(unlockedT1, t2);
    expect(resolveActiveConstituentId(hoverOtherClearsSuppression)).toBe(t2);
    expect(hoverOtherClearsSuppression.suppressedHoverId).toBeNull();

    const clearedAfterLeave = leaveConstituent(unlockedT1, t1);
    expect(clearedAfterLeave.suppressedHoverId).toBeNull();
    expect(resolveActiveConstituentId(hoverConstituent(clearedAfterLeave, t1))).toBe(t1);

    const prunedHidden = pruneConstituentFocus(previewT2WhileLockedT1, (id) => id === t1);
    expect(prunedHidden.lockedId).toBe(t1);
    expect(prunedHidden.hoveredId).toBeNull();
    expect(resolveActiveConstituentId(prunedHidden)).toBe(t1);

    const prunedAll = pruneConstituentFocus(previewT2WhileLockedT1, () => false);
    expect(prunedAll).toEqual(IDLE_CONSTITUENT_FOCUS);

    const switchedLockWithoutLeave = toggleLockConstituent(hoveredT1, t2);
    expect(switchedLockWithoutLeave).toEqual({
      lockedId: t2,
      hoveredId: null,
      suppressedHoverId: null,
    });
    expect(resolveActiveConstituentId(switchedLockWithoutLeave)).toBe(t2);
    expect(isConstituentLocked(switchedLockWithoutLeave)).toBe(true);
  });
});
