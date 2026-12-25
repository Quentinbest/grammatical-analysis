import { UI_COPY } from "../../domain/copy.ts";
import type { StructuredGrammarCard } from "../../domain/types.ts";

export interface FidelityWarningBannerProps {
  readonly card: StructuredGrammarCard;
  readonly onRepair?: (card: StructuredGrammarCard) => void;
}

export function FidelityWarningBanner({ card, onRepair }: FidelityWarningBannerProps) {
  const fidelity = card.fidelity;
  if (!fidelity || fidelity.ok) {
    return null;
  }

  return (
    <div
      className="fidelity-warning-banner"
      role="status"
      aria-label={UI_COPY.a11y.surfaceFidelityWarning}
      style={{
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        gap: "10px",
        padding: "8px 12px",
        marginBottom: "10px",
        borderRadius: "8px",
        border: "1px solid var(--border-subtle)",
        background: "color-mix(in srgb, var(--accent-warn, #d97706) 12%, transparent)",
        fontSize: "12px",
      }}
    >
      <span>
        <strong>原文一致性提示：</strong>
        {fidelity.summary || "模型输出与原句存在词项差异"}
      </span>
      {onRepair ? (
        <button
          type="button"
          className="app-btn"
          onClick={() => onRepair(card)}
        >
          修复原文
        </button>
      ) : null}
    </div>
  );
}
