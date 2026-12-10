import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import {
  formatWordLookupsAsAnkiTsv,
  formatWordLookupsAsMarkdown,
} from "../../domain/exportWordLookups.ts";
import type { WordLookupContextEntry, WordLookupEntry } from "../../domain/wordLookup.ts";

export interface VocabTabProps {
  readonly wordLookups: readonly WordLookupEntry[];
  readonly formatTimestamp: (ms: number) => string;
  readonly onSelectWordLookup?: (entry: WordLookupEntry) => void;
  readonly onDeleteWordLookup?: (id: string) => Promise<void>;
  readonly onClose: () => void;
}

export function VocabTab({
  wordLookups,
  formatTimestamp,
  onSelectWordLookup,
  onDeleteWordLookup,
  onClose,
}: VocabTabProps) {
  const [vocabFilter, setVocabFilter] = useState("");
  const [exportStatus, setExportStatus] = useState<string | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [expandedWord, setExpandedWord] = useState<string | null>(null);
  const [contextsByWord, setContextsByWord] = useState<
    Readonly<Record<string, readonly WordLookupContextEntry[]>>
  >({});

  const toggleContexts = async (wordLower: string) => {
    if (expandedWord === wordLower) {
      setExpandedWord(null);
      return;
    }
    setExpandedWord(wordLower);
    if (contextsByWord[wordLower]) {
      return;
    }
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
      return;
    }
    try {
      const rows = await invoke<WordLookupContextEntry[]>("list_word_lookup_contexts", {
        word: wordLower,
      });
      setContextsByWord((prev) => ({ ...prev, [wordLower]: rows }));
    } catch {
      setContextsByWord((prev) => ({ ...prev, [wordLower]: [] }));
    }
  };

  const needle = vocabFilter.trim().toLowerCase();
  const filtered = needle
    ? wordLookups.filter(
        (item) =>
          item.wordLower.includes(needle) ||
          item.lemma.toLowerCase().includes(needle) ||
          item.contextNote.toLowerCase().includes(needle),
      )
    : wordLookups;

  const triggerExport = async (format: "tsv" | "md") => {
    if (filtered.length === 0) {
      return;
    }
    setExportStatus(null);
    setExportError(null);
    const content =
      format === "tsv"
        ? formatWordLookupsAsAnkiTsv(filtered)
        : formatWordLookupsAsMarkdown(filtered);

    let copied = false;
    try {
      if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(content);
        copied = true;
      }
    } catch {
      copied = false;
    }

    let downloaded = false;
    try {
      const mime =
        format === "tsv"
          ? "text/tab-separated-values;charset=utf-8"
          : "text/markdown;charset=utf-8";
      const blob = new Blob([content], { type: mime });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = format === "tsv" ? "word-lookups-anki.tsv" : "word-lookups.md";
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      downloaded = true;
    } catch {
      downloaded = false;
    }

    const label = format === "tsv" ? "Anki TSV" : "Markdown";
    if (copied && downloaded) {
      setExportStatus(`已导出并复制 ${filtered.length} 条 ${label}`);
    } else if (copied) {
      setExportStatus(`已复制 ${filtered.length} 条 ${label} 到剪贴板`);
    } else if (downloaded) {
      setExportStatus(`已触发下载 ${filtered.length} 条 ${label}`);
    } else {
      setExportError(`导出 ${label} 失败，请检查剪贴板权限。`);
    }
  };

  return (
    <div className="vocab-tab-body">
      <div className="vocab-toolbar">
        <input
          type="text"
          className="sentence-input"
          value={vocabFilter}
          onChange={(e) => setVocabFilter(e.target.value)}
          placeholder="筛选单词、原型或释义..."
          aria-label="Filter word lookups"
        />
        <div className="vocab-export-actions">
          <button
            type="button"
            className="app-btn"
            disabled={filtered.length === 0}
            onClick={() => void triggerExport("tsv")}
          >
            导出 Anki TSV
          </button>
          <button
            type="button"
            className="app-btn"
            disabled={filtered.length === 0}
            onClick={() => void triggerExport("md")}
          >
            导出 Markdown
          </button>
        </div>
      </div>

      {exportStatus ? <div className="drawer-status">{exportStatus}</div> : null}
      {exportError ? <div className="drawer-error">{exportError}</div> : null}

      <div className="drawer-list">
        {filtered.length === 0 ? (
          <div className="empty-state">暂无查词记录。</div>
        ) : (
          filtered.map((entry) => {
            const isExpanded = expandedWord === entry.wordLower;
            const contexts = contextsByWord[entry.wordLower];
            return (
              <div key={entry.id} className="vocab-item-block">
                <div className="vocab-item-row">
                  <button
                    type="button"
                    className="drawer-item vocab-item-main"
                    onClick={() => {
                      onSelectWordLookup?.(entry);
                      onClose();
                    }}
                  >
                    <span className="drawer-item-title">
                      <span>
                        {entry.word}
                        {entry.lemma && entry.lemma.toLowerCase() !== entry.wordLower
                          ? ` → ${entry.lemma}`
                          : ""}
                      </span>
                      <span className="vocab-count-pill">×{entry.lookupCount}</span>
                    </span>
                    {entry.contextNote ? (
                      <span className="vocab-item-note">{entry.contextNote}</span>
                    ) : null}
                    <span className="drawer-item-meta">
                      {entry.sourceApp ? `${entry.sourceApp} · ` : ""}
                      {formatTimestamp(entry.lastLookedUpAt)}
                    </span>
                  </button>
                  {entry.lookupCount > 1 ? (
                    <button
                      type="button"
                      className="vocab-delete-btn"
                      aria-label={`Contexts for ${entry.word}`}
                      title="查看多语境原句"
                      onClick={() => void toggleContexts(entry.wordLower)}
                    >
                      {isExpanded ? "▾" : "▸"}
                    </button>
                  ) : null}
                  {onDeleteWordLookup ? (
                    <button
                      type="button"
                      className="vocab-delete-btn"
                      aria-label={`Delete ${entry.word}`}
                      title="删除记录"
                      onClick={() => void onDeleteWordLookup(entry.id)}
                    >
                      ×
                    </button>
                  ) : null}
                </div>
                {isExpanded ? (
                  <div className="vocab-contexts-list">
                    {!contexts ? (
                      <div className="drawer-item-meta">加载语境历史…</div>
                    ) : contexts.length === 0 ? (
                      <div className="drawer-item-meta">暂无历史原句</div>
                    ) : (
                      contexts.map((ctx) => (
                        <div key={ctx.id} className="vocab-context-item">
                          <div className="vocab-context-sent">{ctx.sourceSentence}</div>
                          <div className="drawer-item-meta">
                            {ctx.contextNote ? `${ctx.contextNote} · ` : ""}
                            {ctx.sourceApp ? `${ctx.sourceApp} · ` : ""}
                            {formatTimestamp(ctx.lastSeenAt)}
                          </div>
                        </div>
                      ))
                    )}
                  </div>
                ) : null}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
