import { UI_COPY } from "../../domain/copy.ts";
import { computeParseContrast } from "../../domain/dualParseViewModel.ts";
import type { ParseViewMode, StructuredGrammarCard } from "../../domain/types.ts";
import type { AlternativeParseState } from "../../hooks/useAlternativeParse.ts";
import "../../styles/UnifiedCard.css";

export interface DualParseControlsProps {
  readonly card: StructuredGrammarCard;
  readonly parseMode: ParseViewMode;
  readonly onParseModeChange: (mode: ParseViewMode) => void;
  readonly alternativeState?: AlternativeParseState;
  readonly onGenerateAlternative?: () => void;
  readonly onCancelAlternative?: () => void;
}

export function DualParseControls({
  card,
  parseMode,
  onParseModeChange,
  alternativeState,
  onGenerateAlternative,
  onCancelAlternative,
}: DualParseControlsProps) {
  const state = alternativeState ?? { kind: "idle" as const };
  const hasAmbiguity = Boolean(card.ambiguityNote && card.ambiguityNote.trim().length > 0);

  if (state.kind === "idle") {
    if (!hasAmbiguity || !onGenerateAlternative) {
      return null;
    }
    return (
      <button
        type="button"
        className="ctrl-btn dual-parse-trigger"
        data-action="generate-alternative"
        aria-label={UI_COPY.a11y.generateAlternativeParse}
        title={card.ambiguityNote ?? undefined}
        onClick={onGenerateAlternative}
      >
        生成备选解析
      </button>
    );
  }

  if (state.kind === "loading") {
    return (
      <span className="dual-parse-trigger" data-alt-state="loading">
        <span className="dual-parse-badge-muted">备选解析生成中…</span>
        {onCancelAlternative ? (
          <button
            type="button"
            className="ctrl-btn"
            data-action="cancel-alternative"
            aria-label={UI_COPY.a11y.cancelAlternativeParse}
            onClick={onCancelAlternative}
          >
            {UI_COPY.cancel}
          </button>
        ) : null}
      </span>
    );
  }

  if (state.kind === "error") {
    return onGenerateAlternative ? (
      <button
        type="button"
        className="ctrl-btn dual-parse-trigger"
        data-action="retry-alternative"
        aria-label={UI_COPY.a11y.generateAlternativeParse}
        onClick={onGenerateAlternative}
      >
        重试备选解析
      </button>
    ) : null;
  }

  if (!state.result.hasAlternative || state.result.alternative === null) {
    return (
      <span
        className="dual-parse-badge-muted"
        data-alt-state="single-parse"
        title={state.result.explanation || undefined}
      >
        单一结构
      </span>
    );
  }

  return (
    <div
      className="dual-parse-seg"
      role="group"
      aria-label={UI_COPY.a11y.parseViewToggle}
      data-parse-mode={parseMode}
    >
      <button
        type="button"
        className={`dual-parse-seg-btn${parseMode === "primary" ? " active" : ""}`}
        data-parse-view="primary"
        aria-pressed={parseMode === "primary"}
        aria-label={UI_COPY.a11y.primaryParseView}
        onClick={() => onParseModeChange("primary")}
      >
        主解析
      </button>
      <button
        type="button"
        className={`dual-parse-seg-btn${parseMode === "alternative" ? " active" : ""}`}
        data-parse-view="alternative"
        aria-pressed={parseMode === "alternative"}
        aria-label={UI_COPY.a11y.alternativeParseView}
        onClick={() => onParseModeChange("alternative")}
      >
        备选解析
      </button>
    </div>
  );
}

export interface DualParseBannerProps {
  readonly card: StructuredGrammarCard;
  readonly parseMode: ParseViewMode;
  readonly alternativeState?: AlternativeParseState;
  readonly onGenerateAlternative?: () => void;
}

export function DualParseBanner({
  card,
  parseMode,
  alternativeState,
  onGenerateAlternative,
}: DualParseBannerProps) {
  const state = alternativeState ?? { kind: "idle" as const };
  const ambiguityNote = card.ambiguityNote?.trim() ?? "";

  if (state.kind === "idle") {
    if (!ambiguityNote) {
      return null;
    }
    return (
      <div className="dual-parse-banner is-hint" data-dual-banner="ambiguity-hint">
        <span>
          <strong>结构歧义提示：</strong>
          {ambiguityNote}
        </span>
      </div>
    );
  }

  if (state.kind === "loading") {
    return null;
  }

  if (state.kind === "error") {
    return (
      <div className="dual-parse-banner is-error" role="status" data-dual-banner="error">
        <span>
          <strong>备选解析失败：</strong>
          {state.message}
        </span>
        {onGenerateAlternative ? (
          <button
            type="button"
            className="ctrl-btn"
            aria-label={UI_COPY.a11y.generateAlternativeParse}
            onClick={onGenerateAlternative}
          >
            重试
          </button>
        ) : null}
      </div>
    );
  }

  if (!state.result.hasAlternative || state.result.alternative === null) {
    if (!state.result.explanation) {
      return null;
    }
    return (
      <div className="dual-parse-banner" role="status" data-dual-banner="no-alternative">
        <span>
          <strong>已复核：</strong>
          {state.result.explanation}
        </span>
      </div>
    );
  }

  const alt = state.result.alternative;
  const contrast = computeParseContrast(card, alt);
  const showContrast = parseMode === "alternative" || contrast.patternShift !== null || contrast.badgeDelta !== null;

  if (!showContrast) {
    return null;
  }

  return (
    <div
      className="dual-parse-banner"
      role="status"
      aria-label={UI_COPY.a11y.parseContrastSummary}
      data-dual-banner="contrast"
      data-identical-structure={contrast.identicalStructure ? "true" : undefined}
    >
      <span>
        <strong>{parseMode === "alternative" ? `备选视角 · ${alt.label}` : `备选视角可用 · ${alt.label}`}</strong>
        {state.result.explanation ? `：${state.result.explanation}` : null}
      </span>
      <span className="dual-parse-contrast-chips">
        {contrast.patternShift ? (
          <span className="dual-parse-chip" data-contrast="pattern-shift">
            句型 {contrast.patternShift}
          </span>
        ) : null}
        {contrast.badgeDelta ? (
          <span className="dual-parse-chip" data-contrast="badge-delta">
            从句 {contrast.badgeDelta}
          </span>
        ) : null}
        {contrast.identicalStructure ? (
          <span className="dual-parse-chip" data-contrast="identical-structure">
            树形结构与主解析相同
          </span>
        ) : null}
      </span>
    </div>
  );
}
