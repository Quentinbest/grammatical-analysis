import { invoke } from "@tauri-apps/api/core";
import { Fragment, useCallback, useEffect, useRef, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import { formatRelativeLookupAge } from "../../domain/ecdictFormat.ts";
import { isTauriRuntime } from "../../domain/windowAppearance.ts";
import type { WordLookupContextEntry } from "../../domain/wordLookup.ts";
import { splitHighlightedSentence } from "../../domain/wordLookupViewModel.ts";
import "./WordEncounterTimeline.css";

export interface WordEncounterTimelineProps {
  readonly word: string;
  readonly lookupCount: number | null;
  readonly scopeKey?: string;
  readonly isStreaming?: boolean;
  readonly defaultExpanded?: boolean;
  readonly expanded?: boolean;
  readonly hideToggle?: boolean;
  readonly onToggleExpanded?: (next: boolean) => void;
  readonly initialContexts?: readonly WordLookupContextEntry[];
  readonly skipAutoFetch?: boolean;
  readonly fallbackSentence?: string | null;
  readonly compact?: boolean;
  readonly dismissPopoverOnHandoff?: boolean;
  readonly onAnalyzeSentence?: (sentence: string) => void;
  readonly formatTimestamp?: (ms: number) => string;
}

export function WordEncounterTimeline({
  word,
  lookupCount,
  scopeKey,
  isStreaming = false,
  defaultExpanded = false,
  expanded,
  hideToggle = false,
  onToggleExpanded,
  initialContexts,
  skipAutoFetch = false,
  fallbackSentence = null,
  compact = false,
  dismissPopoverOnHandoff = true,
  onAnalyzeSentence,
  formatTimestamp,
}: WordEncounterTimelineProps) {
  const wordLower = word.trim().toLowerCase();
  const instanceKey = scopeKey ?? `${wordLower}:${lookupCount ?? 0}`;
  const isControlled = expanded !== undefined;

  const [internalExpanded, setInternalExpanded] = useState(defaultExpanded);
  const [contexts, setContexts] = useState<readonly WordLookupContextEntry[] | null>(
    initialContexts ?? null,
  );
  const [loading, setLoading] = useState(false);
  const loadedKeyRef = useRef<string | null>(null);
  const activeInstanceKeyRef = useRef(instanceKey);
  const fetchSeqRef = useRef(0);
  const prevStreamingRef = useRef(isStreaming);

  const isExpanded = isControlled ? expanded : internalExpanded;

  useEffect(() => {
    activeInstanceKeyRef.current = instanceKey;
    fetchSeqRef.current += 1;
    loadedKeyRef.current = null;
    setContexts(initialContexts ?? null);
    setLoading(false);
    if (!isControlled) {
      setInternalExpanded(defaultExpanded);
    }
  }, [instanceKey, defaultExpanded, isControlled]);

  useEffect(() => {
    if (skipAutoFetch) {
      setContexts(initialContexts ?? null);
      return;
    }
    if (initialContexts && initialContexts.length > 0 && loadedKeyRef.current !== instanceKey) {
      setContexts(initialContexts);
    }
  }, [initialContexts, instanceKey, skipAutoFetch]);

  const fetchContexts = useCallback(async () => {
    if (!wordLower || !isTauriRuntime()) {
      return;
    }
    const targetKey = instanceKey;
    const seq = ++fetchSeqRef.current;
    setLoading(true);
    try {
      const rows = await invoke<WordLookupContextEntry[]>("list_word_lookup_contexts", {
        word: wordLower,
      });
      if (activeInstanceKeyRef.current === targetKey && fetchSeqRef.current === seq) {
        loadedKeyRef.current = targetKey;
        setContexts(Array.isArray(rows) ? rows : []);
      }
    } catch {
      if (activeInstanceKeyRef.current === targetKey && fetchSeqRef.current === seq) {
        setContexts((prev) => prev ?? []);
      }
    } finally {
      if (activeInstanceKeyRef.current === targetKey && fetchSeqRef.current === seq) {
        setLoading(false);
      }
    }
  }, [instanceKey, wordLower]);

  useEffect(() => {
    const finishedStreaming = prevStreamingRef.current && !isStreaming;
    prevStreamingRef.current = isStreaming;

    if (skipAutoFetch || !isExpanded || isStreaming) {
      return;
    }
    if (finishedStreaming) {
      loadedKeyRef.current = null;
    }
    if (loadedKeyRef.current === instanceKey) {
      return;
    }
    void fetchContexts();
  }, [skipAutoFetch, isExpanded, isStreaming, instanceKey, fetchContexts]);

  const handleToggle = () => {
    const next = !isExpanded;
    if (!isControlled) {
      setInternalExpanded(next);
    }
    onToggleExpanded?.(next);
  };

  const handleAnalyze = (sentence: string) => {
    const cleaned = sentence.trim();
    if (!cleaned) {
      return;
    }
    if (onAnalyzeSentence) {
      onAnalyzeSentence(cleaned);
      return;
    }
    if (isTauriRuntime()) {
      void invoke("handoff_sentence_to_main", {
        sentence: cleaned,
        dismissPopover: dismissPopoverOnHandoff,
      }).catch(() => {});
    }
  };

  const displayCount = Math.max(lookupCount ?? 0, contexts?.length ?? 0);
  const cleanedFallback = fallbackSentence?.trim() || null;

  return (
    <section
      className={`wet-root${compact ? " is-compact" : ""}`}
      aria-label={UI_COPY.a11y.encounterTimeline(word)}
    >
      {!hideToggle ? (
        <button
          type="button"
          className={`wet-toggle${isExpanded ? " is-open" : ""}`}
          data-testid="word-encounter-toggle"
          aria-expanded={isExpanded}
          aria-label={UI_COPY.a11y.toggleEncounterTimeline(word)}
          onClick={handleToggle}
        >
          <span className="wet-toggle-label">
            已遇 {displayCount} 次 · {isExpanded ? "收起时间线" : "展开时间线"}
          </span>
          <span className="wet-toggle-caret" aria-hidden="true">
            {isExpanded ? "▾" : "▸"}
          </span>
        </button>
      ) : null}

      {isExpanded ? (
        <div className="wet-list" data-testid="word-encounter-list">
          {isStreaming ? (
            <div className="wet-empty">等待本次释义写入后刷新时间线…</div>
          ) : loading && (!contexts || contexts.length === 0) ? (
            <div className="wet-empty">加载语境历史…</div>
          ) : contexts && contexts.length > 0 ? (
            contexts.map((ctx) => {
              const segments = splitHighlightedSentence(ctx.sourceSentence, word);
              const ageLabel = formatTimestamp
                ? formatTimestamp(ctx.lastSeenAt)
                : formatRelativeLookupAge(ctx.lastSeenAt);
              return (
                <div key={ctx.id} className="wet-row vocab-context-item">
                  <p className="wet-sentence vocab-context-sent">
                    {segments.map((seg, idx) =>
                      seg.highlighted ? (
                        <mark key={idx} className="wet-mark">
                          {seg.text}
                        </mark>
                      ) : (
                        <Fragment key={idx}>{seg.text}</Fragment>
                      ),
                    )}
                  </p>
                  <div className="wet-meta-row">
                    <span className="wet-meta">
                      {ctx.contextNote ? <span className="wet-note">{ctx.contextNote}</span> : null}
                      {ctx.sourceApp ? <span className="wet-app">{ctx.sourceApp}</span> : null}
                      {ctx.seenCount > 1 ? <span className="wet-seen">×{ctx.seenCount}</span> : null}
                      {ageLabel ? <span className="wet-age">{ageLabel}</span> : null}
                    </span>
                    <button
                      type="button"
                      className="wet-handoff-btn"
                      aria-label={UI_COPY.a11y.analyzeEncounterSentence}
                      onClick={() => handleAnalyze(ctx.sourceSentence)}
                    >
                      分析此句
                    </button>
                  </div>
                </div>
              );
            })
          ) : cleanedFallback ? (
            <div className="wet-row vocab-context-item">
              <p className="wet-sentence vocab-context-sent">
                {splitHighlightedSentence(cleanedFallback, word).map((seg, idx) =>
                  seg.highlighted ? (
                    <mark key={idx} className="wet-mark">
                      {seg.text}
                    </mark>
                  ) : (
                    <Fragment key={idx}>{seg.text}</Fragment>
                  ),
                )}
              </p>
              <div className="wet-meta-row">
                <span className="wet-meta">历史原句</span>
                <button
                  type="button"
                  className="wet-handoff-btn"
                  aria-label={UI_COPY.a11y.analyzeEncounterSentence}
                  onClick={() => handleAnalyze(cleanedFallback)}
                >
                  分析此句
                </button>
              </div>
            </div>
          ) : (
            <div className="wet-empty">暂无历史原句</div>
          )}
        </div>
      ) : null}
    </section>
  );
}
