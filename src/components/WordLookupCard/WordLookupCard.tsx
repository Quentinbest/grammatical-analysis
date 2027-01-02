import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, Fragment, type ReactNode, useEffect, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import type {
  QuickCreateFlashcardInput,
  QuickCreateFlashcardResult,
} from "../../domain/flashcard.ts";
import { handleRovingKeyDown } from "../../domain/rovingFocus.ts";
import { isTauriRuntime } from "../../domain/windowAppearance.ts";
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
import { AnkiSyncButton } from "../AnkiSyncButton.tsx";
import { WordEncounterTimeline } from "../WordEncounterTimeline/WordEncounterTimeline.tsx";
import "./WordLookupCard.css";

export interface WordDictTabItem {
  readonly id: string;
  readonly label: string;
  readonly badge?: string;
}

export interface WordLookupCardProps {
  readonly state: Extract<WordLookupState, { readonly kind: "active" }>;
  readonly dictStatus: DictStatus;
  readonly heuristicGlossMode?: boolean;
  readonly providerId?: string | null;
  readonly followupTransport?: WordFollowupTransport;
  readonly onSpeak: (text: string) => void;
  readonly onRetryLlm: () => void;
  readonly onDownloadDict: () => void;
  readonly onEscalate?: () => void;
  readonly onCancelEscalation?: () => void;
  readonly onAnalyzeContextSentence: (sentence: string) => void;
  readonly onSubmitManualContext: (sentence: string) => void;
  readonly extraDictTabs?: readonly WordDictTabItem[];
  readonly activeDictTabId?: string;
  readonly onSelectDictTab?: (tabId: string) => void;
  readonly renderExtraDictTab?: (tabId: string) => ReactNode;
}

function formatBytesMb(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function WordLookupCard({
  state,
  dictStatus,
  heuristicGlossMode = false,
  providerId = null,
  followupTransport,
  onSpeak,
  onRetryLlm,
  onDownloadDict,
  onEscalate,
  onCancelEscalation,
  onAnalyzeContextSentence,
  onSubmitManualContext,
  extraDictTabs = [],
  activeDictTabId,
  onSelectDictTab,
  renderExtraDictTab,
}: WordLookupCardProps) {
  const [showManualCtx, setShowManualCtx] = useState(false);
  const [manualCtxDraft, setManualCtxDraft] = useState("");
  const [localTabId, setLocalTabId] = useState("ecdict");
  const [glossRevealed, setGlossRevealed] = useState(false);
  const [followupDraft, setFollowupDraft] = useState("");
  const [flashcardState, setFlashcardState] = useState<"idle" | "saving" | "saved" | "error">("idle");
  const [flashcardGeneratedExample, setFlashcardGeneratedExample] = useState(false);
  const [flashcardAlreadyExisted, setFlashcardAlreadyExisted] = useState(false);
  const followup = useWordFollowup({
    scopeKey: state.requestId,
    requestIdPrefix: "word-fu-main-",
    transport: followupTransport,
  });

  useEffect(() => {
    setFlashcardState("idle");
    setFlashcardGeneratedExample(false);
    setFlashcardAlreadyExisted(false);
  }, [state.requestId]);

  const resolvedTabId = activeDictTabId ?? localTabId;
  const handleTabSelect = (tabId: string) => {
    setLocalTabId(tabId);
    onSelectDictTab?.(tabId);
  };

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

  const firstEnDef = posGroups.flatMap((g) => g.enDefs)[0];
  const hideChineseGloss = heuristicGlossMode && !glossRevealed;
  const fallbackEnglishHint = firstEnDef ?? "先结合语境回忆该词含义，再点击揭晓中文释义";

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
    triggerFollowup(cleaned);
  };

  const handleQuickAddFlashcard = async () => {
    if (flashcardState === "saving" || flashcardState === "saved") return;
    const structured = state.llm.kind === "ready" ? state.llm.card : null;
    const input: QuickCreateFlashcardInput = {
      word: state.word,
      lemma: structured?.lemma || offlineEntry?.matchedLemma || state.word.toLowerCase(),
      pos: structured?.pos || offlineEntry?.pos || "",
      phonetic: offlineEntry?.phonetic || "",
      sourceSentence: state.contextSentence ?? "",
      senseMeaning: structured?.contextMeaning || offlineEntry?.translation.split(/\r?\n/)[0] || "",
      dictGloss: offlineEntry?.translation || "",
      sourceApp: state.sourceApp ?? "",
    };
    setFlashcardState("saving");
    setFlashcardGeneratedExample(false);
    setFlashcardAlreadyExisted(false);
    try {
      const res: QuickCreateFlashcardResult = isTauriRuntime()
        ? await invoke<QuickCreateFlashcardResult>("quick_create_flashcard", { input })
        : {
            card: {
              id: `local-fc-${Date.now()}`,
              word: input.word,
              wordLower: input.word.toLowerCase(),
              lemma: input.lemma ?? "",
              pos: input.pos ?? "",
              phonetic: input.phonetic ?? "",
              sourceSentence: input.sourceSentence || `Example with ${input.word}.`,
              contextHash: "local",
              senseMeaning: input.senseMeaning || input.word,
              dictGloss: input.dictGloss ?? "",
              sourceApp: input.sourceApp ?? "",
              status: "active",
              learningStep: null,
              createdAt: Date.now(),
              updatedAt: Date.now(),
            },
            generatedExample: !(input.sourceSentence ?? "").trim(),
          };
      setFlashcardAlreadyExisted(Boolean(res.alreadyExisted));
      setFlashcardGeneratedExample(Boolean(res.generatedExample));
      setFlashcardState("saved");
    } catch {
      setFlashcardState("error");
    }
  };

  const allTabs: WordDictTabItem[] = [
    { id: "ecdict", label: "ECDICT 简明" },
    ...extraDictTabs,
  ];
  const effectiveTabId = allTabs.some((t) => t.id === resolvedTabId) ? resolvedTabId : "ecdict";

  return (
    <article className="card word-lookup-card word-variant-d" aria-label={UI_COPY.a11y.wordLookupResult}>
      <header className="word-card-header">
        <div className="word-card-header-top">
          <div className="word-card-title-row">
            <h2 className="word-headword">{state.word}</h2>
            {showLemmaArrow ? <span className="word-lemma-chip">→ {displayLemma}</span> : null}
            {offlineEntry?.phonetic ? (
              <span className="word-phonetic">/{offlineEntry.phonetic}/</span>
            ) : null}
            <button
              type="button"
              className="word-speak-btn"
              aria-label={UI_COPY.a11y.pronounceWord(state.word)}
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
          <div className="word-card-header-actions">
            {state.lookupCount !== null && state.lookupCount > 0 ? (
              <span className="word-count-chip">已查 {state.lookupCount} 次</span>
            ) : null}
            <button
              type="button"
              className={`word-fc-btn${flashcardState === "saved" ? " is-saved" : ""}`}
              disabled={
                flashcardState === "saving" ||
                flashcardState === "saved" ||
                state.llm.kind === "streaming"
              }
              aria-label={UI_COPY.a11y.addCurrentWordToFlashcard}
              title="一键加入义项闪卡"
              onClick={() => void handleQuickAddFlashcard()}
            >
              {flashcardState === "saving"
                ? "加入中..."
                : flashcardState === "saved"
                  ? flashcardAlreadyExisted
                    ? "已在闪卡中"
                    : flashcardGeneratedExample
                      ? "已加入（已生成例句）"
                      : "已加入 ✓"
                  : flashcardState === "error"
                    ? "重试闪卡"
                    : "+ 闪卡"}
            </button>
            <AnkiSyncButton
              word={state.word}
              scopeKey={state.requestId}
              disabled={state.llm.kind === "streaming"}
              compact
            />
          </div>
        </div>

        {tags.length > 0 || collinsStars > 0 ? (
          <div className="word-meta-chips">
            {tags.map((tag) => (
              <span key={tag} className="word-tag-chip">
                {tag.toUpperCase()}
              </span>
            ))}
            {collinsStars > 0 ? (
              <span className="word-tag-chip">Collins {"★".repeat(collinsStars)}</span>
            ) : null}
          </div>
        ) : null}
      </header>

      <div className="word-editorial-grid">
        <div className="word-col-primary">
          <section className="word-context-strip">
            {state.contextSentence ? (
              (() => {
                const ctxSentence = state.contextSentence;
                return (
                  <>
                    <p className="word-context-quote">
                      {contextSegments.map((seg, idx) =>
                        seg.highlighted ? (
                          <mark key={idx} className="word-ctx-mark">
                            {seg.text}
                          </mark>
                        ) : (
                          <Fragment key={idx}>{seg.text}</Fragment>
                        ),
                      )}
                    </p>
                    <div className="word-context-actions">
                      <span className="word-source-app">
                        {prevLookupText ?? (state.sourceApp ? `来源：${state.sourceApp}` : "")}
                      </span>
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
              })()
            ) : (
              <div className="word-context-missing">
                <span>{prevLookupText ?? "未捕获原句，当前展示通用释义"}</span>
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

          {state.lookupCount !== null && state.lookupCount > 1 ? (
            <WordEncounterTimeline
              word={state.word}
              lookupCount={state.lookupCount}
              scopeKey={`${state.requestId}:${state.word.toLowerCase()}:${state.lookupCount}`}
              isStreaming={state.llm.kind === "streaming"}
              defaultExpanded={false}
              fallbackSentence={prevLookupSentence}
              onAnalyzeSentence={onAnalyzeContextSentence}
            />
          ) : null}

          <section className="word-llm-panel" aria-live="polite">
            <div className="word-section-label">
              <span
                className="word-section-model-label"
                title={
                  state.llm.kind === "ready" && state.llm.modelLabel
                    ? `语境精讲 · ${state.llm.modelLabel}`
                    : "语境精讲"
                }
              >
                语境精讲
                {state.llm.kind === "ready" && state.llm.modelLabel
                  ? ` · ${state.llm.modelLabel}`
                  : ""}
              </span>
              <span className="word-section-meta">
                {canEscalate && !isEscalating ? (
                  <button
                    type="button"
                    className="word-escalate-pill"
                    data-testid="word-escalate-btn"
                    title={`强模型深度辨析（${escalateReasonLabel}）`}
                    onClick={() => onEscalate?.()}
                  >
                    深度辨析
                  </button>
                ) : null}
                {state.llm.kind === "ready" && state.llm.card.senseIndex !== undefined ? (
                  <span className="word-sense-idx-chip">义项 #{state.llm.card.senseIndex}</span>
                ) : null}
                {state.llm.kind === "streaming" ? (
                  <span className="word-latency">快模型生成中…</span>
                ) : isEscalating ? (
                  <span className="word-latency">深度辨析中…</span>
                ) : state.llm.kind === "ready" ? (
                  <span className="word-latency">
                    {state.llm.cached
                      ? "本地缓存"
                      : state.llm.latencyMs > 0
                        ? `${state.llm.latencyMs} ms`
                        : ""}
                  </span>
                ) : null}
              </span>
            </div>

            {state.llm.kind === "streaming" ? (
              <div className="word-llm-skeleton" aria-busy="true" aria-label={UI_COPY.a11y.generatingContextGloss}>
                <div className="word-skel-bar word-skel-title" />
                <div className="word-skel-bar word-skel-body" />
                <div className="word-skel-bar word-skel-body-short" />
              </div>
            ) : null}

            {state.llm.kind === "ready" ? (
              hideChineseGloss ? (
                <div className="word-heuristic-panel">
                  <div className="word-meaning-line">
                    {state.llm.card.pos ? (
                      <span className="word-pos-chip">{state.llm.card.pos}</span>
                    ) : null}
                    <span className="word-english-hint">
                      {state.llm.card.englishHint ?? fallbackEnglishHint}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="word-reveal-btn"
                    data-testid="reveal-chinese-gloss"
                    onClick={() => setGlossRevealed(true)}
                  >
                    显示中文释义
                  </button>
                </div>
              ) : (
                <div className="word-llm-ready">
                  <div className="word-meaning-line">
                    {state.llm.card.pos ? (
                      <span className="word-pos-chip">{state.llm.card.pos}</span>
                    ) : null}
                    <strong className="word-context-meaning">
                      {state.llm.card.contextMeaning}
                    </strong>
                  </div>
                  {state.llm.card.englishHint ? (
                    <p className="word-english-hint-sub">{state.llm.card.englishHint}</p>
                  ) : null}
                  {state.llm.card.note ? (
                    <p className="word-context-note">{state.llm.card.note}</p>
                  ) : null}
                </div>
              )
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

            {state.escalation.kind === "streaming" ? (
              <div className="word-escalation-bar" aria-busy="true">
                <span>强模型深度辨析中…</span>
                {onCancelEscalation ? (
                  <button
                    type="button"
                    className="word-inline-btn"
                    onClick={() => onCancelEscalation()}
                  >
                    取消
                  </button>
                ) : null}
              </div>
            ) : null}

            {state.escalation.kind === "error" ? (
              <div className="word-llm-error" role="alert">
                <span>
                  深度辨析失败 [{state.escalation.code}] {state.escalation.message}
                </span>
                {onEscalate ? (
                  <button
                    type="button"
                    className="word-inline-btn"
                    onClick={() => onEscalate()}
                  >
                    重试
                  </button>
                ) : null}
              </div>
            ) : null}
          </section>

          <section className="word-followup-panel" aria-label={UI_COPY.a11y.wordFollowup}>
            <div className="word-section-label">
              <span>
                追问
                {followup.state.kind === "ready" && followup.state.modelLabel
                  ? ` · ${followup.state.modelLabel}`
                  : ""}
              </span>
              <span className="word-section-meta">
                {followup.state.kind === "streaming" ? (
                  <span className="word-latency">深度模型生成中…</span>
                ) : followup.state.kind === "ready" && followup.state.latencyMs > 0 ? (
                  <span className="word-latency">{followup.state.latencyMs} ms</span>
                ) : null}
              </span>
            </div>

            <div className="word-followup-chips" role="group" aria-label={UI_COPY.a11y.presetFollowupQuestions}>
              {WORD_FOLLOWUP_PRESETS.map((preset) => {
                const isActive =
                  followup.state.kind !== "idle" &&
                  followup.state.question === preset.question;
                return (
                  <button
                    key={preset.id}
                    type="button"
                    className={`word-followup-chip${isActive ? " is-active" : ""}`}
                    onClick={() => triggerFollowup(preset.question)}
                  >
                    {preset.label}
                  </button>
                );
              })}
            </div>

            <form className="word-followup-form" onSubmit={handleFollowupSubmit}>
              <input
                type="text"
                className="sentence-input word-followup-input"
                value={followupDraft}
                onChange={(e) => setFollowupDraft(e.target.value)}
                placeholder="输入追问，例如：近义词区别或地道搭配..."
                aria-label={UI_COPY.a11y.customFollowupQuestion}
              />
              {followup.state.kind === "streaming" ? (
                <button
                  type="button"
                  className="app-btn"
                  onClick={() => void followup.cancel()}
                >
                  停止
                </button>
              ) : (
                <button type="submit" className="app-btn primary" disabled={!followupDraft.trim()}>
                  提问
                </button>
              )}
            </form>

            {followup.state.kind !== "idle" ? (
              <div className="word-followup-output" aria-live="polite">
                {followup.state.kind === "streaming" ? (
                  followup.state.streamedText ? (
                    <p className="word-followup-answer">{followup.state.streamedText}</p>
                  ) : (
                    <div className="word-llm-skeleton" aria-busy="true" aria-label={UI_COPY.a11y.generatingFollowupAnswer}>
                      <div className="word-skel-bar word-skel-body" />
                      <div className="word-skel-bar word-skel-body-short" />
                    </div>
                  )
                ) : null}

                {followup.state.kind === "ready" ? (
                  <p className="word-followup-answer">{followup.state.answer}</p>
                ) : null}

                {followup.state.kind === "error" ? (
                  (() => {
                    const retryQuestion = followup.state.question;
                    return (
                      <div className="word-llm-error" role="alert">
                        <span>
                          [{followup.state.code}] {followup.state.message}
                        </span>
                        <button
                          type="button"
                          className="word-inline-btn"
                          onClick={() => triggerFollowup(retryQuestion)}
                        >
                          重试
                        </button>
                      </div>
                    );
                  })()
                ) : null}
              </div>
            ) : null}
          </section>
        </div>

        <section className="word-col-reference word-offline-panel">
          <div
            className="word-dict-tabs"
            role="tablist"
            aria-label={UI_COPY.a11y.dictionarySources}
            onKeyDown={(e) => handleRovingKeyDown(e.currentTarget, e, '[role="tab"]:not(:disabled)', "horizontal", true)}
          >
            {allTabs.map((tab) => {
              const active = tab.id === effectiveTabId;
              return (
                <button
                  key={tab.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  className={`word-dict-tab${active ? " is-active" : ""}`}
                  onClick={() => handleTabSelect(tab.id)}
                >
                  <span>{tab.label}</span>
                  {tab.badge ? <span className="word-dict-tab-badge">{tab.badge}</span> : null}
                </button>
              );
            })}
          </div>

          {effectiveTabId !== "ecdict" && renderExtraDictTab ? (
            <div className="word-extra-dict-body">{renderExtraDictTab(effectiveTabId)}</div>
          ) : offlineEntry ? (
            <div className="word-ecdict-body">
              <div className="word-pos-table">
                {posGroups.map((group, idx) => (
                  <div key={`${group.pos}-${idx}`} className="word-pos-row">
                    <span className="word-pos-col">{group.pos || "·"}</span>{" "}
                    <div className="word-pos-content">
                      <div className="word-pos-senses">{group.zhSenses.join("；")}</div>
                      {group.enDefs.length > 0 ? (
                        <ul className="word-en-def-list">
                          {group.enDefs.map((def, defIdx) => (
                            <li key={defIdx}>{def}</li>
                          ))}
                        </ul>
                      ) : null}
                    </div>
                  </div>
                ))}
              </div>
              {inflections.length > 0 ? (
                <div className="word-exchange-strip" aria-label={UI_COPY.a11y.wordForms}>
                  {inflections.map((inf) => (
                    <span key={inf.code} className="word-exchange-item">
                      {inf.label}
                      <strong>{inf.value}</strong>
                    </span>
                  ))}
                </div>
              ) : null}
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
      </div>
    </article>
  );
}
