import { useEffect, useState } from "react";
import type { RetrievalHit } from "../domain/types.ts";

export interface GrammarStageProgressProps {
  readonly streamedText: string;
  readonly hits: readonly RetrievalHit[];
  readonly startedAtMs: number;
}

const TICK_INTERVAL_MS = 100;
const SLOW_THRESHOLD_SECONDS = 10;

export function GrammarStageProgress({
  streamedText,
  hits,
  startedAtMs,
}: GrammarStageProgressProps) {
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    setNowMs(Date.now());
    const timer = window.setInterval(() => {
      setNowMs(Date.now());
    }, TICK_INTERVAL_MS);
    return () => {
      window.clearInterval(timer);
    };
  }, [startedAtMs]);

  const elapsedSeconds = Math.max(0, (nowMs - startedAtMs) / 1000);
  const charCount = streamedText.length;
  const statusLabel = charCount === 0 ? "正在等待模型响应…" : "正在接收模型输出…";

  return (
    <section className="stage-panel gsp-card">
      <div className="gsp-status">
        <span className="gsp-status-label" aria-live="polite">{statusLabel}</span>
        <span className="gsp-meta" aria-live="off">
          <span>{elapsedSeconds.toFixed(1)}s</span>
          {charCount > 0 ? <span>· {charCount} 字符</span> : null}
        </span>
      </div>

      {elapsedSeconds >= SLOW_THRESHOLD_SECONDS ? (
        <p className="gsp-slow-note" aria-live="polite">耗时较长，可继续等待或点击取消</p>
      ) : null}

      {hits.length > 0 ? (
        <div className="stream-hits">
          {hits.map((hit, idx) => (
            <span key={`${hit.chapter}-${idx}`} className="book-chip">
              {hit.chapter} · {hit.section}
            </span>
          ))}
        </div>
      ) : null}

      <div className="gsp-skel-group" aria-hidden="true">
        <div className="gsp-skel gsp-skel-wide" />
        <div className="gsp-skel gsp-skel-mid" />
        <div className="gsp-skel gsp-skel-short" />
      </div>

      {charCount > 0 ? (
        <details className="gsp-raw-details">
          <summary>查看原始 JSON 流</summary>
          <pre className="stream-preview">{streamedText}</pre>
        </details>
      ) : null}
    </section>
  );
}
