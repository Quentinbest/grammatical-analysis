import { UI_COPY } from "../../domain/copy.ts";
import {
  type FlashcardRatingMode,
  type IntervalPreview,
  formatIntervalMs,
} from "../../domain/flashcard.ts";
import type { FsrsRatingValue } from "../../domain/wordLookup.ts";

export interface FlashcardRatingBarProps {
  readonly ratingMode: FlashcardRatingMode;
  readonly intervals: readonly [
    IntervalPreview,
    IntervalPreview,
    IntervalPreview,
    IntervalPreview,
  ];
  readonly busy: boolean;
  readonly onRate: (rating: FsrsRatingValue) => void;
}

interface RatingButtonSpec {
  readonly rating: FsrsRatingValue;
  readonly keyHint: string;
  readonly label: string;
  readonly tone: "again" | "hard" | "good" | "easy";
  readonly preview: IntervalPreview;
}

export function FlashcardRatingBar({
  ratingMode,
  intervals,
  busy,
  onRate,
}: FlashcardRatingBarProps) {
  const buttons: readonly RatingButtonSpec[] =
    ratingMode === "2-key"
      ? [
          {
            rating: 1,
            keyHint: "1",
            label: "忘记",
            tone: "again",
            preview: intervals[0],
          },
          {
            rating: 3,
            keyHint: "2",
            label: "记得",
            tone: "good",
            preview: intervals[2],
          },
        ]
      : [
          {
            rating: 1,
            keyHint: "1",
            label: "忘记",
            tone: "again",
            preview: intervals[0],
          },
          {
            rating: 2,
            keyHint: "2",
            label: "困难",
            tone: "hard",
            preview: intervals[1],
          },
          {
            rating: 3,
            keyHint: "3",
            label: "良好",
            tone: "good",
            preview: intervals[2],
          },
          {
            rating: 4,
            keyHint: "4",
            label: "简单",
            tone: "easy",
            preview: intervals[3],
          },
        ];

  return (
    <div className="fc-rating-wrap">
      <div
        className={`fc-rating-grid mode-${ratingMode}`}
        role="group"
        aria-label={UI_COPY.a11y.flashcardRatingActions}
      >
        {buttons.map((btn) => (
          <button
            key={btn.rating}
            type="button"
            className={`fc-rate-btn tone-${btn.tone}`}
            data-rating={btn.rating}
            disabled={busy}
            onClick={() => onRate(btn.rating)}
          >
            <span className="fc-rate-top">
              <span className="fc-rate-label">{btn.label}</span>
              <kbd className="fc-kbd">{btn.keyHint}</kbd>
            </span>
            <span className="fc-rate-interval">{formatIntervalMs(btn.preview.dueInMs)}</span>
          </button>
        ))}
      </div>
      {ratingMode === "4-key" ? (
        <p className="fc-rating-footnote">
          没想起来请按「忘记 (1)」；「困难 (2)」仅用于费力但想起来的情况
        </p>
      ) : null}
    </div>
  );
}
