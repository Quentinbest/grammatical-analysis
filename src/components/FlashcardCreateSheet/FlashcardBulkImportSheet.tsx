import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useMemo, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import {
  type BulkCreateFlashcardsResult,
  parseBulkFlashcardText,
} from "../../domain/flashcard.ts";
import { isTauriRuntime } from "../../domain/windowAppearance.ts";
import "./FlashcardCreateSheet.css";

export const MAX_BULK_IMPORT_ITEMS = 200;

export interface FlashcardBulkImportSheetProps {
  readonly onImported?: (result: BulkCreateFlashcardsResult) => void;
  readonly onClose: () => void;
}

export function FlashcardBulkImportSheet({
  onImported,
  onClose,
}: FlashcardBulkImportSheetProps) {
  const [rawText, setRawText] = useState("");
  const [generateMissingExamples, setGenerateMissingExamples] = useState(true);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const parsedItems = useMemo(() => parseBulkFlashcardText(rawText), [rawText]);
  const exceedsImportLimit = parsedItems.length > MAX_BULK_IMPORT_ITEMS;

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (parsedItems.length === 0 || exceedsImportLimit || importing) {
      return;
    }

    setImporting(true);
    setError(null);
    try {
      const result: BulkCreateFlashcardsResult = isTauriRuntime()
        ? await invoke<BulkCreateFlashcardsResult>("bulk_create_flashcards", {
            items: parsedItems,
            generateMissingExamples,
          })
        : {
            createdCount: parsedItems.length,
            skippedCount: 0,
            generatedExamplesCount: generateMissingExamples
              ? parsedItems.filter((item) => !item.sourceSentence).length
              : 0,
            failedCount: 0,
          };
      setRawText("");
      onImported?.(result);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setImporting(false);
    }
  };

  return (
    <section
      className="fc-create-sheet fc-bulk-import-sheet"
      aria-label={UI_COPY.a11y.flashcardBulkImportSheet}
    >
      <div className="fc-create-header">
        <div className="fc-create-title-row">
          <strong className="fc-create-word">批量导入义项闪卡</strong>
          <span className="fc-create-subtitle">
            支持每行 <code>单词</code>、<code>单词\t释义</code> 或{" "}
            <code>单词\t释义\t英文原句</code>（也支持 <code>|</code> 分隔，<code>#</code> 注释行自动忽略）
          </span>
        </div>
        <button
          type="button"
          className="fc-create-close-btn"
          aria-label={UI_COPY.a11y.closeFlashcardBulkImportSheet}
          onClick={onClose}
        >
          ×
        </button>
      </div>

      <form className="fc-create-form" onSubmit={(e) => void handleSubmit(e)}>
        <label className="fc-create-field">
          <span className="fc-create-label">
            粘贴词表或 TSV 文本（已识别 {parsedItems.length} 条）
          </span>
          <textarea
            className="fc-create-textarea fc-bulk-textarea"
            rows={5}
            value={rawText}
            placeholder={"sanction\t批准；认可\tThe board refused to sanction the budget.\nmitigate\t缓解\ncandor"}
            aria-label={UI_COPY.a11y.flashcardBulkImportTextarea}
            onChange={(e) => setRawText(e.target.value)}
          />
        </label>

        <label className="fc-bulk-checkbox-row">
          <input
            type="checkbox"
            checked={generateMissingExamples}
            aria-label={UI_COPY.a11y.flashcardBulkGenerateExamplesToggle}
            onChange={(e) => setGenerateMissingExamples(e.target.checked)}
          />
          <span>缺失原句时自动生成示例句</span>
        </label>

        {exceedsImportLimit ? (
          <div className="fc-create-error" role="alert">
            单次最多导入 {MAX_BULK_IMPORT_ITEMS} 条（当前已识别 {parsedItems.length} 条），请分批导入
          </div>
        ) : null}

        {error ? (
          <div className="fc-create-error" role="alert">
            {error}
          </div>
        ) : null}

        <div className="fc-create-actions">
          <button
            type="submit"
            className="fc-create-save-btn"
            disabled={importing || parsedItems.length === 0 || exceedsImportLimit}
          >
            {importing ? "正在批量导入…" : "开始批量导入"}
          </button>
          <button type="button" className="fc-create-cancel-btn" onClick={onClose}>
            取消
          </button>
        </div>
      </form>
    </section>
  );
}
