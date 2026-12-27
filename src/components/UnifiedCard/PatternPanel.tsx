import { Fragment } from "react";
import {
  type FoldedClauses,
  type SentencePatternSummary,
  isClauseFolded,
} from "../../domain/cardViewModel.ts";
import { UI_COPY } from "../../domain/copy.ts";
import type {
  BasicSentencePattern,
  ClauseId,
  StructuredGrammarCard,
} from "../../domain/types.ts";

export interface PatternPanelProps {
  readonly card: StructuredGrammarCard;
  readonly patternSummary: SentencePatternSummary;
  readonly foldedClauses: FoldedClauses;
  readonly highlightedClauseId: ClauseId | null;
  readonly collapsed: boolean;
  readonly onToggleCollapsed: () => void;
  readonly onSelectClause: (clauseId: ClauseId) => void;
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

export function PatternPanel({
  card,
  patternSummary,
  foldedClauses,
  highlightedClauseId,
  collapsed,
  onToggleCollapsed,
  onSelectClause,
}: PatternPanelProps) {
  return (
    <section className="pattern-panel" aria-label={UI_COPY.a11y.patternBreakdown}>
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
            aria-expanded={!collapsed}
            onClick={onToggleCollapsed}
          >
            {collapsed
              ? `展开 ${patternSummary.clauses.length} 个从句`
              : "收起从句"}
          </button>
        ) : null}
      </div>
      {patternSummary.clauses.length > 0 && !collapsed ? (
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
                aria-pressed={isHighlighted}
                style={
                  clause.depth > 1
                    ? { paddingLeft: `${Math.min(clause.depth - 1, 4) * 14 + 6}px` }
                    : undefined
                }
                onClick={() => onSelectClause(clause.clauseId)}
              >
                <span className="pattern-tree-branch" aria-hidden="true">
                  {clause.depth > 1 || isLast ? "└─" : "├─"}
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
  );
}
