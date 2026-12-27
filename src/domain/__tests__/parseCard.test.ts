import { describe, expect, it } from "vitest";
import { MAX_CLAUSE_DEPTH, parseAlternativeParseResponse, parseGrammarCard } from "../parseCard.ts";

export const GOLDEN_SENTENCES = {
  relativeClauseSingleGap: {
    sourceText: "The book Maya recommended won a prize.",
    payload: {
      meaning: "玛雅推荐的那本书获得了奖项。",
      parts: [
        {
          kind: "token",
          id: "t1",
          text: "The book",
          role: "subj",
          antecedentIndex: 1,
          note: "主句主语，同时作为关系子句的先行词。",
        },
        {
          kind: "clause",
          id: "c1",
          badge: "关系子句",
          omittedHint: "(that)",
          items: [
            { kind: "sub-token", id: "t2", text: "Maya", role: "subj", note: "子句主语。" },
            { kind: "sub-token", id: "t3", text: "recommended", role: "pred", note: "子句谓语动词。" },
            { kind: "gap", id: "g1", index: 1, note: "省略的关系代词 that 在此处作宾语。" },
          ],
        },
        { kind: "token", id: "t4", text: "won", role: "pred", note: "主句谓语动词。" },
        { kind: "token", id: "t5", text: "a prize", role: "obj", note: "主句宾语。" },
        { kind: "punct", text: "." },
      ],
      recombination: "主干是 The book won a prize，中间的关系子句 Maya recommended 修饰 The book。",
      caveatNote: null,
      bookRef: { chapter: "ch19", section: "关系子句", passageId: "ch19-p04" },
    },
  },
  dualGap: {
    sourceText: "Those apples the farmer picked this morning taste much sweeter than the ones we bought yesterday.",
    payload: {
      meaning: "农夫今天早上摘的那些苹果比我们昨天买的甜得多。",
      parts: [
        {
          kind: "token",
          id: "t1",
          text: "Those apples",
          role: "subj",
          antecedentIndex: 1,
          note: "主句主语，先行词 1。",
        },
        {
          kind: "clause",
          id: "c1",
          badge: "关系子句",
          omittedHint: "(that)",
          items: [
            { kind: "sub-token", id: "t2", text: "the farmer", role: "subj", note: "子句主语。" },
            { kind: "sub-token", id: "t3", text: "picked", role: "pred", note: "子句谓语。" },
            { kind: "gap", id: "g1", index: 1, note: "对应先行词 Those apples。" },
            { kind: "sub-token", id: "t4", text: "this morning", role: "mod", note: "时间状语。" },
          ],
        },
        { kind: "token", id: "t5", text: "taste", role: "pred", note: "连缀动词。" },
        { kind: "token", id: "t6", text: "much sweeter", role: "obj", subLabel: "补语", note: "主语补语。" },
        {
          kind: "clause",
          id: "c2",
          badge: "比较状语",
          connector: "than",
          items: [
            { kind: "connector", id: "t7", text: "than", badge: "比较连接词", note: "引出比较对象。" },
            {
              kind: "sub-token",
              id: "t8",
              text: "the ones",
              role: "subj",
              antecedentIndex: 2,
              note: "替代 apples，先行词 2。",
            },
            { kind: "sub-token", id: "t9", text: "we", role: "subj", note: "定语子句主语。" },
            { kind: "sub-token", id: "t10", text: "bought", role: "pred", note: "定语子句谓语。" },
            { kind: "gap", id: "g2", index: 2, note: "对应先行词 the ones。" },
            { kind: "sub-token", id: "t11", text: "yesterday", role: "mod", note: "时间状语。" },
          ],
        },
        { kind: "punct", text: "." },
      ],
      recombination: "主干是 Those apples taste much sweeter，两个省略 that 的关系子句分别限定两边比较的苹果。",
      caveatNote: "两个关系代词均因作宾语而省略。",
      bookRef: { chapter: "ch19", section: "关系代词省略" },
    },
  },
  multiClause: {
    sourceText: "The committee announced that the policy, which had sparked debate for months, would take effect immediately.",
    payload: {
      meaning: "委员会宣布，那项引发了数月争论的政策将立即生效。",
      parts: [
        { kind: "token", id: "t1", text: "The committee", role: "subj", note: "主句主语。" },
        { kind: "token", id: "t2", text: "announced", role: "pred", note: "主句谓语。" },
        {
          kind: "clause",
          id: "c1",
          badge: "名词子句",
          connector: "that",
          items: [
            { kind: "connector", id: "t3", text: "that", badge: "连接词", note: "引出宾语从句。" },
            {
              kind: "sub-token",
              id: "t4",
              text: "the policy",
              role: "subj",
              antecedentIndex: 1,
              note: "宾语从句主语。",
            },
            { kind: "gap", id: "g1", index: 1, note: "非限定关系子句修饰 the policy。" },
            { kind: "sub-token", id: "t5", text: "would take effect", role: "pred", note: "宾语从句谓语。" },
            { kind: "sub-token", id: "t6", text: "immediately", role: "mod", note: "方式状语。" },
          ],
        },
        { kind: "punct", text: "." },
      ],
      recombination: "主句 The committee announced 后接 that 名词子句，内部嵌入修饰 the policy 的非限定关系子句。",
      caveatNote: null,
      bookRef: { chapter: "ch17", section: "名词子句" },
    },
  },
  simpleSentence: {
    sourceText: "The students finished the assignment early.",
    payload: {
      meaning: "学生们提前完成了作业。",
      parts: [
        { kind: "token", id: "t1", text: "The students", role: "subj", note: "主语。" },
        { kind: "token", id: "t2", text: "finished", role: "pred", note: "及物动词。" },
        { kind: "token", id: "t3", text: "the assignment", role: "obj", note: "直接宾语。" },
        { kind: "token", id: "t4", text: "early", role: "mod", note: "副词修饰 finished。" },
        { kind: "punct", text: "." },
      ],
      recombination: "简单 S+V+O+Adv 结构：The students finished the assignment early。",
      caveatNote: null,
      bookRef: null,
    },
  },
  complex34WordDualIndex: {
    sourceText:
      "Although widely praised by critics who rarely agree on modern fiction, the novel Elena translated over three winters still unsettled the editors she had hoped would champion its experimental structure in print.",
    payload: {
      meaning:
        "尽管受到很少在现代小说上达成一致的评论家们广泛赞誉，埃琳娜历经三个冬天翻译的这部小说仍令那些她原本希望能在纸媒上力推其实验性结构的编辑感到不安。",
      parts: [
        {
          kind: "clause",
          id: "c1",
          badge: "让步减化子句",
          connector: "Although",
          star: true,
          items: [
            { kind: "connector", id: "t1", text: "Although", badge: "让步连接词", note: "引出省略主语和 be 动词的让步分句。" },
            { kind: "sub-token", id: "t2", text: "widely praised", role: "pred", subLabel: "过去分词", note: "被动语态减化。" },
            {
              kind: "sub-token",
              id: "t3",
              text: "by critics",
              role: "mod",
              antecedentIndex: 3,
              note: "动作发出者，同时是 who 子句的先行词。",
            },
            { kind: "sub-token", id: "t4", text: "who rarely agree on modern fiction", role: "mod", note: "限定关系子句修饰 critics。" },
            { kind: "gap", id: "g3", index: 3, note: "who 指代 critics。" },
          ],
        },
        { kind: "punct", text: "," },
        {
          kind: "token",
          id: "t5",
          text: "the novel",
          role: "subj",
          star: true,
          antecedentIndex: 1,
          note: "全句主语，先行词 1。",
        },
        {
          kind: "clause",
          id: "c2",
          badge: "关系子句",
          omittedHint: "(that)",
          items: [
            { kind: "sub-token", id: "t6", text: "Elena", role: "subj", note: "子句主语。" },
            { kind: "sub-token", id: "t7", text: "translated", role: "pred", note: "子句谓语。" },
            { kind: "gap", id: "g1", index: 1, note: "省略关系代词指代 the novel。" },
            { kind: "sub-token", id: "t8", text: "over three winters", role: "mod", note: "时间状语。" },
          ],
        },
        { kind: "token", id: "t9", text: "still", role: "mod", note: "副词强调转折。" },
        { kind: "token", id: "t10", text: "unsettled", role: "pred", star: true, note: "主句核心谓语。" },
        {
          kind: "token",
          id: "t11",
          text: "the editors",
          role: "obj",
          antecedentIndex: 2,
          note: "主句宾语，先行词 2。",
        },
        {
          kind: "clause",
          id: "c3",
          badge: "连锁关系子句",
          omittedHint: "(who)",
          star: true,
          items: [
            { kind: "sub-token", id: "t12", text: "she had hoped", role: "mod", subLabel: "插入语", note: "插入的观点从句。" },
            { kind: "gap", id: "g2", index: 2, note: "关系代词在 would champion 前作主语，指代 the editors。" },
            { kind: "sub-token", id: "t13", text: "would champion", role: "pred", note: "关系子句谓语。" },
            { kind: "sub-token", id: "t14", text: "its experimental structure", role: "obj", note: "宾语。" },
            { kind: "sub-token", id: "t15", text: "in print", role: "mod", note: "介词短语作状语。" },
          ],
        },
        { kind: "punct", text: "." },
      ],
      recombination:
        "主干只有 the novel still unsettled the editors；句首是让步减化子句，主语和宾语各自后接一个含省略关系代词的修饰子句。",
      caveatNote: "she had hoped 为插入语结构，勿误判为主句谓语。",
      bookRef: { chapter: "ch25", section: "减化子句与连锁关系子句", passageId: "ch25-p12" },
    },
  },
} as const;

describe("parseGrammarCard", () => {
  it("parses all five prototype golden sentences into StructuredGrammarCard", () => {
    for (const fixture of Object.values(GOLDEN_SENTENCES)) {
      const card = parseGrammarCard(JSON.stringify(fixture.payload), fixture.sourceText);
      expect(card.kind).toBe("structured");
      if (card.kind !== "structured") {
        continue;
      }
      expect(card.sourceText).toBe(fixture.sourceText);
      expect(card.meaning).toBe(fixture.payload.meaning);
      expect(card.recombination).toBe(fixture.payload.recombination);
      expect(card.parts.length).toBe(fixture.payload.parts.length);
    }
  });

  it("strips markdown json fences around valid payloads", () => {
    const fixture = GOLDEN_SENTENCES.simpleSentence;
    const fenced = "```json\n" + JSON.stringify(fixture.payload, null, 2) + "\n```";
    const card = parseGrammarCard(fenced, fixture.sourceText);
    expect(card.kind).toBe("structured");
    if (card.kind === "structured") {
      expect(card.parts).toHaveLength(5);
    }
  });

  it("accepts an already-parsed object input", () => {
    const fixture = GOLDEN_SENTENCES.relativeClauseSingleGap;
    const card = parseGrammarCard(fixture.payload, fixture.sourceText);
    expect(card.kind).toBe("structured");
  });

  it("drops orphan GapSlot entries whose index has no matching antecedentIndex", () => {
    const raw = {
      meaning: "测试孤立空位清理。",
      parts: [
        { kind: "token", id: "t1", text: "The book", role: "subj", antecedentIndex: 1, note: "主语" },
        {
          kind: "clause",
          id: "c1",
          badge: "关系子句",
          items: [
            { kind: "gap", id: "g1", index: 1, note: "有效空位" },
            { kind: "gap", id: "g2", index: 2, note: "孤立空位，应被移除" },
            { kind: "sub-token", id: "t2", text: "Maya", role: "subj", note: "子句主语" },
          ],
        },
      ],
      recombination: "保留有效空位 1，清理孤立空位 2。",
    };

    const card = parseGrammarCard(raw, "The book Maya read.");
    expect(card.kind).toBe("structured");
    if (card.kind === "structured") {
      const clause = card.parts[1];
      expect(clause?.kind).toBe("clause");
      if (clause?.kind === "clause") {
        expect(clause.items.map((item) => item.id)).toEqual(["g1", "t2"]);
      }
    }
  });

  it("defaults omitted optional fields caveatNote and bookRef to null", () => {
    const raw = {
      meaning: "简单句。",
      parts: [{ kind: "token", id: "t1", text: "Run", role: "pred", note: "祈使句" }],
      recombination: "祈使句。",
    };
    const card = parseGrammarCard(raw, "Run.");
    expect(card.kind).toBe("structured");
    if (card.kind === "structured") {
      expect(card.caveatNote).toBeNull();
      expect(card.bookRef).toBeNull();
    }
  });

  it("treats null optional fields on tokens, clauses, connectors, and bookRef as omitted", () => {
    const raw = {
      meaning: "截止日期总是来得太快。",
      parts: [
        {
          kind: "token",
          id: "t1",
          text: "Deadlines",
          role: "subj",
          subLabel: null,
          star: null,
          antecedentIndex: null,
          note: "主语。",
        },
        {
          kind: "clause",
          id: "c1",
          badge: "分句",
          connector: null,
          omittedHint: null,
          star: null,
          items: [
            {
              kind: "connector",
              id: "cn1",
              text: "that",
              badge: "连接词",
              subLabel: null,
              star: null,
              note: "连接词。",
            },
            {
              kind: "sub-token",
              id: "st1",
              text: "come",
              role: "pred",
              subLabel: null,
              star: null,
              antecedentIndex: null,
              note: "谓语。",
            },
          ],
        },
      ],
      recombination: "主干结构。",
      caveatNote: null,
      bookRef: { chapter: "ch01", section: "基本句型", passageId: null },
    };

    const card = parseGrammarCard(raw, "Deadlines come.");
    expect(card.kind).toBe("structured");
    if (card.kind === "structured") {
      expect(card.bookRef).toEqual({ chapter: "ch01", section: "基本句型" });
    }
  });

  it("degrades malformed JSON to FallbackGrammarCard without throwing", () => {
    const card = parseGrammarCard("{not valid json", "The book fell.");
    expect(card.kind).toBe("fallback");
    if (card.kind === "fallback") {
      expect(card.sourceText).toBe("The book fell.");
      expect(card.rawText).toBe("{not valid json");
      expect(card.parseError).toContain("JSON parse error");
    }
  });

  it("degrades non-object, empty, and invalid-field inputs cleanly", () => {
    const cases: unknown[] = [
      null,
      undefined,
      42,
      [],
      "",
      "   ",
      { meaning: "ok", recombination: "ok", parts: [] },
      { meaning: "ok", recombination: "ok", parts: [{ kind: "token", id: "t1", text: "x", role: "invalid", note: "" }] },
      { meaning: "ok", recombination: "ok", parts: [{ kind: "punct", text: "." }], bookRef: { chapter: "" } },
    ];

    for (const input of cases) {
      const card = parseGrammarCard(input, "Sample.");
      expect(card.kind).toBe("fallback");
      if (card.kind === "fallback") {
        expect(card.sourceText).toBe("Sample.");
        expect(card.parseError.length).toBeGreaterThan(0);
      }
    }
  });

  it("parses comp syntactic role, top-level connector, and nested clauses up to depth 3 while stripping nested orphan gaps", () => {
    const raw = {
      meaning: "我认为它不是唯一有能力造出它的实验室，而且那会很危险。",
      parts: [
        { kind: "token", id: "t1", text: "I", role: "subj", note: "主句主语。" },
        {
          kind: "token",
          id: "t2",
          text: "don't think",
          role: "pred",
          subLabel: "否定转移",
          note: "主句否定谓语。",
        },
        {
          kind: "clause",
          id: "c1",
          badge: "宾语从句",
          omittedHint: "(that)",
          items: [
            { kind: "sub-token", id: "st1", text: "it", role: "subj", note: "从句主语。" },
            { kind: "sub-token", id: "st2", text: "is", role: "pred", note: "系动词。" },
            {
              kind: "sub-token",
              id: "st3",
              text: "the only lab",
              role: "comp",
              antecedentIndex: 1,
              note: "主语补语，同时是内层定语从句先行词。",
            },
            {
              kind: "clause",
              id: "c2",
              badge: "定语从句",
              connector: "that",
              items: [
                { kind: "connector", id: "cn1", text: "that", badge: "关系代词", note: "引导定语从句。" },
                { kind: "gap", id: "g1", index: 1, note: "指代 the only lab。" },
                { kind: "gap", id: "g-orphan", index: 3, note: "孤立空位，应被递归清理。" },
                { kind: "sub-token", id: "st4", text: "can build", role: "pred", note: "内层谓语。" },
                {
                  kind: "clause",
                  id: "c3",
                  badge: "名词子句",
                  items: [
                    { kind: "sub-token", id: "st5", text: "what matters", role: "obj", note: "第三层从句。" },
                  ],
                },
              ],
            },
          ],
        },
        { kind: "punct", text: "," },
        { kind: "connector", id: "cn-top", text: "and", badge: "并列连词", note: "连接第二个并列分句。" },
        { kind: "token", id: "t3", text: "that", role: "subj", note: "指示代词作主语。" },
        { kind: "token", id: "t4", text: "'d be", role: "pred", note: "虚拟系动词。" },
        { kind: "token", id: "t5", text: "risky", role: "comp", note: "形容词主语补语。" },
        { kind: "punct", text: "." },
      ],
      recombination: "主干 I don't think + 宾语从句（内嵌定语从句）+ and 并列分句。",
    };

    const card = parseGrammarCard(raw, "I don't think it is the only lab that can build what matters, and that'd be risky.");
    expect(card.kind).toBe("structured");
    if (card.kind !== "structured") {
      return;
    }

    const c1 = card.parts[2];
    expect(c1?.kind).toBe("clause");
    if (c1?.kind === "clause") {
      const c2 = c1.items[3];
      expect(c2?.kind).toBe("clause");
      if (c2?.kind === "clause") {
        expect(c2.items.map((item) => item.id)).toEqual(["cn1", "g1", "st4", "c3"]);
      }
    }

    const topConn = card.parts[4];
    expect(topConn?.kind).toBe("connector");
    const lastComp = card.parts[7];
    expect(lastComp?.kind === "token" && lastComp.role).toBe("comp");
  });

  it("parses 4-level reduced-clause nesting as StructuredGrammarCard", () => {
    const source =
      "If you can spend 4 years getting a degree to do something you don't care about you can spend 1 year reeducating yourself to build your own thing.";
    const nestedReduced = {
      meaning: "如果你能花4年去拿一个自己根本不在乎的学位来做某件事，那你完全可以花1年重新自我教育，去打造属于你自己的事业。",
      sentencePattern: "S+V+O",
      parts: [
        {
          kind: "clause",
          id: "c1",
          badge: "条件状语从句",
          pattern: "S+V+O",
          connector: "If",
          items: [
            { kind: "sub-token", id: "st1", text: "you", role: "subj", note: "从句主语" },
            { kind: "sub-token", id: "st2", text: "can spend", role: "pred", note: "情态动词+动词原形" },
            { kind: "sub-token", id: "st3", text: "4 years", role: "obj", note: "时间宾语" },
            {
              kind: "clause",
              id: "c2",
              badge: "分词减化子句",
              pattern: "S+V+O",
              items: [
                { kind: "sub-token", id: "st4", text: "getting", role: "pred", note: "分词谓语" },
                { kind: "sub-token", id: "st5", text: "a degree", role: "obj", note: "宾语" },
                {
                  kind: "clause",
                  id: "c3",
                  badge: "不定式减化子句",
                  pattern: "S+V+O",
                  items: [
                    { kind: "sub-token", id: "st6", text: "to do", role: "pred", note: "目的不定式" },
                    { kind: "sub-token", id: "st7", text: "something", role: "obj", note: "先行词" },
                    {
                      kind: "clause",
                      id: "c4",
                      badge: "定语从句",
                      pattern: "S+V+O",
                      items: [
                        { kind: "sub-token", id: "st8", text: "you", role: "subj", note: "从句主语" },
                        { kind: "sub-token", id: "st9", text: "don't care about", role: "pred", note: "否定谓语" },
                      ],
                    },
                  ],
                },
              ],
            },
          ],
        },
        { kind: "token", id: "t1", text: "you", role: "subj", note: "主句主语" },
        { kind: "token", id: "t2", text: "can spend", role: "pred", note: "主句谓语" },
        { kind: "token", id: "t3", text: "1 year", role: "obj", note: "主句宾语" },
        { kind: "punct", text: "." },
      ],
      recombination: "If 条件状语从句内嵌分词、不定式减化子句及定语从句。",
    };

    const card = parseGrammarCard(nestedReduced, source);
    expect(card.kind).toBe("structured");
    if (card.kind !== "structured") {
      return;
    }

    const c1 = card.parts[0];
    expect(c1?.kind).toBe("clause");
    if (c1?.kind === "clause") {
      const c2 = c1.items[3];
      expect(c2?.kind).toBe("clause");
      if (c2?.kind === "clause") {
        const c3 = c2.items[2];
        expect(c3?.kind).toBe("clause");
        if (c3?.kind === "clause") {
          const c4 = c3.items[2];
          expect(c4?.kind === "clause" && c4.id).toBe("c4");
        }
      }
    }
  });

  it("accepts clause nesting up to MAX_CLAUSE_DEPTH and rejects MAX_CLAUSE_DEPTH + 1 to FallbackGrammarCard", () => {
    const buildNestedClause = (depth: number): Record<string, unknown> => {
      let current: Record<string, unknown> = {
        kind: "clause",
        id: `c${depth}`,
        badge: `L${depth}`,
        items: [{ kind: "sub-token", id: "st1", text: "x", role: "subj", note: "n" }],
      };
      for (let level = depth - 1; level >= 1; level -= 1) {
        current = {
          kind: "clause",
          id: `c${level}`,
          badge: `L${level}`,
          items: [current],
        };
      }
      return current;
    };

    const atLimit = parseGrammarCard(
      {
        meaning: "最大深度边界测试。",
        parts: [buildNestedClause(MAX_CLAUSE_DEPTH)],
        recombination: "允许通过。",
      },
      "At limit.",
    );
    expect(atLimit.kind).toBe("structured");

    const tooDeep = parseGrammarCard(
      {
        meaning: "嵌套过深测试。",
        parts: [buildNestedClause(MAX_CLAUSE_DEPTH + 1)],
        recombination: "不应通过。",
      },
      "Too deep.",
    );
    expect(tooDeep.kind).toBe("fallback");
    if (tooDeep.kind === "fallback") {
      expect(tooDeep.parseError).toContain(`exceeds maximum clause depth of ${MAX_CLAUSE_DEPTH}`);
    }
  });

  it("parses and normalizes optional sentencePattern and clause pattern while treating null as omitted", () => {
    const valid = parseGrammarCard(
      {
        meaning: "她使他成为团队负责人。",
        sentencePattern: " S + v + o + c ",
        parts: [
          { kind: "token", id: "t1", text: "She", role: "subj", note: "主语。" },
          { kind: "token", id: "t2", text: "made", role: "pred", note: "谓语。" },
          { kind: "token", id: "t3", text: "him", role: "obj", note: "宾语。" },
          { kind: "token", id: "t4", text: "lead", role: "comp", note: "宾补。" },
          {
            kind: "clause",
            id: "c1",
            badge: "状语从句",
            pattern: "s + v + o + o",
            items: [
              { kind: "sub-token", id: "st1", text: "after she gave him time", role: "pred", note: "从句。" },
            ],
          },
        ],
        recombination: "主句 S+V+O+C，从句 S+V+O+O。",
      },
      "She made him lead.",
    );

    expect(valid.kind).toBe("structured");
    if (valid.kind === "structured") {
      expect(valid.sentencePattern).toBe("S+V+O+C");
      const clause = valid.parts[4];
      expect(clause?.kind).toBe("clause");
      if (clause?.kind === "clause") {
        expect(clause.pattern).toBe("S+V+O+O");
      }
    }

    const withNulls = parseGrammarCard(
      {
        meaning: "鸟儿飞翔。",
        sentencePattern: null,
        parts: [
          { kind: "token", id: "t1", text: "Birds", role: "subj", note: "主语。" },
          { kind: "token", id: "t2", text: "fly", role: "pred", note: "谓语。" },
          {
            kind: "clause",
            id: "c1",
            badge: "状语从句",
            pattern: null,
            items: [{ kind: "sub-token", id: "st1", text: "when spring comes", role: "pred", note: "从句。" }],
          },
        ],
        recombination: "主干 Birds fly。",
      },
      "Birds fly when spring comes.",
    );

    expect(withNulls.kind).toBe("structured");
    if (withNulls.kind === "structured") {
      expect(withNulls.sentencePattern).toBeUndefined();
      const clause = withNulls.parts[2];
      expect(clause?.kind).toBe("clause");
      if (clause?.kind === "clause") {
        expect(clause.pattern).toBeUndefined();
      }
    }

    const invalidCases: unknown[] = [
      {
        meaning: "无效顶层句型。",
        sentencePattern: "S+V+X",
        parts: [{ kind: "token", id: "t1", text: "Run", role: "pred", note: "谓语。" }],
        recombination: "test",
      },
      {
        meaning: "非字符串顶层句型。",
        sentencePattern: 123,
        parts: [{ kind: "token", id: "t1", text: "Run", role: "pred", note: "谓语。" }],
        recombination: "test",
      },
      {
        meaning: "无效从句句型。",
        parts: [
          {
            kind: "clause",
            id: "c1",
            badge: "从句",
            pattern: "SVO",
            items: [{ kind: "sub-token", id: "st1", text: "x", role: "pred", note: "谓语。" }],
          },
        ],
        recombination: "test",
      },
    ];

    for (const invalid of invalidCases) {
      const card = parseGrammarCard(invalid, "Sample.");
      expect(card.kind).toBe("fallback");
    }
  });

  it("treats ambiguityNote null/undefined/blank as null and rejects non-null non-string into fallback", () => {
    const base = {
      meaning: "我看见了那个拿望远镜的人。",
      parts: [
        { kind: "token", id: "t1", text: "I", role: "subj", note: "主语" },
        { kind: "token", id: "t2", text: "saw", role: "pred", note: "谓语" },
        { kind: "token", id: "t3", text: "him", role: "obj", note: "宾语" },
      ],
      recombination: "主谓宾。",
    };

    const omitted = parseGrammarCard(base, "I saw him.");
    expect(omitted.kind).toBe("structured");
    if (omitted.kind === "structured") {
      expect(omitted.ambiguityNote).toBeNull();
    }

    const explicitNull = parseGrammarCard({ ...base, ambiguityNote: null }, "I saw him.");
    expect(explicitNull.kind).toBe("structured");
    if (explicitNull.kind === "structured") {
      expect(explicitNull.ambiguityNote).toBeNull();
    }

    const withNote = parseGrammarCard(
      { ...base, ambiguityNote: "介词短语附着歧义。" },
      "I saw him.",
    );
    expect(withNote.kind).toBe("structured");
    if (withNote.kind === "structured") {
      expect(withNote.ambiguityNote).toBe("介词短语附着歧义。");
    }

    const invalidType = parseGrammarCard({ ...base, ambiguityNote: 42 }, "I saw him.");
    expect(invalidType.kind).toBe("fallback");
    if (invalidType.kind === "fallback") {
      expect(invalidType.parseError).toContain("ambiguityNote");
    }
  });

  it("parses Pass-2 alternative parse independently, strips orphan gaps, and computes surface fidelity", () => {
    const source = "The man saw the bird.";
    const noAlt = parseAlternativeParseResponse(
      JSON.stringify({
        hasAlternative: false,
        explanation: "该句只有一个自然句法结构。",
        alternative: null,
      }),
      source,
    );
    expect(noAlt.ok).toBe(true);
    if (noAlt.ok) {
      expect(noAlt.result.hasAlternative).toBe(false);
      expect(noAlt.result.alternative).toBeNull();
    }

    const withAlt = parseAlternativeParseResponse(
      {
        hasAlternative: true,
        explanation: "后置定语读法。",
        alternative: {
          label: "后置定语",
          meaning: "那个男人看见了那只鸟。",
          sentencePattern: "S+V+O",
          parts: [
            { kind: "token", id: "t1", text: "The man", role: "subj", note: "主语" },
            { kind: "token", id: "t2", text: "saw", role: "pred", note: "谓语" },
            {
              kind: "clause",
              id: "c1",
              badge: "宾语短语",
              items: [
                { kind: "sub-token", id: "st1", text: "the bird", role: "obj", note: "宾语" },
                { kind: "gap", id: "g-orphan", index: 2, note: "孤立空位应被清除" },
              ],
            },
            { kind: "punct", text: "." },
          ],
          recombination: "主干 + 宾语短语。",
        },
      },
      source,
    );
    expect(withAlt.ok).toBe(true);
    if (withAlt.ok && withAlt.result.alternative) {
      expect(withAlt.result.alternative.fidelity?.ok).toBe(true);
      const clause = withAlt.result.alternative.parts[2];
      expect(clause?.kind).toBe("clause");
      if (clause?.kind === "clause") {
        expect(clause.items.some((item) => item.kind === "gap")).toBe(false);
      }
    }

    const malformed = parseAlternativeParseResponse("{broken json", source);
    expect(malformed.ok).toBe(false);

    const missingAlt = parseAlternativeParseResponse(
      { hasAlternative: true, explanation: "missing", alternative: null },
      source,
    );
    expect(missingAlt.ok).toBe(false);
  });
});
