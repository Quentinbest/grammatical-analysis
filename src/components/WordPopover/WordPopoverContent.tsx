import { type FormEvent, Fragment, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import {
  type DictStatus,
  WORD_FOLLOWUP_PRESETS,
  formatEscalateReasonLabel,
  isEscalatableReason,
  isEscalatedModelLabel,
} from "../../domain/wordLookup.ts";
import { buildWordLookupViewModel } from "../../domain/wordLookupViewModel.ts";
import { type WordFollowupTransport, useWordFollowup } from "../../hooks/useWordFollowup.ts";
import type { WordLookupState } from "../../hooks/useWordLookup.ts";
import { ErrorBanner, openSettingsWindow } from "../ErrorBanner.tsx";
import { AnkiSyncButton } from "../AnkiSyncButton.tsx";
import { WordEncounterTimeline } from "../WordEncounterTimeline/WordEncounterTimeline.tsx";

const INITIAL_EN_DEF_LIMIT = 2;
const INITIAL_ZH_GROUP_LIMIT = 3;

type PopoverDrawer = "none" | "dict" | "followup";

export interface WordPopoverContentProps {
  readonly state: Extract<WordLookupState, { readonly kind: "active" }>;
  readonly dictStatus: DictStatus;
  readonly activeDictTabId: string;
  readonly heuristicGlossMode?: boolean;
  readonly providerId?: string | null;
  readonly lookupCount?: number | null;
  readonly followupTransport?: WordFollowupTransport;
  readonly onSpeak: (text: string) => void;
  readonly onRetryLlm: () => void;
  readonly onDownloadDict: () => void;
  readonly onEscalate?: () => void;
  readonly onCancelEscalation?: () => void;
  readonly onAnalyzeContextSentence: (sentence: string) => void;
  readonly onSubmitManualContext: (sentence: string) => void;
  readonly onRequestFocus?: () => void;
  readonly onInputActiveChange?: (active: boolean) => void;
  readonly renderExtraDictTab?: (tabId: string) => ReactNode;
}

function formatBytesMb(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function WordPopoverContent({
  state,
  dictStatus,
  activeDictTabId,
  heuristicGlossMode = false,
  providerId = null,
  lookupCount = null,
  followupTransport,
  onSpeak,
  onRetryLlm,
  onDownloadDict,
  onEscalate,
  onCancelEscalation,
  onAnalyzeContextSentence,
  onSubmitManualContext,
  onRequestFocus,
  onInputActiveChange,
  renderExtraDictTab,
}: WordPopoverContentProps) {
  const [showManualCtx, setShowManualCtx] = useState(false);
  const [manualCtxDraft, setManualCtxDraft] = useState("");
  const [enExpanded, setEnExpanded] = useState(false);
  const [zhExpanded, setZhExpanded] = useState(false);
  const [glossRevealed, setGlossRevealed] = useState(false);
  const [metaOpen, setMetaOpen] = useState(false);
  const [drawerOverride, setDrawerOverride] = useState<PopoverDrawer | null>(null);
  const [followupDraft, setFollowupDraft] = useState("");
  const activeInputRef = useRef<"manual" | "followup" | null>(null);
  const followupInputRef = useRef<HTMLInputElement | null>(null);
  const followup = useWordFollowup({
    scopeKey: state.requestId,
    requestIdPrefix: "word-fu-wp-",
    transport: followupTransport,
  });

  const clearActiveInput = useCallback(
    (expected?: "manual" | "followup") => {
      if (activeInputRef.current === null) {
        return;
      }
      if (expected !== undefined && activeInputRef.current !== expected) {
        return;
      }
      activeInputRef.current = null;
      onInputActiveChange?.(false);
    },
    [onInputActiveChange],
  );

  const handleInputFocus = useCallback(
    (which: "manual" | "followup") => {
      activeInputRef.current = which;
      onRequestFocus?.();
      onInputActiveChange?.(true);
    },
    [onInputActiveChange, onRequestFocus],
  );

  useEffect(() => {
    setMetaOpen(false);
  }, [state.requestId]);

  useEffect(() => {
    if (activeDictTabId !== "ecdict") {
      clearActiveInput();
    }
  }, [activeDictTabId, clearActiveInput]);

  useEffect(() => {
    return () => {
      clearActiveInput();
    };
  }, [clearActiveInput]);

  const offlineEntry = state.offline?.kind === "hit" ? state.offline.entry : null;
  const {
    displayLemma,
    showLemmaArrow,
    tags,
    collinsStars,
    posGroups,
    inflections,
    prevLookupText,
    prevLookupSentence,
    contextSegments,
  } = buildWordLookupViewModel(state);
  const effectiveLookupCount = lookupCount ?? state.lookupCount;

  const allEnItems = posGroups.flatMap((group) =>
    group.enDefs.map((def) => ({ pos: group.pos, def })),
  );
  const hasMoreEn = allEnItems.length > INITIAL_EN_DEF_LIMIT;
  const visibleEnItems = enExpanded ? allEnItems : allEnItems.slice(0, INITIAL_EN_DEF_LIMIT);

  const zhGroups = posGroups.filter((group) => group.zhSenses.length > 0);
  const hasMoreZh = zhGroups.length > INITIAL_ZH_GROUP_LIMIT;
  const visibleZhGroups = zhExpanded ? zhGroups : zhGroups.slice(0, INITIAL_ZH_GROUP_LIMIT);

  const defaultDrawer: PopoverDrawer =
    (state.llm.kind === "idle" || state.llm.kind === "error") && offlineEntry ? "dict" : "none";
  const activeDrawer: PopoverDrawer = drawerOverride ?? defaultDrawer;
  const senseCount = zhGroups.length + allEnItems.length;

  const hideChineseGloss = heuristicGlossMode && !glossRevealed;
  const fallbackEnglishHint = allEnItems[0]?.def ?? "先结合语境回忆该词含义，再点击揭晓中文释义";

  const toggleDrawer = (target: Exclude<PopoverDrawer, "none">) => {
    const next: PopoverDrawer = activeDrawer === target ? "none" : target;
    if (next !== "followup") {
      clearActiveInput("followup");
    }
    setDrawerOverride(next);
  };

  const handleToggleManualCtx = () => {
    setShowManualCtx((prev) => {
      const next = !prev;
      if (next) {
        onRequestFocus?.();
      } else {
        clearActiveInput("manual");
      }
      return next;
    });
  };

  const handleManualSubmit = (event: FormEvent) => {
    event.preventDefault();
    const cleaned = manualCtxDraft.trim();
    if (!cleaned) {
      return;
    }
    setShowManualCtx(false);
    setManualCtxDraft("");
    clearActiveInput("manual");
    onSubmitManualContext(cleaned);
  };

  const currentMeaning = state.llm.kind === "ready" ? state.llm.card.contextMeaning : null;
  const isEscalating = state.escalation.kind === "streaming";
  const canEscalate =
    state.llm.kind === "ready" &&
    !state.llm.escalated &&
    !isEscalatedModelLabel(state.llm.modelLabel) &&
    state.llm.escalationAvailable !== false &&
    isEscalatableReason(state.llm.card.escalate) &&
    Boolean(onEscalate);
  const escalateReasonLabel =
    state.llm.kind === "ready" ? formatEscalateReasonLabel(state.llm.card.escalate) : "";

  const triggerFollowup = (question: string) => {
    setDrawerOverride("followup");
    void followup.ask({
      word: state.word,
      contextSentence: state.contextSentence,
      lemma: displayLemma,
      currentMeaning,
      question,
      providerId,
    });
  };

  const handleFollowupSubmit = (event: FormEvent) => {
    event.preventDefault();
    const cleaned = followupDraft.trim();
    if (!cleaned) {
      return;
    }
    setFollowupDraft("");
    followupInputRef.current?.blur();
    clearActiveInput("followup");
    triggerFollowup(cleaned);
  };

  const llmModelLabel = state.llm.kind === "ready" ? state.llm.modelLabel : null;
  const llmTimingLabel =
    state.llm.kind === "ready"
      ? state.llm.cached
        ? "本地缓存"
        : state.llm.latencyMs > 0
          ? `${state.llm.latencyMs} ms`
          : null
      : null;

  const hasMetaDetails =
    tags.length > 0 ||
    collinsStars > 0 ||
    lookupCount !== null ||
    Boolean(prevLookupText) ||
    Boolean(llmModelLabel) ||
    Boolean(llmTimingLabel) ||
    Boolean(state.sourceApp);

  const showMicroGlossHeader =
    canEscalate ||
    isEscalating ||
    state.llm.kind === "streaming" ||
    (state.llm.kind === "ready" && state.llm.card.senseIndex !== undefined);

  return (
    <article className="wp-content wp-variant-c" aria-label={UI_COPY.a11y.wordLookupResult}>
      <header className="wp-header">
        <div className="wp-headword-row">
          <h1 className="wp-headword">{state.word}</h1>
          {showLemmaArrow ? <span className="wp-lemma">→ {displayLemma}</span> : null}
          {offlineEntry?.phonetic ? (
            <span className="wp-phonetic">/{offlineEntry.phonetic}/</span>
          ) : null}
          <button
            type="button"
            className="wp-speak-btn"
            aria-label={UI_COPY.a11y.pronounceWord(state.word)}
            title="朗读发音"
            onClick={() => onSpeak(state.word)}
          >
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" />
              <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
            </svg>
          </button>
          <AnkiSyncButton
            word={state.word}
            scopeKey={state.requestId}
            disabled={state.llm.kind === "streaming"}
            compact
          />
        </div>

        {hasMetaDetails ? (
          <div className={`wp-meta-disclosure${metaOpen ? " is-open" : ""}`}>
            <button
              type="button"
              className="wp-meta-trigger"
              aria-label={UI_COPY.a11y.viewWordMeta}
              aria-expanded={metaOpen}
              data-testid="wp-meta-trigger"
              onClick={(event) => {
                const trigger = event.currentTarget;
                setMetaOpen((prev) => {
                  if (prev) {
                    trigger.blur();
                  }
                  return !prev;
                });
              }}
            >
              详情
            </button>
            <div className="wp-meta-popover" role="tooltip">
              {tags.length > 0 || collinsStars > 0 ? (
                <div className="wp-meta-tags">
                  {tags.map((tag) => (
                    <span key={tag} className="wp-tag">
                      {tag.toUpperCase()}
                    </span>
                  ))}
                  {collinsStars > 0 ? (
                    <span className="wp-tag">
                      Collins <span className="wp-tag-stars">{"★".repeat(collinsStars)}</span>
                    </span>
                  ) : null}
                </div>
              ) : null}
              <dl className="wp-meta-list">
                {lookupCount !== null ? (
                  <div className="wp-meta-item">
                    <dt>查询</dt>
                    <dd>已查 {lookupCount} 次</dd>
                  </div>
                ) : null}
                {prevLookupText ? (
                  <div className="wp-meta-item">
                    <dt>记录</dt>
                    <dd>{prevLookupText}</dd>
                  </div>
                ) : null}
                {llmModelLabel ? (
                  <div className="wp-meta-item">
                    <dt>模型</dt>
                    <dd>{llmModelLabel}</dd>
                  </div>
                ) : null}
                {llmTimingLabel ? (
                  <div className="wp-meta-item">
                    <dt>耗时</dt>
                    <dd>{llmTimingLabel}</dd>
                  </div>
                ) : null}
                {state.sourceApp ? (
                  <div className="wp-meta-item">
                    <dt>来源</dt>
                    <dd>{state.sourceApp}</dd>
                  </div>
                ) : null}
              </dl>
            </div>
          </div>
        ) : null}
      </header>

      {activeDictTabId !== "ecdict" && renderExtraDictTab ? (
        <div className="wp-extra-dict">{renderExtraDictTab(activeDictTabId)}</div>
      ) : (
        <>
          <section className="wp-micro-gloss" aria-live="polite">
            {showMicroGlossHeader ? (
              <div className="wp-section-header">
                <span className="wp-section-title">语境精讲</span>
                <span className="wp-header-right">
                  {canEscalate && !isEscalating ? (
                    <button
                      type="button"
                      className="wp-escalate-pill"
                      data-testid="word-escalate-btn"
                      title={`强模型深度辨析（${escalateReasonLabel}）`}
                      onClick={() => onEscalate?.()}
                    >
                      深度辨析
                    </button>
                  ) : null}
                  {state.llm.kind === "ready" && state.llm.card.senseIndex !== undefined ? (
                    <span className="wp-sense-idx" title="匹配词典义项序号">
                      义项 #{state.llm.card.senseIndex}
                    </span>
                  ) : null}
                  {state.llm.kind === "streaming" ? (
                    <span className="wp-section-whisper">生成中…</span>
                  ) : isEscalating ? (
                    <span className="wp-section-whisper">深度辨析中…</span>
                  ) : null}
                </span>
              </div>
            ) : null}

            {state.llm.kind === "streaming" ? (
              <div className="wp-llm-skeleton" aria-busy="true" aria-label={UI_COPY.a11y.generatingContextGloss}>
                <div className="wp-skel-bar wp-skel-title" />
                <div className="wp-skel-bar wp-skel-body" />
                <div className="wp-skel-bar wp-skel-body-short" />
              </div>
            ) : null}

            {state.llm.kind === "ready" ? (
              hideChineseGloss ? (
                <div className="wp-heuristic-box">
                  <div className="wp-meaning-line">
                    {state.llm.card.pos ? (
                      <span className="wp-pos-badge">{state.llm.card.pos}</span>
                    ) : null}
                    <span className="wp-english-hint">
                      {state.llm.card.englishHint ?? fallbackEnglishHint}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="wp-reveal-btn"
                    data-testid="reveal-chinese-gloss"
                    onClick={() => setGlossRevealed(true)}
                  >
                    显示中文释义
                  </button>
                </div>
              ) : (
                <div className="wp-llm-ready">
                  <div className="wp-meaning-line">
                    {state.llm.card.pos ? (
                      <span className="wp-pos-badge">{state.llm.card.pos}</span>
                    ) : null}
                    <strong className="wp-context-meaning">{state.llm.card.contextMeaning}</strong>
                  </div>
                  {state.llm.card.englishHint ? (
                    <p className="wp-english-hint-sub">{state.llm.card.englishHint}</p>
                  ) : null}
                  {state.llm.card.note ? (
                    <p className="wp-context-note">{state.llm.card.note}</p>
                  ) : null}
                </div>
              )
            ) : null}

            {state.llm.kind === "fallback" ? (
              <div className="wp-inline-state">
                <p className="wp-context-note">{state.llm.card.rawText}</p>
                <button type="button" className="wp-link-btn" onClick={onRetryLlm}>
                  重试
                </button>
              </div>
            ) : null}

            {state.llm.kind === "error" ? (
              <ErrorBanner
                code={state.llm.code}
                message={state.llm.message}
                compact
                onRetry={onRetryLlm}
                onOpenSettings={openSettingsWindow}
              />
            ) : null}

            {state.llm.kind === "idle" ? (
              <div className="wp-inline-state">
                <span>点击重新精讲可调用当前模型补充语境释义</span>
                <button type="button" className="wp-link-btn" onClick={onRetryLlm}>
                  重新精讲
                </button>
              </div>
            ) : null}

            {state.escalation.kind === "streaming" ? (
              <div className="wp-escalation-bar" aria-busy="true">
                <span className="wp-escalation-status">强模型深度辨析中…</span>
                {onCancelEscalation ? (
                  <button
                    type="button"
                    className="wp-link-btn"
                    onClick={() => onCancelEscalation()}
                  >
                    取消
                  </button>
                ) : null}
              </div>
            ) : null}

            {state.escalation.kind === "error" ? (
              <ErrorBanner
                code={state.escalation.code}
                message={state.escalation.message}
                prefix="深度辨析失败"
                compact
                onRetry={onEscalate ? () => onEscalate() : undefined}
                onOpenSettings={openSettingsWindow}
              />
            ) : null}
          </section>

          <section className="wp-context-strip">
            {state.contextSentence ? (
              (() => {
                const ctxSentence = state.contextSentence;
                return (
                  <div className="wp-context-line">
                    <p className="wp-context-quote" title={ctxSentence}>
                      {contextSegments.map((seg, idx) =>
                        seg.highlighted ? (
                          <mark key={idx} className="wp-ctx-mark">
                            {seg.text}
                          </mark>
                        ) : (
                          <Fragment key={idx}>{seg.text}</Fragment>
                        ),
                      )}
                    </p>
                    <button
                      type="button"
                      className="wp-link-btn"
                      onClick={() => onAnalyzeContextSentence(ctxSentence)}
                    >
                      句型分析
                    </button>
                  </div>
                );
              })()
            ) : (
              <div className="wp-context-line">
                <span className="wp-context-meta">未捕获原句，当前展示通用释义</span>
                <button type="button" className="wp-link-btn" onClick={handleToggleManualCtx}>
                  {showManualCtx ? "收起" : "+ 补充原句"}
                </button>
              </div>
            )}

            {showManualCtx ? (
              <form className="wp-manual-form" onSubmit={handleManualSubmit}>
                <input
                  type="text"
                  className="wp-manual-input"
                  value={manualCtxDraft}
                  onFocus={() => handleInputFocus("manual")}
                  onBlur={() => clearActiveInput("manual")}
                  onChange={(e) => setManualCtxDraft(e.target.value)}
                  placeholder="粘贴包含该词的原句以获得语境精讲..."
                  autoFocus
                />
                <button type="submit" className="wp-submit-btn" disabled={!manualCtxDraft.trim()}>
                  精讲
                </button>
              </form>
            ) : null}
          </section>

          {effectiveLookupCount !== null && effectiveLookupCount > 1 ? (
            <WordEncounterTimeline
              word={state.word}
              lookupCount={effectiveLookupCount}
              scopeKey={`${state.requestId}:${state.word.toLowerCase()}:${effectiveLookupCount}`}
              isStreaming={state.llm.kind === "streaming"}
              defaultExpanded={false}
              fallbackSentence={prevLookupSentence}
              compact
              onAnalyzeSentence={onAnalyzeContextSentence}
            />
          ) : null}

          {!offlineEntry ? (
            dictStatus.kind === "downloading" ? (
              <div className="wp-dict-box">
                <div>
                  正在下载离线词典… {formatBytesMb(dictStatus.downloadedBytes)}
                  {dictStatus.totalBytes ? ` / ${formatBytesMb(dictStatus.totalBytes)}` : ""}
                </div>
                <div className="wp-progress-track">
                  <div
                    className="wp-progress-fill"
                    style={{
                      width:
                        dictStatus.totalBytes && dictStatus.totalBytes > 0
                          ? `${Math.min(100, Math.round((dictStatus.downloadedBytes * 100) / dictStatus.totalBytes))}%`
                          : "35%",
                    }}
                  />
                </div>
              </div>
            ) : state.offline?.kind === "dictionary-not-installed" ||
              dictStatus.kind === "missing" ? (
              <div className="wp-dict-box">
                <span>尚未下载离线词典（约 6.3 MB，下载后支持毫秒级本地释义）</span>
                <div>
                  <button type="button" className="wp-submit-btn" onClick={onDownloadDict}>
                    下载离线词典
                  </button>
                </div>
              </div>
            ) : dictStatus.kind === "error" ? (
              <div className="wp-dict-box">
                <span>词典下载失败：{dictStatus.message}</span>
                <div>
                  <button type="button" className="wp-link-btn" onClick={onDownloadDict}>
                    重试下载
                  </button>
                </div>
              </div>
            ) : (
              <p className="wp-empty-text">离线词典未收录该词条，以上由模型语境精讲补充。</p>
            )
          ) : null}

          <section className="wp-drawer-group" aria-label={UI_COPY.a11y.wordDetailsAndFollowup}>
            <div className="wp-drawer-tabs">
              {offlineEntry ? (
                <button
                  type="button"
                  className={`wp-drawer-toggle wp-drawer-tab${activeDrawer === "dict" ? " is-open" : ""}`}
                  aria-expanded={activeDrawer === "dict"}
                  data-testid="wp-dict-toggle"
                  onClick={() => toggleDrawer("dict")}
                >
                  <span className="wp-drawer-label">
                    词典释义
                    {senseCount > 0 ? <span className="wp-drawer-count">{senseCount}</span> : null}
                  </span>
                </button>
              ) : null}
              <button
                type="button"
                className={`wp-drawer-toggle wp-drawer-tab${activeDrawer === "followup" ? " is-open" : ""}`}
                aria-expanded={activeDrawer === "followup"}
                data-testid="wp-followup-toggle"
                onClick={() => toggleDrawer("followup")}
              >
                <span className="wp-drawer-label">
                  追问
                  {followup.state.kind === "streaming" ? (
                    <span className="wp-drawer-count">生成中…</span>
                  ) : followup.state.kind === "ready" ? (
                    <span className="wp-drawer-count">已回复</span>
                  ) : null}
                </span>
              </button>
            </div>

            {activeDrawer === "dict" && offlineEntry ? (
              <div className="wp-drawer-panel">
                <div className="wp-drawer-body">
                  {allEnItems.length > 0 ? (
                    <div className="wp-section">
                      <div className="wp-section-header">
                        <span className="wp-section-title">English</span>
                      </div>
                      <ul className="wp-en-sense-list">
                        {visibleEnItems.map((item, idx) => (
                          <li key={idx} className="wp-en-sense-item">
                            {item.pos ? <span className="wp-en-pos">{item.pos}</span> : null}
                            <span>{item.def}</span>
                            {hasMoreEn && idx === visibleEnItems.length - 1 ? (
                              <button
                                type="button"
                                className="wp-more-btn"
                                onClick={() => setEnExpanded((v) => !v)}
                              >
                                {enExpanded ? UI_COPY.collapse : UI_COPY.expand}
                              </button>
                            ) : null}
                          </li>
                        ))}
                      </ul>
                    </div>
                  ) : null}

                  {zhGroups.length > 0 ? (
                    <div className="wp-section">
                      <div className="wp-section-header">
                        <span className="wp-section-title">简体中文</span>
                      </div>
                      <div className="wp-sense-list">
                        {visibleZhGroups.map((group, idx) => (
                          <div key={`${group.pos}-${idx}`} className="wp-sense-row">
                            <span className="wp-sense-pos">{group.pos || "·"}</span>
                            <span className="wp-sense-text">
                              {group.zhSenses.join("；")}
                              {hasMoreZh && idx === visibleZhGroups.length - 1 ? (
                                <button
                                  type="button"
                                  className="wp-more-btn"
                                  onClick={() => setZhExpanded((v) => !v)}
                                >
                                  {zhExpanded ? UI_COPY.collapse : UI_COPY.expand}
                                </button>
                              ) : null}
                            </span>
                          </div>
                        ))}
                      </div>
                    </div>
                  ) : null}

                  {inflections.length > 0 ? (
                    <div className="wp-exchange-strip" aria-label={UI_COPY.a11y.wordForms}>
                      {inflections.map((inf) => (
                        <span key={inf.code} className="wp-exchange-item">
                          {inf.label}
                          <strong>{inf.value}</strong>
                        </span>
                      ))}
                    </div>
                  ) : null}
                </div>
              </div>
            ) : null}

            {activeDrawer === "followup" ? (
              <div className="wp-drawer-panel">
                <div className="wp-drawer-body wp-followup-body">
                  <div className="wp-followup-chips" role="group" aria-label={UI_COPY.a11y.presetFollowupQuestions}>
                    {WORD_FOLLOWUP_PRESETS.map((preset) => {
                      const isActive =
                        followup.state.kind !== "idle" &&
                        followup.state.question === preset.question;
                      return (
                        <button
                          key={preset.id}
                          type="button"
                          className={`wp-followup-chip${isActive ? " is-active" : ""}`}
                          onClick={() => triggerFollowup(preset.question)}
                        >
                          {preset.label}
                        </button>
                      );
                    })}
                  </div>

                  <form className="wp-manual-form" onSubmit={handleFollowupSubmit}>
                    <input
                      type="text"
                      className="wp-manual-input"
                      ref={followupInputRef}
                      value={followupDraft}
                      onFocus={() => handleInputFocus("followup")}
                      onBlur={() => clearActiveInput("followup")}
                      onChange={(e) => setFollowupDraft(e.target.value)}
                      placeholder="输入追问，如用法或近义词区别..."
                      aria-label={UI_COPY.a11y.customFollowupQuestion}
                    />
                    {followup.state.kind === "streaming" ? (
                      <button
                        type="button"
                        className="wp-followup-cancel-btn"
                        onClick={() => void followup.cancel()}
                      >
                        停止
                      </button>
                    ) : (
                      <button
                        type="submit"
                        className="wp-submit-btn"
                        disabled={!followupDraft.trim()}
                      >
                        提问
                      </button>
                    )}
                  </form>

                  {followup.state.kind !== "idle" ? (
                    <div className="wp-followup-output" aria-live="polite">
                      {followup.state.kind === "streaming" ? (
                        followup.state.streamedText ? (
                          <p className="wp-followup-answer">{followup.state.streamedText}</p>
                        ) : (
                          <div className="wp-llm-skeleton" aria-busy="true" aria-label={UI_COPY.a11y.generatingFollowupAnswer}>
                            <div className="wp-skel-bar wp-skel-body" />
                            <div className="wp-skel-bar wp-skel-body-short" />
                          </div>
                        )
                      ) : null}

                      {followup.state.kind === "ready" ? (
                        <>
                          {followup.state.modelLabel || followup.state.latencyMs > 0 ? (
                            <div className="wp-followup-meta">
                              <span>{followup.state.modelLabel ?? ""}</span>
                              {followup.state.latencyMs > 0 ? (
                                <span>{followup.state.latencyMs} ms</span>
                              ) : null}
                            </div>
                          ) : null}
                          <p className="wp-followup-answer">{followup.state.answer}</p>
                        </>
                      ) : null}

                      {followup.state.kind === "error" ? (
                        (() => {
                          const { code, message, question } = followup.state;
                          return (
                            <ErrorBanner
                              code={code}
                              message={message}
                              compact
                              onRetry={() => triggerFollowup(question)}
                              onOpenSettings={openSettingsWindow}
                            />
                          );
                        })()
                      ) : null}
                    </div>
                  ) : null}
                </div>
              </div>
            ) : null}
          </section>
        </>
      )}
    </article>
  );
}
