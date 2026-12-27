import { useEffect, useRef, useState } from "react";
import { UI_COPY } from "../domain/copy.ts";
import { resolveActiveParse } from "../domain/dualParseViewModel.ts";
import type { CardTheme, CustomAction, ParseViewMode, ProviderId } from "../domain/types.ts";
import type { AnalysisStreamState } from "../hooks/useAnalysisStream.ts";
import { useAlternativeParse } from "../hooks/useAlternativeParse.ts";
import { CustomTemplateSandbox } from "./CustomTemplateSandbox/index.ts";
import { ErrorBanner } from "./ErrorBanner.tsx";
import { GrammarStageProgress } from "./GrammarStageProgress.tsx";
import { FidelityWarningBanner } from "./UnifiedCard/FidelityWarningBanner.tsx";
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
  readonly providerId?: ProviderId | null;
  readonly onAnalyzeClipboard: () => void;
  readonly onRetry: (sourceText: string) => void;
  readonly onSpeak: (text: string) => void;
  readonly onOpenSettings?: () => void;
}

export function GrammarStage({
  state,
  actions,
  activeAction,
  theme,
  providerId,
  onAnalyzeClipboard,
  onRetry,
  onSpeak,
  onOpenSettings,
}: GrammarStageProps) {
  const structuredCard =
    state.kind === "ready" && state.card.kind === "structured" ? state.card : null;
  const altParse = useAlternativeParse(structuredCard, { providerId });
  const [parseModeState, setParseModeState] = useState<{
    readonly card: typeof structuredCard;
    readonly mode: ParseViewMode;
  }>({ card: structuredCard, mode: "primary" });
  const autoSwitchOnReadyRef = useRef(false);

  const parseMode: ParseViewMode =
    parseModeState.card === structuredCard ? parseModeState.mode : "primary";

  const setParseMode = (mode: ParseViewMode) => {
    setParseModeState({ card: structuredCard, mode });
  };

  useEffect(() => {
    setParseModeState({ card: structuredCard, mode: "primary" });
    autoSwitchOnReadyRef.current = false;
  }, [structuredCard]);

  useEffect(() => {
    if (
      autoSwitchOnReadyRef.current &&
      altParse.state.kind === "ready" &&
      altParse.state.result.hasAlternative &&
      altParse.state.result.alternative !== null
    ) {
      autoSwitchOnReadyRef.current = false;
      setParseModeState({ card: structuredCard, mode: "alternative" });
    } else if (altParse.state.kind === "error" || altParse.state.kind === "idle") {
      autoSwitchOnReadyRef.current = false;
    }
  }, [altParse.state, structuredCard]);

  const activeAlternative =
    altParse.state.kind === "ready" && altParse.state.result.hasAlternative
      ? altParse.state.result.alternative
      : null;
  const activeCardForFidelity = structuredCard
    ? resolveActiveParse(structuredCard, activeAlternative, parseMode).card
    : null;
  const startedAtRef = useRef<number | null>(null);
  const streamRequestIdRef = useRef<string | null>(null);
  if (state.kind === "streaming") {
    if (startedAtRef.current === null || streamRequestIdRef.current !== state.requestId) {
      startedAtRef.current = Date.now();
      streamRequestIdRef.current = state.requestId;
    }
  } else {
    startedAtRef.current = null;
    streamRequestIdRef.current = null;
  }

  const resultAction =
    state.kind === "ready" || state.kind === "fallback"
      ? ((state.actionId ? actions.find((a) => a.id === state.actionId) : null) ?? activeAction)
      : null;

  return (
    <>
      {state.kind === "idle" ? (
        <section className="stage-panel empty-state">
          <p>
            {UI_COPY.emptyStateBeforeAction}
            <strong>{UI_COPY.pillGrammar}</strong>
            {UI_COPY.emptyStateBetweenActionAndShortcut}
            <kbd>Alt+E</kbd> / <kbd>Cmd+Shift+E</kbd>
            {UI_COPY.emptyStateAfterShortcut}
          </p>
          <div className="empty-state-actions">
            <button type="button" className="app-btn" onClick={onAnalyzeClipboard}>
              分析当前剪贴板
            </button>
          </div>
        </section>
      ) : null}

      {state.kind === "streaming" ? (
        <GrammarStageProgress
          streamedText={state.streamedText}
          hits={state.hits}
          startedAtMs={startedAtRef.current ?? Date.now()}
        />
      ) : null}

      {state.kind === "error" ? (
        <ErrorBanner
          code={state.code}
          message={state.message}
          onRetry={() => onRetry(state.sourceText)}
          onOpenSettings={onOpenSettings}
        />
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
          <>
            {activeCardForFidelity ? (
              <FidelityWarningBanner
                card={activeCardForFidelity}
                onRepair={() => onRetry(state.sourceText)}
              />
            ) : null}
            <UnifiedCard
              card={state.card}
              theme={theme}
              onSpeak={onSpeak}
              parseMode={parseMode}
              onParseModeChange={setParseMode}
              alternativeState={altParse.state}
              onGenerateAlternative={() => {
                autoSwitchOnReadyRef.current = true;
                void altParse.generate();
              }}
              onCancelAlternative={() => {
                autoSwitchOnReadyRef.current = false;
                void altParse.cancel();
              }}
            />
          </>
        )
      ) : null}
    </>
  );
}
