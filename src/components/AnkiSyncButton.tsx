import { UI_COPY } from "../domain/copy.ts";
import { useAnkiQuickSync } from "../hooks/useAnkiQuickSync.ts";

export interface AnkiSyncButtonProps {
  readonly word: string;
  readonly scopeKey?: string;
  readonly disabled?: boolean;
  readonly compact?: boolean;
  readonly className?: string;
}

export function AnkiSyncButton({
  word,
  scopeKey,
  disabled = false,
  compact = false,
  className = "",
}: AnkiSyncButtonProps) {
  const { state, sync } = useAnkiQuickSync(word, { scopeKey, disabled });

  const label =
    state.kind === "syncing"
      ? "同步中…"
      : state.kind === "synced"
        ? "✓ Anki"
        : state.kind === "error"
          ? "重试 Anki"
          : "+ Anki";

  const statusClass =
    state.kind === "synced"
      ? " is-synced"
      : state.kind === "error"
        ? " is-error"
        : "";

  const classes = [
    "anki-quick-sync-btn",
    compact ? "is-compact" : "",
    statusClass.trim(),
    className,
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <button
      type="button"
      className={classes}
      data-testid="anki-quick-sync-btn"
      data-anki-sync-state={state.kind}
      disabled={disabled || state.kind === "syncing"}
      aria-label={UI_COPY.a11y.syncWordToAnki(word)}
      title={state.message ?? "一键同步到 Anki"}
      onClick={(event) => {
        event.stopPropagation();
        void sync();
      }}
    >
      {label}
    </button>
  );
}
