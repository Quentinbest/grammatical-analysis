import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useEffect, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import type { CreateFlashcardInput, FlashcardEntry } from "../../domain/flashcard.ts";
import { isTauriRuntime } from "../../domain/windowAppearance.ts";
import "./FlashcardCreateSheet.css";

export interface FlashcardCreateSheetProps {
  readonly word: string;
  readonly lemma?: string;
  readonly pos?: string;
  readonly phonetic?: string;
  readonly sourceSentence?: string | null;
  readonly initialMeaning?: string;
  readonly dictGloss?: string;
  readonly sourceApp?: string | null;
  readonly compact?: boolean;
  readonly onSaved?: (entry: FlashcardEntry) => void;
  readonly onClose: () => void;
  readonly onInputActiveChange?: (active: boolean) => void;
}

export function FlashcardCreateSheet({
  word,
  lemma = "",
  pos = "",
  phonetic = "",
  sourceSentence = "",
  initialMeaning = "",
  dictGloss = "",
  sourceApp = "",
  compact = false,
  onSaved,
  onClose,
  onInputActiveChange,
}: FlashcardCreateSheetProps) {
  const [senseMeaning, setSenseMeaning] = useState(initialMeaning);
  const [sentence, setSentence] = useState(sourceSentence ?? "");
  const [existingCards, setExistingCards] = useState<readonly FlashcardEntry[]>([]);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setSenseMeaning(initialMeaning);
  }, [initialMeaning, word]);

  useEffect(() => {
    setSentence(sourceSentence ?? "");
  }, [sourceSentence, word]);

  useEffect(() => {
    onInputActiveChange?.(true);
    return () => {
      onInputActiveChange?.(false);
    };
  }, [onInputActiveChange]);

  useEffect(() => {
    const trimmed = word.trim();
    if (!trimmed || !isTauriRuntime()) {
      setExistingCards([]);
      return;
    }
    let active = true;
    void invoke<FlashcardEntry[]>("list_flashcards_for_word", { word: trimmed })
      .then((rows) => {
        if (active && Array.isArray(rows)) {
          setExistingCards(rows);
        }
      })
      .catch(() => {
        if (active) setExistingCards([]);
      });
    return () => {
      active = false;
    };
  }, [word]);

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    const trimmedMeaning = senseMeaning.trim();
    const trimmedSentence = sentence.trim();
    if (!trimmedMeaning) {
      setError("请填写当前语境下的义项释义。");
      return;
    }
    if (!trimmedSentence) {
      setError("请提供或输入包含该词的语境原句。");
      return;
    }

    setSaving(true);
    setError(null);
    const input: CreateFlashcardInput = {
      word: word.trim(),
      lemma: lemma.trim(),
      pos: pos.trim(),
      phonetic: phonetic.trim(),
      sourceSentence: trimmedSentence,
      senseMeaning: trimmedMeaning,
      dictGloss: dictGloss.trim(),
      sourceApp: (sourceApp ?? "").trim(),
    };

    try {
      const created = isTauriRuntime()
        ? await invoke<FlashcardEntry>("create_flashcard", { input })
        : ({
            id: `local-fc-${Date.now()}`,
            word: input.word,
            wordLower: input.word.toLowerCase(),
            lemma: input.lemma ?? "",
            pos: input.pos ?? "",
            phonetic: input.phonetic ?? "",
            sourceSentence: input.sourceSentence,
            contextHash: "local",
            senseMeaning: input.senseMeaning,
            dictGloss: input.dictGloss ?? "",
            sourceApp: input.sourceApp ?? "",
            status: "active",
            learningStep: null,
            createdAt: Date.now(),
            updatedAt: Date.now(),
          } satisfies FlashcardEntry);
      onSaved?.(created);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <section
      className={`fc-create-sheet${compact ? " is-compact" : ""}`}
      aria-label={UI_COPY.a11y.flashcardCreateSheet}
    >
      <div className="fc-create-header">
        <div className="fc-create-title-row">
          <strong className="fc-create-word">{word}</strong>
          {pos ? <span className="fc-create-pos">{pos}</span> : null}
          <span className="fc-create-subtitle">保存为义项闪卡</span>
        </div>
        <button
          type="button"
          className="fc-create-close-btn"
          aria-label={UI_COPY.a11y.closeFlashcardCreateSheet}
          onClick={onClose}
        >
          ×
        </button>
      </div>

      {existingCards.length > 0 ? (
        <div className="fc-create-notice" role="status">
          <span>
            词库中已有 <strong>{word}</strong> 的 {existingCards.length} 张义项闪卡：
          </span>
          <span className="fc-create-notice-senses">
            {existingCards
              .slice(0, 2)
              .map((c) => c.senseMeaning)
              .join("；")}
            {existingCards.length > 2 ? "…" : ""}
          </span>
        </div>
      ) : null}

      <form className="fc-create-form" onSubmit={(e) => void handleSubmit(e)}>
        <label className="fc-create-field">
          <span className="fc-create-label">当前语境义项</span>
          <input
            type="text"
            className="fc-create-input"
            value={senseMeaning}
            placeholder="例如：签署并使协议生效"
            aria-label={UI_COPY.a11y.flashcardMeaningInput}
            onChange={(e) => setSenseMeaning(e.target.value)}
          />
        </label>

        <label className="fc-create-field">
          <span className="fc-create-label">语境原句</span>
          <textarea
            className="fc-create-textarea"
            rows={compact ? 2 : 3}
            value={sentence}
            placeholder="粘贴或编辑包含该词的英文原句…"
            aria-label={UI_COPY.a11y.flashcardSentenceInput}
            onChange={(e) => setSentence(e.target.value)}
          />
        </label>

        {error ? (
          <div className="fc-create-error" role="alert">
            {error}
          </div>
        ) : null}

        <div className="fc-create-actions">
          <button
            type="submit"
            className="fc-create-save-btn"
            disabled={saving || senseMeaning.trim().length === 0 || sentence.trim().length === 0}
          >
            {saving ? "保存中…" : "保存为新义项卡"}
          </button>
          <button type="button" className="fc-create-cancel-btn" onClick={onClose}>
            取消
          </button>
        </div>
      </form>
    </section>
  );
}
