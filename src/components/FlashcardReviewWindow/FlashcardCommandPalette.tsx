import { UI_COPY } from "../../domain/copy.ts";
import type { FlashcardRatingMode } from "../../domain/flashcard.ts";

export interface FlashcardCommandPaletteProps {
  readonly isOpen: boolean;
  readonly ratingMode: FlashcardRatingMode;
  readonly telemetryOpen: boolean;
  readonly canEditMeaning: boolean;
  readonly canSuspend: boolean;
  readonly canUndo: boolean;
  readonly canPrev: boolean;
  readonly canNext: boolean;
  readonly onClose: () => void;
  readonly onToggleTelemetry: () => void;
  readonly onEditMeaning: () => void;
  readonly onToggleRatingMode: () => void;
  readonly onSuspendCard: () => void;
  readonly onUndo: () => void;
  readonly onPrevCard: () => void;
  readonly onNextCard: () => void;
}

export function FlashcardCommandPalette({
  isOpen,
  ratingMode,
  telemetryOpen,
  canEditMeaning,
  canSuspend,
  canUndo,
  canPrev,
  canNext,
  onClose,
  onToggleTelemetry,
  onEditMeaning,
  onToggleRatingMode,
  onSuspendCard,
  onUndo,
  onPrevCard,
  onNextCard,
}: FlashcardCommandPaletteProps) {
  if (!isOpen) return null;

  const runAndClose = (fn: () => void) => {
    fn();
    onClose();
  };

  return (
    <div
      className="fc-palette-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={UI_COPY.a11y.flashcardCommandPalette}
      onClick={onClose}
    >
      <div className="fc-palette-card" onClick={(e) => e.stopPropagation()}>
        <div className="fc-palette-header">
          <span>快捷命令</span>
          <button
            type="button"
            className="fc-ghost-btn"
            aria-label={UI_COPY.a11y.closeCommandPalette}
            onClick={onClose}
          >
            Esc
          </button>
        </div>

        <div className="fc-palette-list">
          <button
            type="button"
            className="fc-palette-item"
            onClick={() => runAndClose(onToggleTelemetry)}
          >
            <span>{telemetryOpen ? "收起 FSRS-6 记忆曲线" : "展开 FSRS-6 记忆曲线"}</span>
            <kbd className="fc-kbd">I</kbd>
          </button>

          <button
            type="button"
            className="fc-palette-item"
            disabled={!canEditMeaning}
            onClick={() => runAndClose(onEditMeaning)}
          >
            <span>原地编辑当前语境释义</span>
            <kbd className="fc-kbd">E</kbd>
          </button>

          <button
            type="button"
            className="fc-palette-item"
            onClick={() => runAndClose(onToggleRatingMode)}
          >
            <span>
              切换评分模式（当前：{ratingMode === "4-key" ? "4 键 Anki" : "2 键 Mochi"} →{" "}
              {ratingMode === "4-key" ? "2 键 Mochi" : "4 键 Anki"}）
            </span>
            <kbd className="fc-kbd">模式</kbd>
          </button>

          <button
            type="button"
            className="fc-palette-item"
            disabled={!canSuspend}
            onClick={() => runAndClose(onSuspendCard)}
          >
            <span>暂停当前义项卡（不再进入复习队列）</span>
            <kbd className="fc-kbd">S</kbd>
          </button>

          <button
            type="button"
            className="fc-palette-item"
            disabled={!canPrev}
            onClick={() => runAndClose(onPrevCard)}
          >
            <span>倒退到前一个词汇</span>
            <kbd className="fc-kbd">← / [</kbd>
          </button>

          <button
            type="button"
            className="fc-palette-item"
            disabled={!canNext}
            onClick={() => runAndClose(onNextCard)}
          >
            <span>跳到下一个词汇</span>
            <kbd className="fc-kbd">→ / ]</kbd>
          </button>

          <button
            type="button"
            className="fc-palette-item"
            disabled={!canUndo}
            onClick={() => runAndClose(onUndo)}
          >
            <span>撤销上一张评分</span>
            <kbd className="fc-kbd">Z</kbd>
          </button>
        </div>
      </div>
    </div>
  );
}
