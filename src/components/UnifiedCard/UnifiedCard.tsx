import { Fragment, useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import {
  type FoldedClauses,
  areAllClausesFolded,
  createEmptyFoldState,
  deriveSentencePatternSummary,
  findTokenNote,
  hasFoldableClauses,
  hasGapSlots,
  hasLineBreakTargets,
  hasOmittedHints,
  hasVisibleGapSlots,
  isClauseFolded,
  isTokenVisible,
  setAllClausesFolded,
  shouldBreakBeforePart,
  shouldDrawGapArc,
  toggleClauseFold,
  unfoldClausePath,
} from "../../domain/cardViewModel.ts";
import {
  type BasicSentencePattern,
  type CardTheme,
  type ClauseGroup,
  type ClauseId,
  type ClauseItem,
  DEFAULT_THEME,
  type FallbackGrammarCard,
  type GapIndex,
  type GrammarCard,
  type InlineConnector,
  type MainToken,
  type StructuredGrammarCard,
  type SubToken,
  type SyntacticRole,
  type TokenId,
} from "../../domain/types.ts";
import "../../styles/tokens.css";

export interface UnifiedCardProps {
  readonly card: GrammarCard;
  readonly theme?: CardTheme;
  readonly compact?: boolean;
  readonly onSpeak?: (sourceText: string) => void;
}

interface TraceArc {
  readonly key: string;
  readonly index: GapIndex;
  readonly d: string;
}

interface TraceColors {
  readonly 1: string;
  readonly 2: string;
  readonly 3: string;
}

const DEFAULT_TRACE_COLORS: TraceColors = {
  1: "#3b82f6",
  2: "#10b981",
  3: "#f59e0b",
};

function gapIndexClass(index: GapIndex): string {
  switch (index) {
    case 1:
      return "";
    case 2:
      return "idx-2";
    case 3:
      return "idx-3";
    default: {
      const _exhaustive: never = index;
      return _exhaustive;
    }
  }
}

function parseGapIndexAttr(raw: string | undefined): GapIndex | null {
  if (raw === "1") {
    return 1;
  }
  if (raw === "2") {
    return 2;
  }
  if (raw === "3") {
    return 3;
  }
  return null;
}

function ConnectorOvalSvg() {
  return (
    <svg viewBox="0 0 100 44" preserveAspectRatio="none" aria-hidden="true">
      <path
        d="M12,24 C8,10 34,3 60,4 C88,5 97,15 95,25 C93,36 68,41 40,40 C15,39 4,31 9,19 C13,10 38,5 68,6"
        fill="none"
        stroke="currentColor"
        strokeWidth="2.1"
        strokeLinecap="round"
      />
    </svg>
  );
}

function AudioIcon() {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.9"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
      <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
    </svg>
  );
}

function microSubClassForRole(role: SyntacticRole): string {
  switch (role) {
    case "subj":
    case "pred":
    case "obj":
    case "comp":
      return role;
    case "mod":
      return "muted";
    default: {
      const _exhaustive: never = role;
      return _exhaustive;
    }
  }
}

function CardLegend() {
  const items = [
    { key: "S", keyClass: "k-s", label: "主语", roleClass: "leg-subj" },
    { key: "V", keyClass: "k-v", label: "谓语", roleClass: "leg-pred" },
    { key: "O", keyClass: "k-o", label: "宾语", roleClass: "leg-obj" },
    { key: "C", keyClass: "k-c", label: "补语", roleClass: "leg-comp" },
  ] as const;

  return (
    <div className="legend">
      {items.map((item) => (
        <span key={item.key} className="leg-item">
          <kbd className={`leg-key ${item.keyClass}`}>{item.key}</kbd>
          <span className={`leg-label ${item.roleClass}`}>{item.label}</span>
        </span>
      ))}
    </div>
  );
}

function PatternFormula({ pattern }: { readonly pattern: BasicSentencePattern }) {
  const parts = pattern.split("+");
  return (
    <span className="formula-tokens" aria-label={pattern}>
      {parts.map((symbol, index) => (
        <Fragment key={`${symbol}-${index}`}>
          {index > 0 ? (
            <span className="formula-plus" aria-hidden="true">
              +
            </span>
          ) : null}
          <span className={`ftok f-${symbol}`}>{symbol}</span>
        </Fragment>
      ))}
    </span>
  );
}

function FallbackCardView({
  card,
  theme,
  compact,
}: {
  readonly card: FallbackGrammarCard;
  readonly theme: CardTheme;
  readonly compact: boolean;
}) {
  return (
    <article
      className="unified-card fallback-card"
      data-card-theme={theme}
      data-compact={compact ? "true" : undefined}
      data-card-kind="fallback"
    >
      <p className="fallback-source">{card.sourceText}</p>
      {card.meaning.trim().length > 0 ? (
        <div className="translation-box">{card.meaning}</div>
      ) : null}
      <div className="caveat-strip" role="status">
        结构化解析降级：{card.parseError}
      </div>
      {card.rawText.trim().length > 0 ? (
        <pre className="fallback-raw">{card.rawText}</pre>
      ) : null}
    </article>
  );
}

function StructuredCardView({
  card,
  theme,
  compact,
  onSpeak,
}: {
  readonly card: StructuredGrammarCard;
  readonly theme: CardTheme;
  readonly compact: boolean;
  readonly onSpeak?: (sourceText: string) => void;
}) {
  const [prevCard, setPrevCard] = useState<StructuredGrammarCard>(card);
  const [foldedClauses, setFoldedClauses] = useState<FoldedClauses>(createEmptyFoldState);
  const [showGapLayer, setShowGapLayer] = useState(true);
  const [showOmitted, setShowOmitted] = useState(false);
  const [lineBreakMode, setLineBreakMode] = useState(false);
  const [selectedId, setSelectedId] = useState<TokenId | null>(null);
  const [highlightedClauseId, setHighlightedClauseId] = useState<ClauseId | null>(null);
  const [patternClausesCollapsed, setPatternClausesCollapsed] = useState(false);
  const [traceArcs, setTraceArcs] = useState<readonly TraceArc[]>([]);
  const [traceColors, setTraceColors] = useState<TraceColors>(DEFAULT_TRACE_COLORS);

  if (prevCard !== card) {
    setPrevCard(card);
    setFoldedClauses(createEmptyFoldState());
    setSelectedId(null);
    setHighlightedClauseId(null);
    setPatternClausesCollapsed(false);
    setTraceArcs([]);
  }

  const cardRef = useRef<HTMLElement | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const markerPrefix = useId().replace(/:/g, "");

  const clausesPresent = hasFoldableClauses(card);
  const lineBreakAvailable = hasLineBreakTargets(card);
  const gapsPresent = hasGapSlots(card);
  const omittedPresent = hasOmittedHints(card);
  const foldedNow = areAllClausesFolded(card, foldedClauses);
  const traceVisible = hasVisibleGapSlots(card, foldedClauses) && showGapLayer;
  const activeNote = findTokenNote(card, selectedId);
  const patternSummary = deriveSentencePatternSummary(card);

  const recomputeTraces = useCallback(() => {
    const wrap = wrapRef.current;
    const cardEl = cardRef.current;
    if (!wrap || !cardEl || !gapsPresent || !showGapLayer) {
      setTraceArcs([]);
      return;
    }

    const styles = getComputedStyle(cardEl);
    setTraceColors({
      1: styles.getPropertyValue("--gap-badge-bg").trim() || DEFAULT_TRACE_COLORS[1],
      2: styles.getPropertyValue("--gap2-badge-bg").trim() || DEFAULT_TRACE_COLORS[2],
      3: styles.getPropertyValue("--gap3-badge-bg").trim() || DEFAULT_TRACE_COLORS[3],
    });

    const wrapRect = wrap.getBoundingClientRect();
    const gapNodes = wrap.querySelectorAll<HTMLElement>("[data-gap-idx]");
    if (gapNodes.length === 0) {
      setTraceArcs([]);
      return;
    }

    const nextArcs: TraceArc[] = [];
    gapNodes.forEach((gapEl, order) => {
      const idx = parseGapIndexAttr(gapEl.dataset.gapIdx);
      if (idx === null) {
        return;
      }
      const antEl = wrap.querySelector<HTMLElement>(`[data-antecedent-idx="${idx}"]`);
      if (!antEl) {
        return;
      }
      const antRect = antEl.getBoundingClientRect();
      const gapRect = gapEl.getBoundingClientRect();
      const sameLine = Math.abs(gapRect.top - antRect.top) < 16;
      const isSelected =
        selectedId !== null &&
        (selectedId === gapEl.dataset.tokId || selectedId === antEl.dataset.tokId);

      if (!shouldDrawGapArc(sameLine, isSelected)) {
        return;
      }

      const ax = antRect.left - wrapRect.left + antRect.width / 2;
      const ay = antRect.bottom - wrapRect.top + 3;
      const gx = gapRect.left - wrapRect.left + gapRect.width / 2;
      const gy = gapRect.bottom - wrapRect.top + 3;
      const depth = sameLine ? 22 + (order % 2) * 12 : 18;
      const midX = (ax + gx) / 2;
      const ctrlY = Math.max(ay, gy) + depth;

      nextArcs.push({
        key: `${gapEl.dataset.tokId ?? order}-${idx}`,
        index: idx,
        d: `M ${gx} ${gy} Q ${midX} ${ctrlY} ${ax} ${ay}`,
      });
    });

    setTraceArcs(nextArcs);
  }, [gapsPresent, showGapLayer, selectedId]);

  useLayoutEffect(() => {
    recomputeTraces();
  }, [recomputeTraces, card, theme, compact, foldedClauses, showOmitted, lineBreakMode]);

  useEffect(() => {
    const wrap = wrapRef.current;
    if (!wrap || typeof ResizeObserver === "undefined") {
      return undefined;
    }
    const observer = new ResizeObserver(() => {
      recomputeTraces();
    });
    observer.observe(wrap);
    return () => {
      observer.disconnect();
    };
  }, [recomputeTraces]);

  const handleSelectToken = (id: TokenId) => {
    setSelectedId((prev) => (prev === id ? null : id));
  };

  const handleToggleClause = (clauseId: ClauseId) => {
    const nextFolded = toggleClauseFold(foldedClauses, clauseId);
    setFoldedClauses(nextFolded);
    if (highlightedClauseId !== null && isClauseFolded(card, highlightedClauseId, nextFolded)) {
      setHighlightedClauseId(null);
    }
    if (selectedId !== null && !isTokenVisible(card, selectedId, nextFolded, showGapLayer)) {
      setSelectedId(null);
    }
  };

  const handleToggleFoldAll = () => {
    const nextFolded = setAllClausesFolded(card, !foldedNow);
    setFoldedClauses(nextFolded);
    if (highlightedClauseId !== null && isClauseFolded(card, highlightedClauseId, nextFolded)) {
      setHighlightedClauseId(null);
    }
    if (selectedId !== null && !isTokenVisible(card, selectedId, nextFolded, showGapLayer)) {
      setSelectedId(null);
    }
  };

  const handleSelectPatternClause = (clauseId: ClauseId) => {
    const nextFolded = unfoldClausePath(card, foldedClauses, clauseId);
    if (nextFolded !== foldedClauses) {
      setFoldedClauses(nextFolded);
    }
    setHighlightedClauseId((prev) => (prev === clauseId ? null : clauseId));
  };

  const handleToggleGapLayer = () => {
    const nextShowGap = !showGapLayer;
    setShowGapLayer(nextShowGap);
    if (selectedId !== null && !isTokenVisible(card, selectedId, foldedClauses, nextShowGap)) {
      setSelectedId(null);
    }
  };

  const renderWordToken = (token: MainToken | SubToken) => {
    const isMain = token.kind === "token";
    const isSelected = selectedId === token.id;
    const subTypeClass = microSubClassForRole(token.role);
    const antIdx = token.antecedentIndex;

    return (
      <span
        key={token.id}
        className={`tok ${isMain ? "main-tok" : "sub-tok"} u-${token.role}${isSelected ? " selected" : ""}`}
        data-tok-id={token.id}
        data-antecedent-idx={antIdx !== undefined && showGapLayer ? String(antIdx) : undefined}
        onClick={() => handleSelectToken(token.id)}
      >
        {token.text}
        {antIdx !== undefined && showGapLayer ? (
          <span className={`idx-dot ${gapIndexClass(antIdx)}`}>{antIdx}</span>
        ) : null}
        {token.star ? <span className="star-sup">★</span> : null}
        {token.subLabel ? (
          <span className={`micro-sub ${subTypeClass}`}>{token.subLabel}</span>
        ) : null}
      </span>
    );
  };

  const renderInlineConnector = (connector: InlineConnector) => {
    const isSelected = selectedId === connector.id;
    return (
      <Fragment key={connector.id}>
        <span className="clause-badge conn-badge-static">
          {connector.badge}
          {connector.star ? <span className="star-sup">★</span> : null}
        </span>
        <span
          className={`conn-oval conn-interactive${isSelected ? " selected" : ""}`}
          data-tok-id={connector.id}
          onClick={() => handleSelectToken(connector.id)}
        >
          {connector.text}
          <ConnectorOvalSvg />
          {connector.subLabel ? <span className="micro-sub conn">{connector.subLabel}</span> : null}
        </span>
      </Fragment>
    );
  };

  const renderClauseItem = (item: ClauseItem, depth: number) => {
    switch (item.kind) {
      case "sub-token":
        return renderWordToken(item);
      case "gap": {
        if (!showGapLayer) {
          return null;
        }
        const idxCls = gapIndexClass(item.index);
        const isSelected = selectedId === item.id;
        return (
          <span
            key={item.id}
            className={`gap-slot ${idxCls}${isSelected ? " selected" : ""}`}
            data-tok-id={item.id}
            data-gap-idx={String(item.index)}
            onClick={() => handleSelectToken(item.id)}
          >
            □<span className={`idx-dot ${idxCls}`}>{item.index}</span>
          </span>
        );
      }
      case "connector":
        return renderInlineConnector(item);
      case "clause":
        return renderClause(item, depth + 1);
      default: {
        const _exhaustive: never = item;
        return _exhaustive;
      }
    }
  };

  const renderClause = (clause: ClauseGroup, depth = 1) => {
    if (foldedClauses.has(clause.id)) {
      return (
        <button
          key={clause.id}
          type="button"
          className={`fold-pill${depth > 1 ? " nested-fold-pill" : ""}`}
          data-fold-clause={clause.id}
          title="点击原位展开"
          onClick={() => handleToggleClause(clause.id)}
        >
          [… {clause.badge}]
        </button>
      );
    }

    const hasLeadingInlineConnector = clause.items[0]?.kind === "connector";
    const showClauseConnector = Boolean(clause.connector) && !hasLeadingInlineConnector;

    const isHighlighted = highlightedClauseId === clause.id;

    return (
      <span
        key={clause.id}
        className={`clause-box${depth > 1 ? " nested-clause" : ""}${isHighlighted ? " highlighted" : ""}`}
        data-clause-id={clause.id}
        data-clause-depth={String(depth)}
      >
        <button
          type="button"
          className="clause-badge"
          data-fold-clause={clause.id}
          title="点击折叠此从句"
          onClick={() => handleToggleClause(clause.id)}
        >
          {clause.badge}
          {clause.star ? <span className="star-sup">★</span> : null}
        </button>
        {showClauseConnector ? (
          <>
            <span className="conn-oval">
              {clause.connector}
              <ConnectorOvalSvg />
            </span>{" "}
          </>
        ) : null}
        {clause.omittedHint && showOmitted ? (
          <>
            <span className="omitted-hint">{clause.omittedHint}</span>{" "}
          </>
        ) : null}
        {clause.items.map((item, idx) => {
          const rendered = renderClauseItem(item, depth);
          if (rendered === null) {
            return null;
          }
          return (
            <Fragment key={item.id}>
              {idx > 0 ? " " : null}
              {rendered}
            </Fragment>
          );
        })}
      </span>
    );
  };

  return (
    <article
      ref={cardRef}
      className="unified-card"
      data-card-theme={theme}
      data-compact={compact ? "true" : undefined}
      data-card-kind="structured"
    >
      <div ref={wrapRef} className={`sent-wrap${traceVisible ? " has-trace" : ""}`}>
        <svg className="trace-svg" aria-hidden="true">
          <defs>
            <marker
              id={`${markerPrefix}-arr-1`}
              viewBox="0 0 10 10"
              refX="7"
              refY="5"
              markerWidth="5.5"
              markerHeight="5.5"
              orient="auto"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" fill={traceColors[1]} />
            </marker>
            <marker
              id={`${markerPrefix}-arr-2`}
              viewBox="0 0 10 10"
              refX="7"
              refY="5"
              markerWidth="5.5"
              markerHeight="5.5"
              orient="auto"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" fill={traceColors[2]} />
            </marker>
            <marker
              id={`${markerPrefix}-arr-3`}
              viewBox="0 0 10 10"
              refX="7"
              refY="5"
              markerWidth="5.5"
              markerHeight="5.5"
              orient="auto"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" fill={traceColors[3]} />
            </marker>
          </defs>
          {traceArcs.map((arc) => (
            <path
              key={arc.key}
              d={arc.d}
              fill="none"
              stroke={traceColors[arc.index]}
              strokeWidth="1.65"
              strokeDasharray="4 3.5"
              opacity="0.88"
              markerEnd={`url(#${markerPrefix}-arr-${arc.index})`}
            />
          ))}
        </svg>

        <button
          type="button"
          className="audio-btn"
          title="朗读原句"
          aria-label="朗读原句"
          onClick={() => onSpeak?.(card.sourceText)}
        >
          <AudioIcon />
        </button>

        <div className="sent-body" data-linebreak={lineBreakMode ? "true" : undefined}>
          {card.parts.map((part, idx) => {
            const leadingSpace = idx > 0 && part.kind !== "punct" ? " " : null;
            const shouldLineBreak = lineBreakMode && shouldBreakBeforePart(card.parts, idx);

            switch (part.kind) {
              case "punct":
                return <Fragment key={`punct-${idx}`}>{part.text}</Fragment>;
              case "token":
                return (
                  <Fragment key={part.id}>
                    {leadingSpace}
                    {shouldLineBreak ? <br className="sent-linebreak" /> : null}
                    {renderWordToken(part)}
                  </Fragment>
                );
              case "connector":
                return (
                  <Fragment key={part.id}>
                    {leadingSpace}
                    {shouldLineBreak ? <br className="sent-linebreak" /> : null}
                    {renderInlineConnector(part)}
                  </Fragment>
                );
              case "clause":
                return (
                  <Fragment key={part.id}>
                    {leadingSpace}
                    {shouldLineBreak ? <br className="sent-linebreak" /> : null}
                    {renderClause(part, 1)}
                  </Fragment>
                );
              default: {
                const _exhaustive: never = part;
                return _exhaustive;
              }
            }
          })}
        </div>
      </div>

      <div className="controls-row">
        <div className="ctrl-btns">
          {clausesPresent ? (
            <button
              type="button"
              className={`ctrl-btn${foldedNow ? " active" : ""}`}
              data-action="fold-all"
              onClick={handleToggleFoldAll}
            >
              {foldedNow ? "展开全部从句" : "折叠修饰看主干"}
            </button>
          ) : null}
          {lineBreakAvailable ? (
            <button
              type="button"
              className={`ctrl-btn${lineBreakMode ? " active" : ""}`}
              data-action="toggle-linebreak"
              onClick={() => setLineBreakMode((prev) => !prev)}
            >
              断句
            </button>
          ) : null}
          {gapsPresent ? (
            <button
              type="button"
              className={`ctrl-btn${showGapLayer ? " active" : ""}`}
              data-action="toggle-gap"
              onClick={handleToggleGapLayer}
            >
              空位回指
            </button>
          ) : null}
          {omittedPresent ? (
            <button
              type="button"
              className={`ctrl-btn${showOmitted ? " active" : ""}`}
              data-action="toggle-omitted"
              onClick={() => setShowOmitted((prev) => !prev)}
            >
              显隐省略词
            </button>
          ) : null}
        </div>
        <CardLegend />
      </div>

      <section className="pattern-panel" aria-label="句型结构分解">
        <div className="pattern-main-row">
          <div className="pattern-main-content">
            <span className="pattern-role-tag">
              {patternSummary.sentenceKind === "complex" ? "主干框架" : "基本句型"}
            </span>
            <PatternFormula pattern={patternSummary.mainPattern} />
            {patternSummary.mainSkeleton.length > 0 ? (
              <span className="pattern-skeleton">{patternSummary.mainSkeleton}</span>
            ) : null}
          </div>
          {patternSummary.clauses.length > 0 ? (
            <button
              type="button"
              className="pattern-toggle-btn"
              data-action="toggle-pattern-clauses"
              aria-expanded={!patternClausesCollapsed}
              onClick={() => setPatternClausesCollapsed((prev) => !prev)}
            >
              {patternClausesCollapsed
                ? `展开 ${patternSummary.clauses.length} 个从句`
                : "收起从句"}
            </button>
          ) : null}
        </div>
        {patternSummary.clauses.length > 0 && !patternClausesCollapsed ? (
          <div className="pattern-clauses">
            {patternSummary.clauses.map((clause, idx) => {
              const isLast = idx === patternSummary.clauses.length - 1;
              const isHighlighted = highlightedClauseId === clause.clauseId;
              const isRowDimmed = isClauseFolded(card, clause.clauseId, foldedClauses);
              return (
                <button
                  key={clause.clauseId}
                  type="button"
                  className={`pattern-clause-row${isRowDimmed ? " dimmed" : ""}${isHighlighted ? " active" : ""}`}
                  data-pattern-clause={clause.clauseId}
                  style={clause.depth > 1 ? { paddingLeft: `${(clause.depth - 1) * 14 + 6}px` } : undefined}
                  onClick={() => handleSelectPatternClause(clause.clauseId)}
                >
                  <span className="pattern-tree-branch" aria-hidden="true">
                    {isLast ? "└─" : "├─"}
                  </span>
                  <span className="pattern-clause-badge">{clause.badge}</span>
                  <PatternFormula pattern={clause.pattern} />
                  {clause.skeleton.length > 0 ? (
                    <span className="pattern-skeleton">{clause.skeleton}</span>
                  ) : null}
                </button>
              );
            })}
          </div>
        ) : null}
      </section>

      <div className="translation-box">{card.meaning}</div>

      <div className="inspector-box">
        <div className="inspector-head">
          <span>{activeNote ? `成分说明 · ${activeNote.title}` : "结构要点"}</span>
          {card.bookRef ? (
            <span className="book-chip">
              {card.bookRef.chapter} · {card.bookRef.section}
            </span>
          ) : null}
        </div>
        <div>{activeNote ? activeNote.note : card.recombination}</div>
        {card.caveatNote ? <div className="usage-note-strip">{card.caveatNote}</div> : null}
      </div>
    </article>
  );
}

export function UnifiedCard({
  card,
  theme = DEFAULT_THEME,
  compact = false,
  onSpeak,
}: UnifiedCardProps) {
  switch (card.kind) {
    case "structured":
      return (
        <StructuredCardView
          card={card}
          theme={theme}
          compact={compact}
          onSpeak={onSpeak}
        />
      );
    case "fallback":
      return <FallbackCardView card={card} theme={theme} compact={compact} />;
    default: {
      const _exhaustive: never = card;
      return _exhaustive;
    }
  }
}
