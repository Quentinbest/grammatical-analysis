import type { ReactNode } from "react";

export interface CardControlsBarProps {
  readonly clausesPresent: boolean;
  readonly foldedNow: boolean;
  readonly onToggleFoldAll: () => void;
  readonly lineBreakAvailable: boolean;
  readonly lineBreakMode: boolean;
  readonly onToggleLineBreak: () => void;
  readonly gapsPresent: boolean;
  readonly showGapLayer: boolean;
  readonly onToggleGapLayer: () => void;
  readonly omittedPresent: boolean;
  readonly showOmitted: boolean;
  readonly onToggleOmitted: () => void;
  readonly dualParseSlot?: ReactNode;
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

export function CardControlsBar({
  clausesPresent,
  foldedNow,
  onToggleFoldAll,
  lineBreakAvailable,
  lineBreakMode,
  onToggleLineBreak,
  gapsPresent,
  showGapLayer,
  onToggleGapLayer,
  omittedPresent,
  showOmitted,
  onToggleOmitted,
  dualParseSlot,
}: CardControlsBarProps) {
  return (
    <div className="controls-row">
      <div className="ctrl-btns">
        {clausesPresent ? (
          <button
            type="button"
            className={`ctrl-btn${foldedNow ? " active" : ""}`}
            data-action="fold-all"
            aria-pressed={foldedNow}
            onClick={onToggleFoldAll}
          >
            {foldedNow ? "展开全部从句" : "折叠修饰看主干"}
          </button>
        ) : null}
        {lineBreakAvailable ? (
          <button
            type="button"
            className={`ctrl-btn${lineBreakMode ? " active" : ""}`}
            data-action="toggle-linebreak"
            aria-pressed={lineBreakMode}
            onClick={onToggleLineBreak}
          >
            断句
          </button>
        ) : null}
        {gapsPresent ? (
          <button
            type="button"
            className={`ctrl-btn${showGapLayer ? " active" : ""}`}
            data-action="toggle-gap"
            aria-pressed={showGapLayer}
            onClick={onToggleGapLayer}
          >
            空位回指
          </button>
        ) : null}
        {omittedPresent ? (
          <button
            type="button"
            className={`ctrl-btn${showOmitted ? " active" : ""}`}
            data-action="toggle-omitted"
            aria-pressed={showOmitted}
            onClick={onToggleOmitted}
          >
            显隐省略词
          </button>
        ) : null}
        {dualParseSlot ?? null}
      </div>
      <CardLegend />
    </div>
  );
}
