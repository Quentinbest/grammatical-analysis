import { useMemo } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import { prefersReducedMotion } from "../../domain/windowAppearance.ts";
import type { WordLookupEntry } from "../../domain/wordLookup.ts";
import {
  type VocabStoryState,
  type VocabStoryWordInput,
  findMatchingWordLookup,
  parseStoryHighlights,
} from "../../hooks/useVocabStoryReview.ts";

const STORY_WORD_LIMIT = 10;

export function selectStoryWords(
  entries: readonly WordLookupEntry[],
  dueWordSet: ReadonlySet<string> = new Set(),
  limit: number = STORY_WORD_LIMIT,
): WordLookupEntry[] {
  return [...entries]
    .sort((a, b) => {
      const aDue = dueWordSet.has(a.wordLower) ? 1 : 0;
      const bDue = dueWordSet.has(b.wordLower) ? 1 : 0;
      if (aDue !== bDue) return bDue - aDue;
      if (a.lookupCount !== b.lookupCount) return b.lookupCount - a.lookupCount;
      return b.lastLookedUpAt - a.lastLookedUpAt;
    })
    .slice(0, limit);
}

export function buildStoryWordInputs(
  entries: readonly WordLookupEntry[],
  dueWordSet: ReadonlySet<string> = new Set(),
): VocabStoryWordInput[] {
  return selectStoryWords(entries, dueWordSet, STORY_WORD_LIMIT).map((item) => ({
    word: item.word,
    lemma: item.lemma,
    contextNote: item.contextNote,
    sourceSentence: item.sourceSentence,
  }));
}

export function resolveAndScrollStoryWord(
  highlightText: string,
  filtered: readonly WordLookupEntry[],
  allEntries: readonly WordLookupEntry[],
): WordLookupEntry | null {
  const match =
    findMatchingWordLookup(highlightText, filtered) ??
    findMatchingWordLookup(highlightText, allEntries);
  if (!match) return null;
  const el = document.querySelector(`[data-vocab-word="${CSS.escape(match.wordLower)}"]`);
  if (el && typeof el.scrollIntoView === "function") {
    el.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "nearest" });
  }
  return match;
}

export interface VocabStoryPanelProps {
  readonly state: VocabStoryState;
  readonly onCancel: () => void;
  readonly onReset: () => void;
  readonly onClickWord: (highlightText: string) => void;
}

export function VocabStoryPanel({
  state,
  onCancel,
  onReset,
  onClickWord,
}: VocabStoryPanelProps) {
  const storyText =
    state.kind === "streaming"
      ? state.streamedText
      : state.kind === "ready"
        ? state.story
        : "";
  const storySegments = useMemo(() => parseStoryHighlights(storyText), [storyText]);

  if (state.kind === "idle") {
    return null;
  }

  return (
    <section className="vocab-story-panel" aria-label={UI_COPY.a11y.contextualReviewStory}>
      <div className="vocab-story-header">
        <span className="vocab-story-title">
          语境复习短文
          {state.kind === "streaming" ? " · 生成中…" : ""}
          {state.kind === "ready" && state.modelLabel ? ` · ${state.modelLabel}` : ""}
        </span>
        <button
          type="button"
          className="vocab-story-dismiss"
          aria-label={UI_COPY.a11y.closeReviewStory}
          onClick={() => {
            if (state.kind === "streaming") onCancel();
            else onReset();
          }}
        >
          ×
        </button>
      </div>
      {state.kind === "error" ? (
        <div className="drawer-error">{state.message}</div>
      ) : (
        <p className="vocab-story-body">
          {storySegments.length === 0 ? (
            <span className="drawer-item-meta">正在编织语境短文…</span>
          ) : (
            storySegments.map((seg, idx) =>
              seg.kind === "word" ? (
                <button
                  key={`${seg.normalized}-${idx}`}
                  type="button"
                  className="vocab-story-highlight"
                  data-story-word={seg.normalized}
                  onClick={() => onClickWord(seg.text)}
                >
                  {seg.text}
                </button>
              ) : (
                <span key={idx}>{seg.text}</span>
              ),
            )
          )}
        </p>
      )}
    </section>
  );
}
