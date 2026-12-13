import type { CardTheme, CustomAction } from "../domain/types.ts";
import type { AnalysisStreamState } from "../hooks/useAnalysisStream.ts";
import { CustomTemplateSandbox } from "./CustomTemplateSandbox/index.ts";
import { UnifiedCard } from "./UnifiedCard/index.ts";

function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function renderCustomHtmlTemplate(
  action: CustomAction,
  sourceText: string,
  rawOutput: string,
  meaning: string,
): string {
  const template =
    action.htmlTemplate ??
    '<section class="custom-output"><h4>{{sourceText}}</h4><div>{{content}}</div></section>';
  const values: Record<string, string> = {
    "{{sourceText}}": escapeHtml(sourceText),
    "{{meaning}}": escapeHtml(meaning),
    "{{content}}": rawOutput,
  };
  return template.replace(
    /\{\{(sourceText|meaning|content)\}\}/g,
    (match) => values[match] ?? match,
  );
}

export interface GrammarStageProps {
  readonly state: AnalysisStreamState;
  readonly actions: readonly CustomAction[];
  readonly activeAction: CustomAction | null;
  readonly theme: CardTheme;
  readonly onAnalyzeClipboard: () => void;
  readonly onRetry: (sourceText: string) => void;
  readonly onSpeak: (text: string) => void;
}

export function GrammarStage({
  state,
  actions,
  activeAction,
  theme,
  onAnalyzeClipboard,
  onRetry,
  onSpeak,
}: GrammarStageProps) {
  const resultAction =
    state.kind === "ready" || state.kind === "fallback"
      ? ((state.actionId ? actions.find((a) => a.id === state.actionId) : null) ?? activeAction)
      : null;

  return (
    <>
      {state.kind === "idle" ? (
        <section className="stage-panel empty-state">
          <p>
            Select an English sentence in any app and click <strong>句型分析</strong>, press{" "}
            <kbd>Alt+E</kbd> / <kbd>Cmd+Shift+E</kbd>, or enter a sentence above.
          </p>
          <div className="empty-state-actions">
            <button type="button" className="app-btn" onClick={onAnalyzeClipboard}>
              分析当前剪贴板
            </button>
          </div>
        </section>
      ) : null}

      {state.kind === "streaming" ? (
        <section className="stage-panel" aria-live="polite">
          <div className="stream-status">
            <span>
              {state.streamedText.length === 0
                ? "Waiting for model response..."
                : "Streaming analysis..."}
            </span>
            {state.streamedText.length > 0 ? <span>{state.streamedText.length} chars</span> : null}
          </div>
          {state.hits.length > 0 ? (
            <div className="stream-hits">
              {state.hits.map((hit, idx) => (
                <span key={`${hit.chapter}-${idx}`} className="book-chip">
                  {hit.chapter} · {hit.section}
                </span>
              ))}
            </div>
          ) : null}
          {state.streamedText.length > 0 ? (
            <pre className="stream-preview">{state.streamedText}</pre>
          ) : null}
        </section>
      ) : null}

      {state.kind === "error" ? (
        <div className="error-banner" role="alert">
          <span>
            <strong>[{state.code}]</strong> {state.message}
          </span>
          <button type="button" className="app-btn" onClick={() => onRetry(state.sourceText)}>
            Retry
          </button>
        </div>
      ) : null}

      {state.kind === "ready" || state.kind === "fallback" ? (
        resultAction?.renderMode === "custom-html" ? (
          <section className="stage-panel">
            <CustomTemplateSandbox
              html={renderCustomHtmlTemplate(
                resultAction,
                state.sourceText,
                state.rawJson,
                state.card.meaning,
              )}
              css={resultAction.cssTemplate}
              theme={theme}
            />
          </section>
        ) : (
          <UnifiedCard card={state.card} theme={theme} onSpeak={onSpeak} />
        )
      ) : null}
    </>
  );
}
