import { describe, expect, it } from "vitest";
import {
  EMPTY_SESSION_STATS,
  buildDemoFlashcardQueue,
  computeCurrentRetrievability,
  computeForgettingCurvePoints,
  createInitialReviewStage,
  formatIntervalMs,
  getTotalDueCount,
  highlightTargetWordParts,
  parseBulkFlashcardText,
  recordSessionRating,
  revealReviewStage,
  setEditingMeaning,
  undoSessionRating,
} from "../flashcard.ts";

describe("flashcard domain helpers", () => {
  it("formats interval durations cleanly across minutes, hours, days, months, and years", () => {
    expect(formatIntervalMs(0)).toBe("立刻");
    expect(formatIntervalMs(30_000)).toBe("< 1 分钟");
    expect(formatIntervalMs(60_000)).toBe("1 分钟");
    expect(formatIntervalMs(10 * 60_000)).toBe("10 分钟");
    expect(formatIntervalMs(3 * 3_600_000)).toBe("3 小时");
    expect(formatIntervalMs(86_400_000)).toBe("1 天");
    expect(formatIntervalMs(14 * 86_400_000)).toBe("14 天");
    expect(formatIntervalMs(60 * 86_400_000)).toBe("2 个月");
    expect(formatIntervalMs(438 * 86_400_000)).toBe("1.2 年");
  });

  it("computes FSRS-6 retrievability and monotonically decreasing forgetting curve points", () => {
    const now = 1_700_000_000_000;
    expect(computeCurrentRetrievability(null, now)).toBeNull();

    const rAtZero = computeCurrentRetrievability(
      {
        cardId: "sense:fc-1",
        stability: 10,
        difficulty: 5,
        dueAt: now + 10 * 86_400_000,
        reps: 2,
        lapses: 0,
        updatedAt: now,
      },
      now,
    );
    expect(rAtZero).toBeCloseTo(1, 5);

    const rAtStability = computeCurrentRetrievability(
      {
        cardId: "sense:fc-1",
        stability: 10,
        difficulty: 5,
        dueAt: now,
        reps: 2,
        lapses: 0,
        updatedAt: now - 10 * 86_400_000,
      },
      now,
    );
    expect(rAtStability).toBeCloseTo(0.9, 3);

    const curve = computeForgettingCurvePoints(10, 0.9, 10);
    expect(curve.points).toHaveLength(11);
    expect(curve.points[0]?.retrievability).toBeCloseTo(1, 5);
    expect(curve.targetDay).toBeCloseTo(10, 2);
    for (let i = 1; i < curve.points.length; i += 1) {
      expect(curve.points[i]!.retrievability).toBeLessThanOrEqual(
        curve.points[i - 1]!.retrievability,
      );
    }
  });

  it("highlights target word and lemma occurrences on word boundaries", () => {
    const parts = highlightTargetWordParts(
      "The committee agreed to execute the agreement, not reexecute it.",
      "execute",
    );
    expect(parts).toEqual([
      { text: "The committee agreed to ", highlighted: false },
      { text: "execute", highlighted: true },
      { text: " the agreement, not reexecute it.", highlighted: false },
    ]);

    const lemmaParts = highlightTargetWordParts(
      "Enthusiasm was tempered by concerns.",
      "temper",
      "tempered",
    );
    expect(lemmaParts.some((p) => p.highlighted && p.text === "tempered")).toBe(true);
  });

  it("transitions ReviewStage and tracks session stats with undo", () => {
    const demo = buildDemoFlashcardQueue(1_700_000_000_000);
    expect(getTotalDueCount(demo.summary)).toBe(2);

    const emptyStage = createInitialReviewStage([], demo.summary);
    expect(emptyStage.kind).toBe("empty");

    const frontStage = createInitialReviewStage(demo.queue, demo.summary);
    expect(frontStage.kind).toBe("front");

    const revealed = revealReviewStage(frontStage);
    expect(revealed.kind).toBe("revealed");
    if (revealed.kind === "revealed") {
      expect(revealed.editingMeaning).toBe(false);
    }

    const editing = setEditingMeaning(revealed, true);
    expect(editing.kind).toBe("revealed");
    if (editing.kind === "revealed") {
      expect(editing.editingMeaning).toBe(true);
    }

    // Cannot edit when not revealed
    expect(setEditingMeaning(frontStage, true)).toBe(frontStage);

    let stats = recordSessionRating(EMPTY_SESSION_STATS, 3);
    stats = recordSessionRating(stats, 1);
    expect(stats).toEqual({
      reviewedCount: 2,
      againCount: 1,
      hardCount: 0,
      goodCount: 1,
      easyCount: 0,
    });
    stats = undoSessionRating(stats, 1);
    expect(stats).toEqual({
      reviewedCount: 1,
      againCount: 0,
      hardCount: 0,
      goodCount: 1,
      easyCount: 0,
    });
  });

  it("parses bulk flashcard text across TSV, pipe, comma, single-word, and comment lines", () => {
    const raw = [
      "# comment line should be ignored",
      "",
      "sanction\t批准；认可\tThe board refused to sanction the overrun.",
      "ubiquitous\t无处不在的",
      "mitigate | 缓解 | We should mitigate the risk early.",
      "candor, 坦诚, She spoke with candor, even under pressure.",
      "  ephemeral  ",
      "\tmissing word should be skipped",
    ].join("\n");

    expect(parseBulkFlashcardText(raw)).toEqual([
      {
        word: "sanction",
        senseMeaning: "批准；认可",
        sourceSentence: "The board refused to sanction the overrun.",
      },
      {
        word: "ubiquitous",
        senseMeaning: "无处不在的",
      },
      {
        word: "mitigate",
        senseMeaning: "缓解",
        sourceSentence: "We should mitigate the risk early.",
      },
      {
        word: "candor",
        senseMeaning: "坦诚",
        sourceSentence: "She spoke with candor, even under pressure.",
      },
      {
        word: "ephemeral",
      },
    ]);
  });
});
