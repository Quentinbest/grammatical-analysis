import { type FormEvent, Fragment, useState } from "react";
import type { DictStatus } from "../../domain/wordLookup.ts";
import type { WordLookupState } from "../../hooks/useWordLookup.ts";
import "./WordLookupCard.css";

export interface WordLookupCardProps {
  readonly state: Extract<WordLookupState, { readonly kind: "active" }>;
  readonly dictStatus: DictStatus;
  readonly onSpeak: (text: string) => void;
  readonly onRetryLlm: () => void;
  readonly onDownloadDict: () => void;
  readonly onAnalyzeContextSentence: (sentence: string) => void;
  readonly onSubmitManualContext: (sentence: string) => void;
}

function formatBytesMb(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function renderHighlightedSentence(sentence: string, word: string) {
  const trimmed = word.trim();
  const escaped = trimmed.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  if (!escaped) {
    return sentence;
  }
  const useWordBoundary = /^[A-Za-z0-9]+$/.test(trimmed);
  const regex = new RegExp(useWordBoundary ? `(\\b${escaped}\\b)` : `(${escaped})`, "ig");
  const parts = sentence.split(regex);
  return parts.map((part, idx) =>
    idx % 2 === 1 ? (
      <mark key={idx} className="word-ctx-mark">
        {part}
      </mark>
    ) : (
      <Fragment key={idx}>{part}</Fragment>
    ),
  );
}

export function WordLookupCard({
  state,
  dictStatus,
  onSpeak,
  onRetryLlm,
  onDownloadDict,
  onAnalyzeContextSentence,
  onSubmitManualContext,
}: WordLookupCardProps) {
  const [showManualCtx, setShowManualCtx] = useState(false);
  const [manualCtxDraft, setManualCtxDraft] = useState("");

  const offlineEntry = state.offline?.kind === "hit" ? state.offline.entry : null;
  const displayLemma =
    (state.llm.kind === "ready" ? state.llm.card.lemma : null) ||
    offlineEntry?.matchedLemma ||
    null;
  const showLemmaArrow =
    displayLemma !== null &&
    displayLemma.trim().length > 0 &&
    displayLemma.trim().toLowerCase() !== state.word.trim().toLowerCase();

  const tags = offlineEntry?.tag
    ? offlineEntry.tag
        .split(/\s+/)
        .filter((t) => t.length > 0)
        .slice(0, 4)
    : [];

  const handleManualSubmit = (event: FormEvent) => {
    event.preventDefault();
    const cleaned = manualCtxDraft.trim();
    if (!cleaned) {
      return;
    }
    setShowManualCtx(false);
    setManualCtxDraft("");
    onSubmitManualContext(cleaned);
  };

  return (
    <article className="card word-lookup-card" aria-label="Word lookup result">
      <header className="word-card-header">
        <div className="word-card-title-row">
          <h2 className="word-headword">{state.word}</h2>
          {showLemmaArrow ? <span className="word-lemma-chip">→ {displayLemma}</span> : null}
          {offlineEntry?.phonetic ? (
            <span className="word-phonetic">/{offlineEntry.phonetic}/</span>
          ) : null}
          <button
            type="button"
            className="word-speak-btn"
            aria-label={`Pronounce ${state.word}`}
            title="朗读发音"
            onClick={() => onSpeak(state.word)}
          >
            <svg
              width="14"
              height="14"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
              <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
            </svg>
          </button>
        </div>

        <div className="word-meta-chips">
          {tags.map((tag) => (
            <span key={tag} className="word-tag-chip">
              {tag.toUpperCase()}
            </span>
          ))}
          {offlineEntry && offlineEntry.collins > 0 ? (
            <span className="word-tag-chip">Collins {"★".repeat(offlineEntry.collins)}</span>
          ) : null}
          {state.lookupCount !== null && state.lookupCount > 0 ? (
            <span className="word-count-chip">已查 {state.lookupCount} 次</span>
          ) : null}
        </div>
      </header>

      <section className="word-context-strip">
        {state.contextSentence ? (() => {
          const ctxSentence = state.contextSentence;
          return (
            <>
              <p className="word-context-quote">
                {renderHighlightedSentence(ctxSentence, state.word)}
              </p>
              <div className="word-context-actions">
                {state.sourceApp ? (
                  <span className="word-source-app">来源：{state.sourceApp}</span>
                ) : null}
                <button
                  type="button"
                  className="word-inline-btn"
                  onClick={() => onAnalyzeContextSentence(ctxSentence)}
                >
                  句型分析此句
                </button>
              </div>
            </>
          );
        })() : (
          <div className="word-context-missing">
            <span>未捕获原句，当前展示通用释义</span>
            <button
              type="button"
              className="word-inline-btn"
              onClick={() => setShowManualCtx((v) => !v)}
            >
              {showManualCtx ? "收起" : "补充原句"}
            </button>
          </div>
        )}
        {showManualCtx ? (
          <form className="word-manual-ctx-form" onSubmit={handleManualSubmit}>
            <input
              type="text"
              className="sentence-input"
              value={manualCtxDraft}
              onChange={(e) => setManualCtxDraft(e.target.value)}
              placeholder="粘贴包含该词的原句以获得语境精讲..."
            />
            <button type="submit" className="app-btn primary" disabled={!manualCtxDraft.trim()}>
              精讲
            </button>
          </form>
        ) : null}
      </section>

      <section className="word-llm-panel" aria-live="polite">
        <div className="word-section-label">
          <span>语境精讲</span>
          {state.llm.kind === "ready" && state.llm.latencyMs > 0 ? (
            <span className="word-latency">{state.llm.latencyMs} ms</span>
          ) : null}
        </div>

        {state.llm.kind === "streaming" ? (
          <div className="word-llm-streaming">
            <span>
              {state.llm.streamedText.length === 0 ? "正在生成语境释义..." : "语境精讲流式输出中..."}
            </span>
            {state.llm.streamedText.length > 0 ? (
              <pre className="word-stream-preview">{state.llm.streamedText}</pre>
            ) : null}
          </div>
        ) : null}

        {state.llm.kind === "ready" ? (
          <div className="word-llm-ready">
            <div className="word-meaning-line">
              {state.llm.card.pos ? <span className="word-pos-chip">{state.llm.card.pos}</span> : null}
              <strong className="word-context-meaning">{state.llm.card.contextMeaning}</strong>
            </div>
            {state.llm.card.note ? <p className="word-context-note">{state.llm.card.note}</p> : null}
          </div>
        ) : null}

        {state.llm.kind === "fallback" ? (
          <div className="word-llm-fallback">
            <p className="word-context-note">{state.llm.card.rawText}</p>
            <button type="button" className="word-inline-btn" onClick={onRetryLlm}>
              重试
            </button>
          </div>
        ) : null}

        {state.llm.kind === "error" ? (
          <div className="word-llm-error" role="alert">
            <span>
              [{state.llm.code}] {state.llm.message}
            </span>
            <button type="button" className="word-inline-btn" onClick={onRetryLlm}>
              重试
            </button>
          </div>
        ) : null}

        {state.llm.kind === "idle" ? (
          <div className="word-llm-idle">
            <span>点击重新精讲可调用当前模型补充语境释义</span>
            <button type="button" className="word-inline-btn" onClick={onRetryLlm}>
              重新精讲
            </button>
          </div>
        ) : null}
      </section>

      <section className="word-offline-panel">
        <div className="word-section-label">
          <span>离线词典 (ECDICT 80k)</span>
        </div>

        {offlineEntry ? (
          <div className="word-offline-translations">
            {offlineEntry.translation
              .split(/\\n|\n/)
              .map((line) => line.trim())
              .filter((line) => line.length > 0)
              .map((line, idx) => (
                <div key={idx} className="word-offline-line">
                  {line}
                </div>
              ))}
          </div>
        ) : dictStatus.kind === "downloading" ? (
          <div className="word-dict-download">
            <div className="word-dict-download-text">
              正在下载离线词典… {formatBytesMb(dictStatus.downloadedBytes)}
              {dictStatus.totalBytes ? ` / ${formatBytesMb(dictStatus.totalBytes)}` : ""}
            </div>
            <div className="word-dict-progress-track">
              <div
                className="word-dict-progress-fill"
                style={{
                  width:
                    dictStatus.totalBytes && dictStatus.totalBytes > 0
                      ? `${Math.min(100, Math.round((dictStatus.downloadedBytes * 100) / dictStatus.totalBytes))}%`
                      : "35%",
                }}
              />
            </div>
          </div>
        ) : state.offline?.kind === "dictionary-not-installed" || dictStatus.kind === "missing" ? (
          <div className="word-dict-missing">
            <span>尚未下载离线词典（约 6.3 MB，下载后支持毫秒级本地释义）</span>
            <button type="button" className="app-btn primary" onClick={onDownloadDict}>
              下载离线词典
            </button>
          </div>
        ) : dictStatus.kind === "error" ? (
          <div className="word-dict-missing">
            <span>词典下载失败：{dictStatus.message}</span>
            <button type="button" className="app-btn" onClick={onDownloadDict}>
              重试下载
            </button>
          </div>
        ) : (
          <p className="word-offline-empty">离线词典未收录该词条，以上由模型语境精讲补充。</p>
        )}
      </section>
    </article>
  );
}
