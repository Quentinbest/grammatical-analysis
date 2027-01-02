import { type FormEvent, useEffect, useRef, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import {
  type FlashcardReviewItem,
  highlightTargetWordParts,
} from "../../domain/flashcard.ts";
import { speakOffline } from "../../domain/tts.ts";

export interface FlashcardCardStageProps {
  readonly item: FlashcardReviewItem;
  readonly revealed: boolean;
  readonly editingMeaning: boolean;
  readonly busy: boolean;
  readonly onReveal: () => void;
  readonly onStartEditMeaning: () => void;
  readonly onCancelEditMeaning: () => void;
  readonly onSaveMeaning: (cardId: string, nextMeaning: string) => Promise<void>;
}

function formatCardDate(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "";
  try {
    return new Date(ms).toLocaleDateString("zh-CN", { month: "numeric", day: "numeric" });
  } catch {
    return "";
  }
}

function cardStageBadge(item: FlashcardReviewItem): { readonly label: string; readonly tone: string } {
  if (item.card.learningStep !== null) {
    return { label: "学习中", tone: "learning" };
  }
  if (item.fsrs === null) {
    return { label: "新卡", tone: "new" };
  }
  return { label: "复习", tone: "review" };
}

export function FlashcardCardStage({
  item,
  revealed,
  editingMeaning,
  busy,
  onReveal,
  onStartEditMeaning,
  onCancelEditMeaning,
  onSaveMeaning,
}: FlashcardCardStageProps) {
  const { card, otherSenses } = item;
  const [draftMeaning, setDraftMeaning] = useState(card.senseMeaning);
  const [savingMeaning, setSavingMeaning] = useState(false);
  const editInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setDraftMeaning(card.senseMeaning);
  }, [card.id, card.senseMeaning]);

  useEffect(() => {
    if (editingMeaning) {
      editInputRef.current?.focus();
      editInputRef.current?.select();
    }
  }, [editingMeaning]);

  const sentenceParts = highlightTargetWordParts(card.sourceSentence, card.word, card.lemma);
  const badge = cardStageBadge(item);
  const dateLabel = formatCardDate(card.createdAt);

  const handleSubmitMeaning = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = draftMeaning.trim();
    if (!trimmed || savingMeaning) return;
    setSavingMeaning(true);
    try {
      await onSaveMeaning(card.id, trimmed);
    } finally {
      setSavingMeaning(false);
    }
  };

  return (
    <article className="fc-card" data-flashcard-id={card.id}>
      <header className="fc-card-head">
        <div className="fc-headword-group">
          <h1 className="fc-word">{card.word}</h1>
          {card.phonetic ? <span className="fc-phonetic">{card.phonetic}</span> : null}
          {card.pos ? <span className="fc-pos-pill">{card.pos}</span> : null}
        </div>
        <div className="fc-card-meta">
          <span className={`fc-stage-pill tone-${badge.tone}`}>{badge.label}</span>
          {card.sourceApp ? <span className="fc-source-meta">{card.sourceApp}</span> : null}
          {dateLabel ? <span className="fc-source-meta">{dateLabel}</span> : null}
        </div>
      </header>

      <div className="fc-sentence-block">
        <p className="fc-sentence">
          {sentenceParts.map((part, idx) =>
            part.highlighted ? (
              <mark key={idx} className="fc-target-mark">
                {part.text}
              </mark>
            ) : (
              <span key={idx}>{part.text}</span>
            ),
          )}
        </p>
        <div className="fc-sentence-actions">
          <button
            type="button"
            className="fc-ghost-btn"
            aria-label={UI_COPY.a11y.speakFlashcardSentence}
            onClick={() => speakOffline(card.sourceSentence)}
          >
            朗读原句
          </button>
        </div>
      </div>

      {!revealed ? (
        <div className="fc-reveal-area">
          <button
            type="button"
            className="fc-reveal-btn"
            disabled={busy}
            onClick={onReveal}
          >
            <span>显示当前语境释义</span>
            <kbd className="fc-kbd">Space</kbd>
          </button>
        </div>
      ) : (
        <section className="fc-answer-block" aria-live="polite">
          <div className="fc-meaning-header">
            <span className="fc-section-label">当前语境义项</span>
            {!editingMeaning ? (
              <button
                type="button"
                className="fc-ghost-btn"
                aria-label={UI_COPY.a11y.editFlashcardMeaning}
                onClick={onStartEditMeaning}
              >
                编辑 <kbd className="fc-kbd">E</kbd>
              </button>
            ) : null}
          </div>

          {editingMeaning ? (
            <form className="fc-edit-form" onSubmit={(e) => void handleSubmitMeaning(e)}>
              <input
                ref={editInputRef}
                type="text"
                className="fc-edit-input"
                value={draftMeaning}
                aria-label={UI_COPY.a11y.flashcardMeaningInput}
                onChange={(e) => setDraftMeaning(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    e.stopPropagation();
                    setDraftMeaning(card.senseMeaning);
                    onCancelEditMeaning();
                  }
                }}
              />
              <div className="fc-edit-actions">
                <button
                  type="submit"
                  className="fc-primary-sm-btn"
                  disabled={savingMeaning || draftMeaning.trim().length === 0}
                >
                  {savingMeaning ? "保存中…" : "保存"}
                </button>
                <button
                  type="button"
                  className="fc-ghost-btn"
                  onClick={() => {
                    setDraftMeaning(card.senseMeaning);
                    onCancelEditMeaning();
                  }}
                >
                  取消
                </button>
              </div>
            </form>
          ) : (
            <p className="fc-meaning-text">{card.senseMeaning}</p>
          )}

          {card.dictGloss ? <p className="fc-dict-gloss">{card.dictGloss}</p> : null}

          {otherSenses.length > 0 ? (
            <details className="fc-other-senses">
              <summary className="fc-other-senses-summary">
                对比该词的其他义项卡 ({otherSenses.length})
              </summary>
              <ul className="fc-other-senses-list">
                {otherSenses.map((sense) => (
                  <li key={sense.id} className="fc-other-sense-item">
                    <div className="fc-other-sense-head">
                      {sense.pos ? <span className="fc-pos-pill">{sense.pos}</span> : null}
                      <span className="fc-other-sense-meaning">{sense.senseMeaning}</span>
                    </div>
                    <p className="fc-other-sense-sentence">{sense.sourceSentence}</p>
                  </li>
                ))}
              </ul>
            </details>
          ) : null}
        </section>
      )}
    </article>
  );
}
