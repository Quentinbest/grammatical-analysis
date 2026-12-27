// @vitest-environment jsdom
import { act, createElement, useLayoutEffect } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { parseGrammarCard } from "../../domain/parseCard.ts";
import type { GrammarCard } from "../../domain/types.ts";
import { UnifiedCard } from "../UnifiedCard/index.ts";
import { COMPLEX_34_WORD_CARD, SIMPLE_CARD, SINGLE_GAP_CARD } from "./fixtures.ts";

describe("UnifiedCard", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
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
  });

  it("hides fold and gap controls on a simple sentence", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SIMPLE_CARD, theme: "oxford-navy" }));
    });

    expect(container.querySelector('[data-action="fold-all"]')).toBeNull();
    expect(container.querySelector('[data-action="toggle-gap"]')).toBeNull();
    expect(container.querySelector('[data-action="toggle-omitted"]')).toBeNull();
    expect(container.querySelector(".unified-card")?.getAttribute("data-card-theme")).toBe("oxford-navy");
  });

  it("supports interactive clause folding, token note inspection, and warm-paper theme", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SINGLE_GAP_CARD, theme: "warm-paper", compact: true }));
    });

    const cardEl = container.querySelector(".unified-card");
    expect(cardEl?.getAttribute("data-card-theme")).toBe("warm-paper");
    expect(cardEl?.getAttribute("data-compact")).toBe("true");

    const foldAllBtn = container.querySelector<HTMLButtonElement>('[data-action="fold-all"]');
    expect(foldAllBtn).not.toBeNull();
    expect(container.querySelector(".fold-pill")).toBeNull();

    act(() => {
      foldAllBtn?.click();
    });

    const pill = container.querySelector<HTMLButtonElement>(".fold-pill");
    expect(pill).not.toBeNull();
    expect(pill?.textContent).toContain("关系子句");

    act(() => {
      pill?.click();
    });
    expect(container.querySelector(".fold-pill")).toBeNull();

    const firstToken = container.querySelector<HTMLElement>('[data-tok-id="t1"]');
    act(() => {
      firstToken?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("The book");
    expect(container.querySelector(".inspector-box")?.textContent).toContain("主句主语");
  });

  it("renders FallbackGrammarCard cleanly without crashing", () => {
    const fallbackCard = parseGrammarCard("{bad json", "The book fell.");

    act(() => {
      root.render(createElement(UnifiedCard, { card: fallbackCard, theme: "oxford-navy" }));
    });

    const cardEl = container.querySelector('[data-card-kind="fallback"]');
    expect(cardEl).not.toBeNull();
    expect(cardEl?.textContent).toContain("The book fell.");
    expect(cardEl?.textContent).toContain("JSON parse error");
    expect(cardEl?.textContent).toContain("{bad json");
  });

  it("does not duplicate connector text when a clause has both clause.connector and a leading InlineConnector", () => {
    const duplicatedCard = parseGrammarCard(
      {
        meaning: "虽然下雨，我们还是出门了。",
        parts: [
          {
            kind: "clause",
            id: "c1",
            badge: "让步子句",
            connector: "Although",
            items: [
              { kind: "connector", id: "t1", text: "Although", badge: "连接词", note: "让步连词。" },
              { kind: "sub-token", id: "t2", text: "it rained", role: "pred", note: "从句。" },
            ],
          },
          { kind: "punct", text: "," },
          { kind: "token", id: "t3", text: "we left", role: "subj", note: "主句。" },
          { kind: "punct", text: "." },
        ],
        recombination: "Although it rained, we left.",
        caveatNote: null,
        bookRef: null,
      },
      "Although it rained, we left.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: duplicatedCard, theme: "oxford-navy" }));
    });

    const ovals = container.querySelectorAll(".conn-oval");
    expect(ovals.length).toBe(1);
    expect(container.querySelector(".sent-body")?.textContent).not.toContain("Although Although");

    act(() => {
      root.render(createElement(UnifiedCard, { card: COMPLEX_34_WORD_CARD, theme: "oxford-navy" }));
    });

    const complexOvals = container.querySelectorAll(".conn-oval");
    expect(complexOvals.length).toBe(1);
    expect(container.querySelector(".sent-body")?.textContent).not.toContain("Although Although");
  });

  it("clears inspector selection when hiding a selected gap or folding a clause containing the selected token", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SINGLE_GAP_CARD, theme: "oxford-navy" }));
    });

    const gapEl = container.querySelector<HTMLElement>('[data-tok-id="g1"]');
    act(() => {
      gapEl?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("空位 □1");

    const toggleGapBtn = container.querySelector<HTMLButtonElement>('[data-action="toggle-gap"]');
    act(() => {
      toggleGapBtn?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("结构要点");

    act(() => {
      toggleGapBtn?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("结构要点");

    const subToken = container.querySelector<HTMLElement>('[data-tok-id="t2"]');
    act(() => {
      subToken?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("Maya");

    const clauseBadge = container.querySelector<HTMLButtonElement>('[data-fold-clause="c1"]');
    act(() => {
      clauseBadge?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("结构要点");

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-fold-clause="c1"]')?.click();
    });
    act(() => {
      container.querySelector<HTMLElement>('[data-tok-id="t2"]')?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("Maya");

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-action="fold-all"]')?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("结构要点");

    act(() => {
      container.querySelector<HTMLElement>('[data-tok-id="t1"]')?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("The book");
    act(() => {
      container.querySelector<HTMLButtonElement>('[data-action="fold-all"]')?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("The book");
  });

  it("resets fold and selection state synchronously on the first committed frame when card prop changes", () => {
    const commitSnapshots: Array<{ foldPills: number; inspectorHead: string }> = [];

    function Harness({ card }: { readonly card: GrammarCard }) {
      useLayoutEffect(() => {
        commitSnapshots.push({
          foldPills: container.querySelectorAll(".fold-pill").length,
          inspectorHead: container.querySelector(".inspector-head")?.textContent ?? "",
        });
      }, [card]);

      return createElement(UnifiedCard, { card, theme: "oxford-navy" });
    }

    act(() => {
      root.render(createElement(Harness, { card: SINGLE_GAP_CARD }));
    });

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-action="fold-all"]')?.click();
      container.querySelector<HTMLElement>('[data-tok-id="t1"]')?.click();
    });
    expect(container.querySelectorAll(".fold-pill").length).toBe(1);
    expect(container.querySelector(".inspector-head")?.textContent).toContain("The book");

    commitSnapshots.length = 0;

    act(() => {
      root.render(createElement(Harness, { card: COMPLEX_34_WORD_CARD }));
    });

    expect(commitSnapshots.length).toBeGreaterThan(0);
    expect(commitSnapshots[0]?.foldPills).toBe(0);
    expect(commitSnapshots[0]?.inspectorHead).toContain("结构要点");
    expect(commitSnapshots[0]?.inspectorHead).not.toContain("The book");
  });

  it("does not insert a stray space before punctuation tokens", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SIMPLE_CARD, theme: "oxford-navy" }));
    });

    expect(container.querySelector(".sent-body")?.textContent).toBe(
      "The students finished the assignment early.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: COMPLEX_34_WORD_CARD, theme: "oxford-navy" }));
    });

    const complexText = container.querySelector(".sent-body")?.textContent ?? "";
    expect(complexText).not.toContain(" ,");
    expect(complexText).not.toContain(" .");
    expect(complexText.endsWith(".")).toBe(true);
  });

  it("applies .selected and .conn-interactive to inline connectors, and keeps clause.connector non-interactive", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: COMPLEX_34_WORD_CARD, theme: "oxford-navy" }));
    });

    const inlineConn = container.querySelector<HTMLElement>('[data-tok-id="t1"]');
    expect(inlineConn).not.toBeNull();
    expect(inlineConn?.classList.contains("conn-interactive")).toBe(true);
    expect(inlineConn?.classList.contains("selected")).toBe(false);

    act(() => {
      inlineConn?.click();
    });
    expect(inlineConn?.classList.contains("selected")).toBe(true);
    expect(container.querySelector(".inspector-head")?.textContent).toContain("Although");

    act(() => {
      inlineConn?.click();
    });
    expect(inlineConn?.classList.contains("selected")).toBe(false);

    const staticConnectorCard = parseGrammarCard(
      {
        meaning: "因为他累了，他早睡了。",
        parts: [
          {
            kind: "clause",
            id: "c1",
            badge: "原因子句",
            connector: "Because",
            items: [{ kind: "sub-token", id: "t1", text: "he was tired", role: "pred", note: "原因。" }],
          },
          { kind: "punct", text: "," },
          { kind: "token", id: "t2", text: "he slept early", role: "subj", note: "主句。" },
          { kind: "punct", text: "." },
        ],
        recombination: "Because he was tired, he slept early.",
        caveatNote: null,
        bookRef: null,
      },
      "Because he was tired, he slept early.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: staticConnectorCard, theme: "oxford-navy" }));
    });

    const staticOval = container.querySelector<HTMLElement>(".conn-oval");
    expect(staticOval).not.toBeNull();
    expect(staticOval?.textContent).toContain("Because");
    expect(staticOval?.classList.contains("conn-interactive")).toBe(false);
  });

  it("renders u-comp complement role, nested clauses, [断句] toggle, and calm usage-note-strip", () => {
    const nestedCompCard = parseGrammarCard(
      {
        meaning: "我不认为它是唯一能解决这个问题的团队，而且那只是开始。",
        parts: [
          { kind: "token", id: "t1", text: "I", role: "subj", note: "主语。" },
          { kind: "token", id: "t2", text: "don't think", role: "pred", subLabel: "否定转移", note: "谓语。" },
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
                text: "the only team",
                role: "comp",
                antecedentIndex: 1,
                note: "主语补语。",
              },
              {
                kind: "clause",
                id: "c2",
                badge: "定语从句",
                connector: "that",
                items: [
                  { kind: "connector", id: "cn1", text: "that", badge: "关系代词", note: "引导定语从句。" },
                  { kind: "gap", id: "g1", index: 1, note: "主语空位。" },
                  { kind: "sub-token", id: "st4", text: "can solve", role: "pred", note: "定语从句谓语。" },
                  { kind: "sub-token", id: "st5", text: "it", role: "obj", note: "宾语。" },
                ],
              },
            ],
          },
          { kind: "punct", text: "," },
          { kind: "connector", id: "cn-and", text: "and", badge: "并列连词", note: "并列分句连接词。" },
          { kind: "token", id: "t3", text: "that", role: "subj", note: "指示代词主语。" },
          { kind: "token", id: "t4", text: "is", role: "pred", note: "系动词。" },
          { kind: "token", id: "t5", text: "the start", role: "comp", note: "表语补语。" },
          { kind: "punct", text: "." },
        ],
        recombination: "主干与嵌套从句。",
        caveatNote: "think 否定转移至宾语从句语义。",
        bookRef: { chapter: "ch17", section: "名词子句" },
      },
      "I don't think it is the only team that can solve it, and that is the start.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: nestedCompCard, theme: "oxford-navy" }));
    });

    expect(container.querySelector(".legend")?.textContent).toContain("补语");
    expect(container.querySelector('[data-tok-id="t5"]')?.classList.contains("u-comp")).toBe(true);
    expect(container.querySelector('[data-tok-id="st3"]')?.classList.contains("u-comp")).toBe(true);

    const nestedClauseEl = container.querySelector('[data-clause-id="c2"]');
    expect(nestedClauseEl?.classList.contains("nested-clause")).toBe(true);

    expect(container.querySelector(".usage-note-strip")?.textContent).toContain("否定转移");
    expect(container.querySelector(".caveat-strip")).toBeNull();

    act(() => {
      container.querySelector<HTMLElement>('[data-tok-id="st4"]')?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("can solve");

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-fold-clause="c1"]')?.click();
    });
    expect(container.querySelector(".inspector-head")?.textContent).toContain("结构要点");
    const foldAllBtn = container.querySelector<HTMLButtonElement>('[data-action="fold-all"]');
    expect(foldAllBtn?.textContent).toBe("展开全部从句");
    expect(container.querySelector(".sent-wrap")?.classList.contains("has-trace")).toBe(false);

    act(() => {
      foldAllBtn?.click();
    });
    expect(foldAllBtn?.textContent).toBe("折叠修饰看主干");
    expect(container.querySelector(".sent-wrap")?.classList.contains("has-trace")).toBe(true);

    const lineBreakBtn = container.querySelector<HTMLButtonElement>('[data-action="toggle-linebreak"]');
    expect(lineBreakBtn?.textContent).toBe("断句");
    expect(container.querySelectorAll(".sent-linebreak").length).toBe(0);

    act(() => {
      lineBreakBtn?.click();
    });
    expect(container.querySelector(".sent-body")?.getAttribute("data-linebreak")).toBe("true");
    expect(container.querySelectorAll(".sent-linebreak").length).toBe(2);
  });

  it("inserts a line break after a leading subordinate clause when [断句] is toggled", () => {
    const leadingClauseCard = parseGrammarCard(
      {
        meaning: "走回家时，雨开始下了。",
        parts: [
          {
            kind: "clause",
            id: "c1",
            badge: "状语从句",
            connector: "While",
            items: [{ kind: "sub-token", id: "st1", text: "walking home", role: "pred", note: "时间状语。" }],
          },
          { kind: "punct", text: "," },
          { kind: "token", id: "t1", text: "the rain", role: "subj", note: "主语。" },
          { kind: "token", id: "t2", text: "started", role: "pred", note: "谓语。" },
          { kind: "punct", text: "." },
        ],
        recombination: "先交代时间背景，再引出主句动作。",
        caveatNote: null,
        bookRef: null,
      },
      "While walking home, the rain started.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: leadingClauseCard, theme: "oxford-navy" }));
    });

    const lineBreakBtn = container.querySelector<HTMLButtonElement>('[data-action="toggle-linebreak"]');
    expect(lineBreakBtn).not.toBeNull();
    expect(container.querySelectorAll(".sent-linebreak").length).toBe(0);

    act(() => {
      lineBreakBtn?.click();
    });
    expect(container.querySelectorAll(".sent-linebreak").length).toBe(1);
  });

  it("renders unified SVOC keycap and underline legend across all 4 themes and role-aware micro-sub labels", () => {
    const themes = ["oxford-navy", "warm-paper", "sage-study", "editorial-slate"] as const;

    for (const theme of themes) {
      act(() => {
        root.render(createElement(UnifiedCard, { card: SIMPLE_CARD, theme }));
      });

      expect(container.querySelector(".unified-card")?.getAttribute("data-card-theme")).toBe(theme);

      const keys = Array.from(container.querySelectorAll(".legend .leg-key")).map(
        (el) => el.textContent,
      );
      expect(keys).toEqual(["S", "V", "O", "C"]);
      expect(container.querySelector(".legend .leg-key.k-s")).not.toBeNull();
      expect(container.querySelector(".legend .leg-key.k-v")).not.toBeNull();
      expect(container.querySelector(".legend .leg-key.k-o")).not.toBeNull();
      expect(container.querySelector(".legend .leg-key.k-c")).not.toBeNull();

      expect(container.querySelector(".legend .leg-label.leg-subj")?.textContent).toBe("主语");
      expect(container.querySelector(".legend .leg-label.leg-pred")?.textContent).toBe("谓语");
      expect(container.querySelector(".legend .leg-label.leg-obj")?.textContent).toBe("宾语");
      expect(container.querySelector(".legend .leg-label.leg-comp")?.textContent).toBe("补语");
      expect(container.querySelector(".legend .leg-dark-subj")).toBeNull();
    }

    const subLabelCard = parseGrammarCard(
      {
        meaning: "测试微标颜色。",
        parts: [
          { kind: "token", id: "t1", text: "She", role: "subj", subLabel: "主语", note: "s" },
          { kind: "token", id: "t2", text: "made", role: "pred", subLabel: "使役", note: "v" },
          { kind: "token", id: "t3", text: "him", role: "obj", subLabel: "宾语", note: "o" },
          { kind: "token", id: "t4", text: "happy", role: "comp", subLabel: "宾补", note: "c" },
          { kind: "token", id: "t5", text: "today", role: "mod", subLabel: "状语", note: "m" },
          { kind: "punct", text: "." },
        ],
        recombination: "测试微标。",
      },
      "She made him happy today.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: subLabelCard, theme: "sage-study" }));
    });

    expect(container.querySelector('[data-tok-id="t1"] .micro-sub.subj')?.textContent).toBe("主语");
    expect(container.querySelector('[data-tok-id="t2"] .micro-sub.pred')?.textContent).toBe("使役");
    expect(container.querySelector('[data-tok-id="t3"] .micro-sub.obj')?.textContent).toBe("宾语");
    expect(container.querySelector('[data-tok-id="t4"] .micro-sub.comp')?.textContent).toBe("宾补");
    expect(container.querySelector('[data-tok-id="t5"] .micro-sub.muted')?.textContent).toBe("状语");
  });

  it("renders simple sentence pattern panel without clause rows or collapse toggle", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SIMPLE_CARD, theme: "oxford-navy" }));
    });

    const panel = container.querySelector(".pattern-panel");
    expect(panel).not.toBeNull();
    expect(panel?.querySelector(".pattern-role-tag")?.textContent).toBe("基本句型");
    expect(panel?.querySelector(".formula-tokens")?.getAttribute("aria-label")).toBe("S+V+O");
    expect(panel?.querySelector(".pattern-skeleton")?.textContent).toBe(
      "The students · finished · the assignment",
    );
    expect(panel?.querySelector('[data-action="toggle-pattern-clauses"]')).toBeNull();
    expect(panel?.querySelectorAll(".pattern-clause-row").length).toBe(0);
  });

  it("renders complex sentence pattern hierarchy, toggles clause rows, and unfolds & highlights matching clause box", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: COMPLEX_34_WORD_CARD, theme: "oxford-navy" }));
    });

    const panel = container.querySelector(".pattern-panel");
    expect(panel?.querySelector(".pattern-role-tag")?.textContent).toBe("主干框架");

    const toggleBtn = container.querySelector<HTMLButtonElement>(
      '[data-action="toggle-pattern-clauses"]',
    );
    expect(toggleBtn).not.toBeNull();
    expect(toggleBtn?.getAttribute("aria-expanded")).toBe("true");
    expect(toggleBtn?.textContent).toBe("收起从句");
    expect(container.querySelectorAll(".pattern-clause-row").length).toBe(3);

    act(() => {
      toggleBtn?.click();
    });
    expect(toggleBtn?.getAttribute("aria-expanded")).toBe("false");
    expect(toggleBtn?.textContent).toBe("展开 3 个从句");
    expect(container.querySelectorAll(".pattern-clause-row").length).toBe(0);

    act(() => {
      toggleBtn?.click();
    });
    expect(toggleBtn?.getAttribute("aria-expanded")).toBe("true");
    expect(container.querySelectorAll(".pattern-clause-row").length).toBe(3);

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-action="fold-all"]')?.click();
    });
    const clauseRow = container.querySelector<HTMLButtonElement>('[data-pattern-clause="c2"]');
    expect(clauseRow?.classList.contains("dimmed")).toBe(true);
    expect(container.querySelector('[data-clause-id="c2"]')).toBeNull();

    act(() => {
      clauseRow?.click();
    });

    const unfoldedClauseBox = container.querySelector('[data-clause-id="c2"]');
    expect(unfoldedClauseBox).not.toBeNull();
    expect(unfoldedClauseBox?.classList.contains("highlighted")).toBe(true);
    expect(clauseRow?.classList.contains("active")).toBe(true);
    expect(clauseRow?.classList.contains("dimmed")).toBe(false);
    expect(
      container.querySelector('[data-pattern-clause="c1"]')?.classList.contains("dimmed"),
    ).toBe(true);
    expect(
      container.querySelector('[data-pattern-clause="c3"]')?.classList.contains("dimmed"),
    ).toBe(true);

    act(() => {
      clauseRow?.click();
    });
    expect(container.querySelector('[data-clause-id="c2"]')?.classList.contains("highlighted")).toBe(
      false,
    );
  });

  it("clears nested clause highlight when ancestor clause folds and re-highlights on pattern row click", () => {
    const nestedCard = parseGrammarCard(
      {
        meaning: "我认为她是那个帮助我们的朋友。",
        sentencePattern: "S+V+O",
        parts: [
          { kind: "token", id: "t1", text: "I", role: "subj", note: "s" },
          { kind: "token", id: "t2", text: "think", role: "pred", note: "v" },
          {
            kind: "clause",
            id: "c1",
            badge: "宾语从句",
            pattern: "S+V+C",
            items: [
              { kind: "sub-token", id: "st1", text: "she", role: "subj", note: "s" },
              { kind: "sub-token", id: "st2", text: "is", role: "pred", note: "v" },
              { kind: "sub-token", id: "st3", text: "the friend", role: "comp", note: "c" },
              {
                kind: "clause",
                id: "c2",
                badge: "定语从句",
                pattern: "S+V+O",
                items: [
                  { kind: "sub-token", id: "st4", text: "helped", role: "pred", note: "v" },
                  { kind: "sub-token", id: "st5", text: "us", role: "obj", note: "o" },
                ],
              },
            ],
          },
          { kind: "punct", text: "." },
        ],
        recombination: "嵌套从句高亮回归测试。",
      },
      "I think she is the friend who helped us.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: nestedCard, theme: "oxford-navy" }));
    });

    const childRow = () =>
      container.querySelector<HTMLButtonElement>('[data-pattern-clause="c2"]');
    act(() => {
      childRow()?.click();
    });
    expect(childRow()?.classList.contains("active")).toBe(true);
    expect(container.querySelector('[data-clause-id="c2"]')?.classList.contains("highlighted")).toBe(
      true,
    );

    act(() => {
      container.querySelector<HTMLButtonElement>('[data-fold-clause="c1"]')?.click();
    });
    expect(container.querySelector('[data-clause-id="c2"]')).toBeNull();
    expect(childRow()?.classList.contains("active")).toBe(false);
    expect(childRow()?.classList.contains("dimmed")).toBe(true);

    act(() => {
      childRow()?.click();
    });
    expect(container.querySelector('[data-clause-id="c2"]')?.classList.contains("highlighted")).toBe(
      true,
    );
    expect(childRow()?.classList.contains("active")).toBe(true);
    expect(childRow()?.classList.contains("dimmed")).toBe(false);
  });

  it("previews constituent on hover, locks on click, returns to locked after hovering another token, and dismisses via re-click, Escape, close button, or outside click", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SINGLE_GAP_CARD, theme: "oxford-navy" }));
    });

    const sentBody = container.querySelector<HTMLElement>(".sent-body");
    const t1 = container.querySelector<HTMLElement>('[data-tok-id="t1"]');
    const t2 = container.querySelector<HTMLElement>('[data-tok-id="t2"]');
    expect(sentBody).not.toBeNull();
    expect(t1).not.toBeNull();
    expect(t2).not.toBeNull();
    expect(container.querySelectorAll(".sent-punct").length).toBeGreaterThan(0);

    act(() => {
      t1?.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    });

    expect(sentBody?.classList.contains("has-focus")).toBe(true);
    expect(sentBody?.getAttribute("data-has-focus")).toBe("true");
    expect(t1?.classList.contains("is-focused")).toBe(true);
    expect(t1?.classList.contains("is-locked")).toBe(false);

    const previewPopover = container.querySelector<HTMLElement>("[data-constituent-popover]");
    expect(previewPopover).not.toBeNull();
    expect(previewPopover?.getAttribute("data-locked")).toBe("false");
    expect(previewPopover?.getAttribute("role")).toBe("tooltip");
    expect(previewPopover?.textContent).toContain("成分说明 · The book");
    expect(previewPopover?.textContent).toContain("悬停预览");
    expect(previewPopover?.querySelector('button[aria-label="关闭成分说明"]')).toBeNull();
    expect(container.querySelector(".inspector-head")?.textContent).toContain("成分说明 · The book");

    act(() => {
      t1?.dispatchEvent(new MouseEvent("mouseout", { bubbles: true }));
    });

    expect(sentBody?.classList.contains("has-focus")).toBe(false);
    expect(container.querySelector("[data-constituent-popover]")).toBeNull();
    expect(container.querySelector(".inspector-head")?.textContent).toContain("结构要点");

    act(() => {
      t1?.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    });
    act(() => {
      t1?.click();
    });

    const lockedPopover = container.querySelector<HTMLElement>("[data-constituent-popover]");
    expect(lockedPopover?.getAttribute("data-locked")).toBe("true");
    expect(lockedPopover?.getAttribute("role")).toBe("dialog");
    expect(lockedPopover?.textContent).toContain("已锁定");
    expect(lockedPopover?.querySelector('button[aria-label="关闭成分说明"]')).not.toBeNull();
    expect(t1?.classList.contains("is-focused")).toBe(true);
    expect(t1?.classList.contains("is-locked")).toBe(true);

    act(() => {
      t1?.dispatchEvent(new MouseEvent("mouseout", { bubbles: true }));
    });
    expect(container.querySelector("[data-constituent-popover]")?.textContent).toContain("The book");

    act(() => {
      t2?.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    });
    expect(t2?.classList.contains("is-focused")).toBe(true);
    expect(t1?.classList.contains("is-focused")).toBe(false);
    expect(container.querySelector("[data-constituent-popover]")?.getAttribute("data-locked")).toBe(
      "false",
    );
    expect(container.querySelector("[data-constituent-popover]")?.textContent).toContain("Maya");
    expect(container.querySelector(".inspector-head")?.textContent).toContain("Maya");

    act(() => {
      t2?.dispatchEvent(new MouseEvent("mouseout", { bubbles: true }));
    });
    expect(t1?.classList.contains("is-focused")).toBe(true);
    expect(container.querySelector("[data-constituent-popover]")?.getAttribute("data-locked")).toBe(
      "true",
    );
    expect(container.querySelector("[data-constituent-popover]")?.textContent).toContain("The book");

    act(() => {
      t1?.click();
    });
    expect(container.querySelector("[data-constituent-popover]")).toBeNull();
    expect(sentBody?.classList.contains("has-focus")).toBe(false);

    act(() => {
      t1?.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    });
    expect(container.querySelector("[data-constituent-popover]")).toBeNull();

    act(() => {
      t1?.dispatchEvent(new MouseEvent("mouseout", { bubbles: true }));
    });
    act(() => {
      t1?.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    });
    expect(container.querySelector("[data-constituent-popover]")?.textContent).toContain("The book");

    act(() => {
      t1?.click();
    });
    expect(container.querySelector("[data-constituent-popover]")?.getAttribute("data-locked")).toBe(
      "true",
    );
    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(container.querySelector("[data-constituent-popover]")).toBeNull();

    act(() => {
      t1?.click();
    });
    const closeBtn = container.querySelector<HTMLButtonElement>(
      'button[aria-label="关闭成分说明"]',
    );
    expect(closeBtn).not.toBeNull();
    act(() => {
      closeBtn?.click();
    });
    expect(container.querySelector("[data-constituent-popover]")).toBeNull();

    act(() => {
      t1?.click();
    });
    expect(container.querySelector("[data-constituent-popover]")).not.toBeNull();
    act(() => {
      container.querySelector<HTMLElement>(".translation-box")?.click();
    });
    expect(container.querySelector("[data-constituent-popover]")).toBeNull();
  });

  it("positions popover with Smart Flip above lower-line tokens and below top-line tokens", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SINGLE_GAP_CARD, theme: "sage-study" }));
    });

    const sentWrap = container.querySelector<HTMLElement>(".sent-wrap");
    const t1 = container.querySelector<HTMLElement>('[data-tok-id="t1"]');
    const t2 = container.querySelector<HTMLElement>('[data-tok-id="t2"]');
    expect(sentWrap).not.toBeNull();
    expect(t1).not.toBeNull();
    expect(t2).not.toBeNull();

    if (!sentWrap || !t1 || !t2) {
      return;
    }

    const makeRect = (left: number, top: number, width: number, height: number): DOMRect =>
      ({
        left,
        top,
        right: left + width,
        bottom: top + height,
        width,
        height,
        x: left,
        y: top,
        toJSON: () => ({}),
      }) satisfies DOMRect;

    sentWrap.getBoundingClientRect = () => makeRect(0, 0, 520, 220);
    t1.getBoundingClientRect = () => makeRect(40, 10, 80, 26);
    t2.getBoundingClientRect = () => makeRect(200, 140, 60, 26);

    act(() => {
      t1.click();
    });
    const belowPop = container.querySelector<HTMLElement>("[data-constituent-popover]");
    expect(belowPop?.getAttribute("data-placement")).toBe("below");
    expect(belowPop?.style.top).toBe("46px");

    act(() => {
      t2.click();
    });
    const abovePop = container.querySelector<HTMLElement>("[data-constituent-popover]");
    expect(abovePop?.getAttribute("data-placement")).toBe("above");
    expect(abovePop?.style.top).toBe("44px");
    expect(abovePop?.style.left).toBe("90px");
  });

  it("recomputes Smart Flip placement when click-locking increases popover height", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SINGLE_GAP_CARD, theme: "sage-study" }));
    });

    const sentWrap = container.querySelector<HTMLElement>(".sent-wrap");
    const t2 = container.querySelector<HTMLElement>('[data-tok-id="t2"]');
    expect(sentWrap).not.toBeNull();
    expect(t2).not.toBeNull();
    if (!sentWrap || !t2) {
      return;
    }

    const makeRect = (left: number, top: number, width: number, height: number): DOMRect =>
      ({
        left,
        top,
        right: left + width,
        bottom: top + height,
        width,
        height,
        x: left,
        y: top,
        toJSON: () => ({}),
      }) satisfies DOMRect;

    sentWrap.getBoundingClientRect = () => makeRect(0, 0, 520, 220);
    t2.getBoundingClientRect = () => makeRect(200, 100, 60, 26);

    act(() => {
      t2.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    });

    const popover = container.querySelector<HTMLElement>("[data-constituent-popover]");
    expect(popover).not.toBeNull();
    if (!popover) {
      return;
    }
    expect(popover.getAttribute("data-locked")).toBe("false");
    expect(popover.getAttribute("data-placement")).toBe("above");
    expect(popover.style.top).toBe("4px");

    Object.defineProperty(popover, "offsetHeight", {
      configurable: true,
      get: () => (popover.dataset.locked === "true" ? 130 : 86),
    });

    act(() => {
      t2.click();
    });

    expect(popover.getAttribute("data-locked")).toBe("true");
    expect(popover.getAttribute("data-placement")).toBe("below");
    expect(popover.style.top).toBe("136px");
  });

  it("recomputes Smart Flip placement on non-bubbling scroll events from an ancestor .app-stage container", () => {
    act(() => {
      root.render(
        createElement(
          "div",
          { className: "app-shell" },
          createElement("div", { className: "app-topbar" }),
          createElement(
            "div",
            { className: "app-stage" },
            createElement(UnifiedCard, { card: SINGLE_GAP_CARD, theme: "sage-study" }),
          ),
        ),
      );
    });

    const topbar = container.querySelector<HTMLElement>(".app-topbar");
    const appStage = container.querySelector<HTMLElement>(".app-stage");
    const sentWrap = container.querySelector<HTMLElement>(".sent-wrap");
    const t2 = container.querySelector<HTMLElement>('[data-tok-id="t2"]');
    expect(topbar).not.toBeNull();
    expect(appStage).not.toBeNull();
    expect(sentWrap).not.toBeNull();
    expect(t2).not.toBeNull();
    if (!topbar || !appStage || !sentWrap || !t2) {
      return;
    }

    const makeRect = (left: number, top: number, width: number, height: number): DOMRect =>
      ({
        left,
        top,
        right: left + width,
        bottom: top + height,
        width,
        height,
        x: left,
        y: top,
        toJSON: () => ({}),
      }) satisfies DOMRect;

    let scrollOffset = 0;
    topbar.getBoundingClientRect = () => makeRect(0, 0, 520, 80);
    sentWrap.getBoundingClientRect = () => makeRect(0, 100 - scrollOffset, 520, 220);
    t2.getBoundingClientRect = () => makeRect(200, 240 - scrollOffset, 60, 26);

    act(() => {
      t2.click();
    });

    const popover = container.querySelector<HTMLElement>("[data-constituent-popover]");
    expect(popover).not.toBeNull();
    expect(popover?.getAttribute("data-locked")).toBe("true");
    expect(popover?.getAttribute("data-placement")).toBe("above");
    expect(popover?.style.top).toBe("44px");

    scrollOffset = 80;
    act(() => {
      appStage.dispatchEvent(new Event("scroll"));
    });

    expect(popover?.getAttribute("data-placement")).toBe("below");
    expect(popover?.style.top).toBe("176px");
  });

  it("locks a clicked token immediately even when another token is still hovered without mouseout", () => {
    act(() => {
      root.render(createElement(UnifiedCard, { card: SINGLE_GAP_CARD, theme: "oxford-navy" }));
    });

    const t1 = container.querySelector<HTMLElement>('[data-tok-id="t1"]');
    const t2 = container.querySelector<HTMLElement>('[data-tok-id="t2"]');
    expect(t1).not.toBeNull();
    expect(t2).not.toBeNull();
    if (!t1 || !t2) {
      return;
    }

    act(() => {
      t1.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    });
    expect(t1.classList.contains("is-focused")).toBe(true);

    act(() => {
      t2.click();
    });

    const popover = container.querySelector<HTMLElement>("[data-constituent-popover]");
    expect(popover?.getAttribute("data-locked")).toBe("true");
    expect(popover?.textContent).toContain("Maya");
    expect(t2.classList.contains("is-focused")).toBe(true);
    expect(t2.classList.contains("is-locked")).toBe(true);
    expect(t1.classList.contains("is-focused")).toBe(false);
  });

  it("keeps empty-note constituents non-focusable and preserves an already-locked popover", () => {
    const emptyNoteCard = parseGrammarCard(
      {
        meaning: "她读了那本书。",
        parts: [
          {
            kind: "token",
            id: "t1",
            text: "She",
            role: "subj",
            antecedentIndex: 1,
            note: "主语说明。",
          },
          { kind: "token", id: "t2", text: "read", role: "pred", note: "" },
          {
            kind: "clause",
            id: "c1",
            badge: "定语从句",
            items: [
              { kind: "connector", id: "cn1", text: "that", badge: "关系代词", note: "   " },
              { kind: "gap", id: "g1", index: 1, note: "" },
            ],
          },
          { kind: "punct", text: "." },
        ],
        recombination: "空说明成分回归测试。",
      },
      "She read that.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: emptyNoteCard, theme: "oxford-navy" }));
    });

    const sentBody = container.querySelector<HTMLElement>(".sent-body");
    const t1 = container.querySelector<HTMLElement>('[data-tok-id="t1"]');
    const t2 = container.querySelector<HTMLElement>('[data-tok-id="t2"]');
    const cn1 = container.querySelector<HTMLElement>('[data-tok-id="cn1"]');
    const g1 = container.querySelector<HTMLElement>('[data-tok-id="g1"]');
    expect(sentBody).not.toBeNull();
    expect(t1).not.toBeNull();
    expect(t2).not.toBeNull();
    expect(cn1).not.toBeNull();
    expect(g1).not.toBeNull();
    if (!sentBody || !t1 || !t2 || !cn1 || !g1) {
      return;
    }

    expect(t1.getAttribute("data-has-note")).toBe("true");
    expect(t2.getAttribute("data-has-note")).toBeNull();
    expect(t2.classList.contains("no-note")).toBe(true);
    expect(cn1.classList.contains("conn-interactive")).toBe(false);
    expect(g1.classList.contains("no-note")).toBe(true);

    for (const emptyEl of [t2, cn1, g1]) {
      act(() => {
        emptyEl.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
      });
      expect(sentBody.classList.contains("has-focus")).toBe(false);
      expect(container.querySelector("[data-constituent-popover]")).toBeNull();

      act(() => {
        emptyEl.click();
      });
      expect(sentBody.classList.contains("has-focus")).toBe(false);
      expect(container.querySelector("[data-constituent-popover]")).toBeNull();
    }

    act(() => {
      t1.click();
    });
    expect(container.querySelector("[data-constituent-popover]")?.getAttribute("data-locked")).toBe(
      "true",
    );
    expect(container.querySelector("[data-constituent-popover]")?.textContent).toContain("She");

    for (const emptyEl of [t2, cn1, g1]) {
      act(() => {
        emptyEl.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
      });
      const popover = container.querySelector<HTMLElement>("[data-constituent-popover]");
      expect(popover?.getAttribute("data-locked")).toBe("true");
      expect(popover?.textContent).toContain("She");
      expect(t1.classList.contains("is-focused")).toBe(true);
    }

    for (const emptyEl of [t2, cn1, g1]) {
      if (!container.querySelector("[data-constituent-popover]")) {
        act(() => {
          t1.click();
        });
      }
      expect(container.querySelector("[data-constituent-popover]")?.getAttribute("data-locked")).toBe(
        "true",
      );

      act(() => {
        emptyEl.click();
      });
      expect(container.querySelector("[data-constituent-popover]")).toBeNull();
      expect(sentBody.classList.contains("has-focus")).toBe(false);
    }
  });

  it("renders └─ for every nested clause (depth > 1) in the pattern tree even when followed by another top-level clause", () => {
    const nestedTreeCard = parseGrammarCard(
      {
        meaning: "测试多层从句树形符号。",
        parts: [
          { kind: "token", id: "t1", text: "We", role: "subj", note: "主语。" },
          { kind: "token", id: "t2", text: "saw", role: "pred", note: "谓语。" },
          { kind: "token", id: "t3", text: "issues", role: "obj", note: "宾语。" },
          {
            kind: "clause",
            id: "c1",
            badge: "宾语补足语",
            items: [
              { kind: "sub-token", id: "t4", text: "surfacing", role: "pred", note: "补语。" },
              {
                kind: "clause",
                id: "c2",
                badge: "比较状语从句",
                items: [
                  { kind: "sub-token", id: "t5", text: "teams", role: "subj", note: "子句主语。" },
                  { kind: "sub-token", id: "t6", text: "patch", role: "pred", note: "子句谓语。" },
                  { kind: "sub-token", id: "t7", text: "them", role: "obj", note: "子句宾语。" },
                ],
              },
            ],
          },
          {
            kind: "clause",
            id: "c3",
            badge: "独立主格",
            items: [
              { kind: "sub-token", id: "t8", text: "much", role: "subj", note: "主语。" },
              {
                kind: "clause",
                id: "c4",
                badge: "定语从句",
                items: [
                  { kind: "sub-token", id: "t9", text: "systems", role: "subj", note: "子句主语。" },
                  { kind: "sub-token", id: "t10", text: "rely on", role: "pred", note: "子句谓语。" },
                ],
              },
            ],
          },
          { kind: "punct", text: "." },
        ],
        recombination: "We saw issues.",
        caveatNote: null,
        bookRef: null,
      },
      "We saw issues surfacing teams patch them much systems rely on.",
    );

    act(() => {
      root.render(createElement(UnifiedCard, { card: nestedTreeCard, theme: "oxford-navy" }));
    });

    const branches = Array.from(container.querySelectorAll(".pattern-clause-row")).map((row) => ({
      id: row.getAttribute("data-pattern-clause"),
      branch: row.querySelector(".pattern-tree-branch")?.textContent,
    }));

    expect(branches).toEqual([
      { id: "c1", branch: "├─" },
      { id: "c2", branch: "└─" },
      { id: "c3", branch: "├─" },
      { id: "c4", branch: "└─" },
    ]);
  });

  it("caps pattern-tree indentation at depth 5 and 6 so deep nested clauses stay legible", () => {
    let deepClause: Record<string, unknown> = {
      kind: "clause",
      id: "c6",
      badge: "L6",
      items: [{ kind: "sub-token", id: "t6", text: "regret", role: "pred", note: "n" }],
    };
    for (let level = 5; level >= 1; level -= 1) {
      deepClause = {
        kind: "clause",
        id: `c${level}`,
        badge: `L${level}`,
        items: [deepClause],
      };
    }

    const card = parseGrammarCard(
      {
        meaning: "六层嵌套缩进封顶测试。",
        parts: [deepClause, { kind: "punct", text: "." }],
        recombination: "六层嵌套。",
      },
      "Deep nested test.",
    );
    expect(card.kind).toBe("structured");

    act(() => {
      root.render(createElement(UnifiedCard, { card, theme: "editorial-slate" }));
    });

    const paddings = Array.from(container.querySelectorAll(".pattern-clause-row")).map((row) => ({
      id: row.getAttribute("data-pattern-clause"),
      paddingLeft: (row as HTMLElement).style.paddingLeft,
    }));

    expect(paddings).toEqual([
      { id: "c1", paddingLeft: "" },
      { id: "c2", paddingLeft: "20px" },
      { id: "c3", paddingLeft: "34px" },
      { id: "c4", paddingLeft: "48px" },
      { id: "c5", paddingLeft: "62px" },
      { id: "c6", paddingLeft: "62px" },
    ]);
  });

  it("exposes role=button and tabIndex=0 on interactive tokens and opens popover via Enter and Space", () => {
    const card = parseGrammarCard(
      {
        meaning: "测试键盘激活。",
        parts: [
          { kind: "token", id: "t1", text: "The book", role: "subj", antecedentIndex: 1, note: "主句主语。" },
          { kind: "token", id: "t2", text: "fell", role: "pred", note: "" },
          {
            kind: "clause",
            id: "c1",
            badge: "让步",
            items: [
              { kind: "connector", id: "t3", text: "though", badge: "连词", note: "让步连词。" },
              { kind: "gap", id: "g1", index: 1, note: "空位说明。" },
            ],
          },
          { kind: "punct", text: "." },
        ],
        recombination: "The book fell.",
      },
      "The book fell though.",
    );
    expect(card.kind).toBe("structured");

    act(() => {
      root.render(createElement(UnifiedCard, { card, theme: "oxford-navy" }));
    });

    const interactiveTok = container.querySelector<HTMLElement>('[data-tok-id="t1"]');
    const plainTok = container.querySelector<HTMLElement>('[data-tok-id="t2"]');
    const connectorTok = container.querySelector<HTMLElement>('[data-tok-id="t3"]');
    const gapTok = container.querySelector<HTMLElement>('[data-tok-id="g1"]');

    expect(interactiveTok?.getAttribute("role")).toBe("button");
    expect(interactiveTok?.tabIndex).toBe(0);
    expect(plainTok?.getAttribute("role")).toBeNull();
    expect(plainTok?.getAttribute("tabindex")).toBeNull();
    expect(connectorTok?.tabIndex).toBe(0);
    expect(gapTok?.tabIndex).toBe(0);

    expect(container.querySelector('[data-constituent-popover="true"]')).toBeNull();

    act(() => {
      interactiveTok?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    });
    const popoverAfterEnter = container.querySelector<HTMLElement>('[data-constituent-popover="true"]');
    expect(popoverAfterEnter).not.toBeNull();
    expect(popoverAfterEnter?.dataset.locked).toBe("true");
    expect(popoverAfterEnter?.textContent).toContain("主句主语。");

    act(() => {
      interactiveTok?.dispatchEvent(new KeyboardEvent("keydown", { key: " ", bubbles: true }));
    });
    expect(container.querySelector('[data-constituent-popover="true"]')).toBeNull();

    act(() => {
      gapTok?.dispatchEvent(new KeyboardEvent("keydown", { key: " ", bubbles: true }));
    });
    expect(container.querySelector('[data-constituent-popover="true"]')?.textContent).toContain("空位说明。");

    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(container.querySelector('[data-constituent-popover="true"]')).toBeNull();
  });

  it("exposes aria-pressed, aria-expanded, aria-describedby, and restores focus to triggering token on Escape or close button", () => {
    const card = parseGrammarCard(
      JSON.stringify({
        sourceText: "The book that she read was good.",
        meaning: "她读的那本书很好。",
        recombination: "主干 + 关系从句。",
        parts: [
          {
            kind: "token",
            id: "t1",
            text: "The book",
            role: "subj",
            antecedentIndex: 1,
            note: "主句主语。",
          },
          {
            kind: "clause",
            id: "c1",
            badge: "关系从句",
            connector: "that",
            omittedHint: "(which)",
            items: [
              { kind: "sub-token", id: "t2", text: "she", role: "subj", note: "从句主语。" },
              { kind: "sub-token", id: "t3", text: "read", role: "pred", note: "从句谓语。" },
              { kind: "gap", id: "g1", index: 1, note: "空位回指。" },
            ],
          },
          { kind: "token", id: "t4", text: "was good", role: "pred", note: "主句谓语。" },
          { kind: "punct", text: "." },
        ],
      }),
      "The book that she read was good.",
    );
    expect(card.kind).toBe("structured");

    act(() => {
      root.render(createElement(UnifiedCard, { card, theme: "oxford-navy" }));
    });

    const foldAllBtn = container.querySelector<HTMLButtonElement>('[data-action="fold-all"]');
    const linebreakBtn = container.querySelector<HTMLButtonElement>('[data-action="toggle-linebreak"]');
    const gapBtn = container.querySelector<HTMLButtonElement>('[data-action="toggle-gap"]');
    const omittedBtn = container.querySelector<HTMLButtonElement>('[data-action="toggle-omitted"]');
    expect(foldAllBtn?.getAttribute("aria-pressed")).toBe("false");
    expect(linebreakBtn?.getAttribute("aria-pressed")).toBe("false");
    expect(gapBtn?.getAttribute("aria-pressed")).toBe("true");
    expect(omittedBtn?.getAttribute("aria-pressed")).toBe("false");

    act(() => {
      omittedBtn?.click();
    });
    expect(omittedBtn?.getAttribute("aria-pressed")).toBe("true");

    const clauseBadge = container.querySelector<HTMLButtonElement>('.clause-badge[data-fold-clause="c1"]');
    expect(clauseBadge?.getAttribute("aria-expanded")).toBe("true");
    act(() => {
      clauseBadge?.click();
    });
    const foldPill = container.querySelector<HTMLButtonElement>('.fold-pill[data-fold-clause="c1"]');
    expect(foldPill?.getAttribute("aria-expanded")).toBe("false");
    act(() => {
      foldPill?.click();
    });
    expect(
      container.querySelector<HTMLButtonElement>('.clause-badge[data-fold-clause="c1"]')?.getAttribute("aria-expanded"),
    ).toBe("true");

    const patternRow = container.querySelector<HTMLButtonElement>('[data-pattern-clause="c1"]');
    expect(patternRow?.getAttribute("aria-pressed")).toBe("false");
    act(() => {
      patternRow?.click();
    });
    expect(patternRow?.getAttribute("aria-pressed")).toBe("true");

    const interactiveTok = container.querySelector<HTMLElement>('[data-tok-id="t1"]');
    expect(interactiveTok?.getAttribute("aria-expanded")).toBe("false");
    expect(interactiveTok?.getAttribute("aria-describedby")).toBeNull();

    act(() => {
      interactiveTok?.click();
    });
    const popover = container.querySelector<HTMLElement>('[data-constituent-popover="true"]');
    expect(popover).not.toBeNull();
    expect(popover?.id).toBeTruthy();
    expect(interactiveTok?.getAttribute("aria-expanded")).toBe("true");
    expect(interactiveTok?.getAttribute("aria-describedby")).toBe(popover?.id);

    const closeBtn = popover?.querySelector<HTMLButtonElement>(".popover-close");
    expect(closeBtn).not.toBeNull();
    closeBtn?.focus();
    expect(document.activeElement).toBe(closeBtn);
    act(() => {
      closeBtn?.click();
    });
    expect(container.querySelector('[data-constituent-popover="true"]')).toBeNull();
    expect(document.activeElement).toBe(interactiveTok);
    expect(interactiveTok?.getAttribute("aria-expanded")).toBe("false");

    act(() => {
      interactiveTok?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    });
    const closeBtn2 = container.querySelector<HTMLButtonElement>(".popover-close");
    closeBtn2?.focus();
    expect(document.activeElement).toBe(closeBtn2);
    act(() => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(container.querySelector('[data-constituent-popover="true"]')).toBeNull();
    expect(document.activeElement).toBe(interactiveTok);
  });

  it("renders zero dual-parse chrome for unambiguous sentences and toggles primary/alternative views with state reset", () => {
    const unambiguous = parseGrammarCard(
      {
        sourceText: "Cats sleep.",
        meaning: "猫睡觉。",
        sentencePattern: "S+V",
        ambiguityNote: null,
        parts: [
          { kind: "token", id: "t1", text: "Cats", role: "subj", note: "主语" },
          { kind: "token", id: "t2", text: "sleep", role: "pred", note: "谓语" },
          { kind: "punct", text: "." },
        ],
        recombination: "主谓。",
      },
      "Cats sleep.",
    );
    expect(unambiguous.kind).toBe("structured");

    act(() => {
      root.render(createElement(UnifiedCard, { card: unambiguous, theme: "oxford-navy" }));
    });
    expect(container.querySelector(".dual-parse-seg")).toBeNull();
    expect(container.querySelector(".dual-parse-banner")).toBeNull();
    expect(container.querySelector('[data-action="generate-alternative"]')).toBeNull();

    const ambiguous = parseGrammarCard(
      {
        sourceText: "I saw the man with the telescope.",
        meaning: "我用望远镜看见了那个男人。",
        sentencePattern: "S+V+O",
        ambiguityNote: "with the telescope 存在附着歧义。",
        parts: [
          { kind: "token", id: "t1", text: "I", role: "subj", note: "主语" },
          { kind: "token", id: "t2", text: "saw", role: "pred", note: "谓语" },
          { kind: "token", id: "t3", text: "the man", role: "obj", note: "宾语" },
          {
            kind: "clause",
            id: "c1",
            badge: "方式状语",
            items: [{ kind: "sub-token", id: "st1", text: "with the telescope", role: "mod", note: "修饰 saw" }],
          },
          { kind: "punct", text: "." },
        ],
        recombination: "主谓宾 + 方式状语。",
      },
      "I saw the man with the telescope.",
    );
    expect(ambiguous.kind).toBe("structured");

    const altState = {
      kind: "ready" as const,
      cached: false,
      latencyMs: 120,
      result: {
        hasAlternative: true,
        explanation: "with the telescope 可作后置定语修饰 the man。",
        alternative: {
          label: "后置定语",
          meaning: "我看见了那个拿着望远镜的男人。",
          sentencePattern: "S+V+O+C" as const,
          parts: [
            { kind: "token" as const, id: "at1" as never, text: "I", role: "subj" as const, note: "主语" },
            { kind: "token" as const, id: "at2" as never, text: "saw", role: "pred" as const, note: "谓语" },
            { kind: "token" as const, id: "at3" as never, text: "the man", role: "obj" as const, note: "宾语" },
            {
              kind: "clause" as const,
              id: "ac1" as never,
              badge: "后置定语",
              items: [
                {
                  kind: "sub-token" as const,
                  id: "ast1" as never,
                  text: "with the telescope",
                  role: "comp" as const,
                  note: "修饰 the man",
                },
              ],
            },
            { kind: "punct" as const, text: "." },
          ],
          recombination: "宾语 + 后置定语。",
        },
      },
    };

    act(() => {
      root.render(
        createElement(UnifiedCard, {
          card: ambiguous,
          theme: "oxford-navy",
          alternativeState: altState,
        }),
      );
    });

    const primaryBtn = container.querySelector<HTMLButtonElement>('[data-parse-view="primary"]');
    const altBtn = container.querySelector<HTMLButtonElement>('[data-parse-view="alternative"]');
    expect(primaryBtn?.getAttribute("aria-pressed")).toBe("true");
    expect(altBtn?.getAttribute("aria-pressed")).toBe("false");

    // Lock a constituent popover and fold a clause before toggling
    act(() => {
      container.querySelector<HTMLElement>('[data-tok-id="t1"]')?.click();
      container.querySelector<HTMLButtonElement>('.clause-badge[data-fold-clause="c1"]')?.click();
    });
    expect(container.querySelector('[data-constituent-popover="true"]')).not.toBeNull();
    expect(container.querySelector('.fold-pill[data-fold-clause="c1"]')).not.toBeNull();

    // Switch to alternative view -> resets popover & fold state and swaps displayed tree/meaning
    act(() => {
      altBtn?.click();
    });
    expect(primaryBtn?.getAttribute("aria-pressed")).toBe("false");
    expect(altBtn?.getAttribute("aria-pressed")).toBe("true");
    expect(container.querySelector('[data-constituent-popover="true"]')).toBeNull();
    expect(container.querySelector(".translation-box")?.textContent).toBe("我看见了那个拿着望远镜的男人。");
    expect(container.querySelector('[data-contrast="pattern-shift"]')?.textContent).toContain("S+V+O → S+V+O+C");
    expect(container.querySelector('[data-contrast="badge-delta"]')?.textContent).toContain("方式状语 → 后置定语");
  });
});
