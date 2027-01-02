import { UI_COPY } from "../../domain/copy.ts";
import {
  type FlashcardReviewItem,
  computeCurrentRetrievability,
  computeForgettingCurvePoints,
} from "../../domain/flashcard.ts";

export interface FsrsTelemetryDrawerProps {
  readonly item: FlashcardReviewItem;
  readonly desiredRetention: number;
}

const RATING_LABELS: Readonly<Record<number, string>> = {
  1: "忘记",
  2: "困难",
  3: "良好",
  4: "简单",
};

export function FsrsTelemetryDrawer({
  item,
  desiredRetention,
}: FsrsTelemetryDrawerProps) {
  const { fsrs, recentLogs } = item;
  const stability = fsrs?.stability ?? 1.0;
  const retrievability = computeCurrentRetrievability(fsrs);
  const curve = computeForgettingCurvePoints(stability, desiredRetention, 24);

  const width = 420;
  const height = 76;
  const padLeft = 10;
  const padRight = 10;
  const padTop = 16;
  const padBottom = 10;
  const plotWidth = width - padLeft - padRight;
  const plotHeight = height - padTop - padBottom;
  const minR = 0.6;

  const toX = (day: number) =>
    padLeft + (Math.min(curve.horizonDays, Math.max(0, day)) / curve.horizonDays) * plotWidth;
  const toY = (r: number) =>
    padTop + (1 - (Math.min(1, Math.max(minR, r)) - minR) / (1 - minR)) * plotHeight;

  const pathD = curve.points
    .map((pt, idx) => `${idx === 0 ? "M" : "L"}${toX(pt.day).toFixed(1)},${toY(pt.retrievability).toFixed(1)}`)
    .join(" ");

  const targetY = toY(desiredRetention);
  const targetX = toX(curve.targetDay);
  const retentionPercent = Math.round(desiredRetention * 100);
  const lastLog = recentLogs[0] ?? null;

  return (
    <aside className="fc-telemetry-drawer" aria-label={UI_COPY.a11y.fsrsForgettingCurve}>
      <div className="fc-telemetry-metrics">
        <div className="fc-metric">
          <span className="fc-metric-label">稳定性 S</span>
          <strong className="fc-metric-val">
            {fsrs ? `${fsrs.stability.toFixed(1)} 天` : "新卡"}
          </strong>
        </div>
        <div className="fc-metric">
          <span className="fc-metric-label">难度 D</span>
          <strong className="fc-metric-val">
            {fsrs ? fsrs.difficulty.toFixed(2) : "—"}
          </strong>
        </div>
        <div className="fc-metric">
          <span className="fc-metric-label">当前提取率 R</span>
          <strong className="fc-metric-val">
            {retrievability !== null ? `${Math.round(retrievability * 100)}%` : "—"}
          </strong>
        </div>
        <div className="fc-metric">
          <span className="fc-metric-label">复习 / 遗忘</span>
          <strong className="fc-metric-val">
            {fsrs ? `${fsrs.reps} / ${fsrs.lapses}` : "0 / 0"}
          </strong>
        </div>
      </div>

      <div className="fc-curve-wrap">
        <svg
          className="fc-curve-svg"
          viewBox={`0 0 ${width} ${height}`}
          role="img"
          aria-label={UI_COPY.a11y.fsrsForgettingCurve}
        >
          <line
            x1={padLeft}
            y1={targetY}
            x2={width - padRight}
            y2={targetY}
            className="fc-curve-threshold"
          />
          <path d={pathD} className="fc-curve-path" fill="none" />
          <circle cx={targetX} cy={targetY} r="3" className="fc-curve-dot" />
          <text
            x={width - padRight}
            y={Math.max(12, targetY - 4)}
            textAnchor="end"
            className="fc-curve-label"
          >
            {`目标 R=${retentionPercent}%`}
          </text>
        </svg>
      </div>

      {lastLog ? (
        <div className="fc-last-log">
          上次评分：{RATING_LABELS[lastLog.rating] ?? lastLog.rating} · 间隔{" "}
          {lastLog.scheduledDays < 1
            ? `${Math.max(1, Math.round(lastLog.scheduledDays * 24))} 小时`
            : `${Math.round(lastLog.scheduledDays)} 天`}
          {" · "}S → {lastLog.newStability.toFixed(1)} 天
        </div>
      ) : (
        <div className="fc-last-log">尚无历史复习记录（首次复习将建立 FSRS-6 基线）</div>
      )}
    </aside>
  );
}
