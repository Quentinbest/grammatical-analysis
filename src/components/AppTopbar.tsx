import type { FormEvent, RefObject } from "react";
import { UI_COPY } from "../domain/copy.ts";
import { handleRovingKeyDown } from "../domain/rovingFocus.ts";
import type { SelectionMode } from "../domain/wordLookup.ts";

export interface AppTopbarProps {
  readonly activeView: SelectionMode;
  readonly onChangeView: (view: SelectionMode) => void;
  readonly inputRef?: RefObject<HTMLInputElement | null>;
  readonly sentence: string;
  readonly onChangeSentence: (value: string) => void;
  readonly wordQuery: string;
  readonly onChangeWordQuery: (value: string) => void;
  readonly isWordStreaming: boolean;
  readonly isGrammarStreaming: boolean;
  readonly canAnalyzeGrammar: boolean;
  readonly onSubmit: (event: FormEvent) => void;
  readonly onCancelWord: () => void;
  readonly onCancelGrammar: () => void;
  readonly flashcardDueCount?: number;
  readonly onOpenFlashcardReview?: () => void;
}

export function AppTopbar({
  activeView,
  onChangeView,
  inputRef,
  sentence,
  onChangeSentence,
  wordQuery,
  onChangeWordQuery,
  isWordStreaming,
  isGrammarStreaming,
  canAnalyzeGrammar,
  onSubmit,
  onCancelWord,
  onCancelGrammar,
  flashcardDueCount = 0,
  onOpenFlashcardReview,
}: AppTopbarProps) {
  return (
    <header className="app-topbar" data-tauri-drag-region>
      <div className="topbar-mode-row" data-tauri-drag-region>
        <div
          className="mode-segmented"
          role="tablist"
          aria-label={UI_COPY.a11y.workspaceMode}
          onKeyDown={(e) => handleRovingKeyDown(e.currentTarget, e, '[role="tab"]:not(:disabled)', "horizontal", true)}
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeView === "grammar"}
            className={`mode-tab-btn${activeView === "grammar" ? " active" : ""}`}
            title="句型分析 (Cmd+1)"
            onClick={() => onChangeView("grammar")}
          >
            句型分析
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeView === "word"}
            className={`mode-tab-btn${activeView === "word" ? " active" : ""}`}
            title="词语释义 (Cmd+2)"
            onClick={() => onChangeView("word")}
          >
            词语释义
          </button>
        </div>
        {onOpenFlashcardReview ? (
          <button
            type="button"
            className="topbar-flashcard-btn"
            aria-label={UI_COPY.a11y.openFlashcardReview}
            title="打开义项闪卡复习窗口"
            onClick={onOpenFlashcardReview}
          >
            <span>闪卡复习</span>
            {flashcardDueCount > 0 ? (
              <span className="topbar-flashcard-badge">{flashcardDueCount}</span>
            ) : null}
          </button>
        ) : null}
      </div>
      <form className="topbar-input-row" onSubmit={onSubmit}>
        <input
          ref={inputRef}
          type="text"
          className="sentence-input"
          value={activeView === "word" ? wordQuery : sentence}
          onChange={(e) =>
            activeView === "word"
              ? onChangeWordQuery(e.target.value)
              : onChangeSentence(e.target.value)
          }
          placeholder={
            activeView === "word"
              ? "输入英文单词或短语查词..."
              : UI_COPY.sentenceInputPlaceholder
          }
          aria-label={
            activeView === "word"
              ? UI_COPY.a11y.wordLookupInput
              : UI_COPY.a11y.sentenceAnalyzeInput
          }
        />
        {activeView === "word" ? (
          isWordStreaming ? (
            <button type="button" className="app-btn" onClick={onCancelWord}>
              {UI_COPY.cancel}
            </button>
          ) : (
            <button
              type="submit"
              className="app-btn primary"
              disabled={wordQuery.trim().length === 0}
            >
              查词
            </button>
          )
        ) : isGrammarStreaming ? (
          <button type="button" className="app-btn" onClick={onCancelGrammar}>
            {UI_COPY.cancel}
          </button>
        ) : (
          <button type="submit" className="app-btn primary" disabled={!canAnalyzeGrammar}>
            {UI_COPY.analyze}
          </button>
        )}
      </form>
    </header>
  );
}
