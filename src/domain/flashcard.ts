import type { FsrsCardState, FsrsRatingValue } from "./wordLookup.ts";

export type FlashcardStatus = "active" | "suspended";
export type FlashcardRatingMode = "4-key" | "2-key";

export interface FlashcardSettings {
  readonly ratingMode: FlashcardRatingMode;
  readonly learningStepsEnabled: boolean;
  readonly dailyNewLimit: number;
  readonly desiredRetention: number;
}

export const DEFAULT_FLASHCARD_SETTINGS: FlashcardSettings = {
  ratingMode: "4-key",
  learningStepsEnabled: true,
  dailyNewLimit: 20,
  desiredRetention: 0.9,
};

export interface FlashcardEntry {
  readonly id: string;
  readonly word: string;
  readonly wordLower: string;
  readonly lemma: string;
  readonly pos: string;
  readonly phonetic: string;
  readonly sourceSentence: string;
  readonly contextHash: string;
  readonly senseMeaning: string;
  readonly dictGloss: string;
  readonly sourceApp: string;
  readonly status: FlashcardStatus;
  readonly learningStep: number | null;
  readonly createdAt: number;
  readonly updatedAt: number;
}

export interface CreateFlashcardInput {
  readonly word: string;
  readonly lemma?: string;
  readonly pos?: string;
  readonly phonetic?: string;
  readonly sourceSentence: string;
  readonly senseMeaning: string;
  readonly dictGloss?: string;
  readonly sourceApp?: string;
}

export interface QuickCreateFlashcardInput {
  readonly word: string;
  readonly lemma?: string;
  readonly pos?: string;
  readonly phonetic?: string;
  readonly sourceSentence?: string;
  readonly senseMeaning?: string;
  readonly dictGloss?: string;
  readonly sourceApp?: string;
}

export interface QuickCreateFlashcardResult {
  readonly card: FlashcardEntry;
  readonly generatedExample: boolean;
  readonly alreadyExisted?: boolean;
}

export interface BulkCreateFlashcardsResult {
  readonly createdCount: number;
  readonly skippedCount: number;
  readonly generatedExamplesCount: number;
  readonly failedCount: number;
}

export interface FlashcardSenseSummary {
  readonly id: string;
  readonly pos: string;
  readonly senseMeaning: string;
  readonly sourceSentence: string;
  readonly status: FlashcardStatus;
}

export interface IntervalPreview {
  readonly rating: FsrsRatingValue;
  readonly dueInMs: number;
  readonly requeueInSession: boolean;
}

export interface ReviewLogEntry {
  readonly id: number;
  readonly cardId: string;
  readonly rating: number;
  readonly elapsedDays: number;
  readonly scheduledDays: number;
  readonly prevStability: number | null;
  readonly prevDifficulty: number | null;
  readonly newStability: number;
  readonly newDifficulty: number;
  readonly desiredRetention: number;
  readonly reviewedAt: number;
}

export interface FlashcardReviewItem {
  readonly card: FlashcardEntry;
  readonly fsrs: FsrsCardState | null;
  readonly intervals: readonly [
    IntervalPreview,
    IntervalPreview,
    IntervalPreview,
    IntervalPreview,
  ];
  readonly otherSenses: readonly FlashcardSenseSummary[];
  readonly recentLogs: readonly ReviewLogEntry[];
}

export interface FlashcardQueueSummary {
  readonly dueCount: number;
  readonly learningCount: number;
  readonly newAvailableToday: number;
  readonly newReviewedToday: number;
  readonly dailyNewLimit: number;
  readonly totalActive: number;
  readonly totalSuspended: number;
}

export interface ReviewReceipt {
  readonly cardId: string;
  readonly logId: number;
  readonly prevFsrs: FsrsCardState | null;
  readonly prevLearningStep: number | null;
}

export interface SubmitFlashcardReviewResult {
  readonly nextState: FsrsCardState;
  readonly nextLearningStep: number | null;
  readonly requeueInSession: boolean;
  readonly receipt: ReviewReceipt;
}

export interface SessionReviewStats {
  readonly reviewedCount: number;
  readonly againCount: number;
  readonly hardCount: number;
  readonly goodCount: number;
  readonly easyCount: number;
}

export const EMPTY_SESSION_STATS: SessionReviewStats = {
  reviewedCount: 0,
  againCount: 0,
  hardCount: 0,
  goodCount: 0,
  easyCount: 0,
};

export type ReviewStage =
  | { readonly kind: "loading" }
  | { readonly kind: "empty"; readonly summary: FlashcardQueueSummary }
  | { readonly kind: "front"; readonly item: FlashcardReviewItem }
  | {
      readonly kind: "revealed";
      readonly item: FlashcardReviewItem;
      readonly editingMeaning: boolean;
    }
  | {
      readonly kind: "completed";
      readonly stats: SessionReviewStats;
      readonly summary: FlashcardQueueSummary;
    };

export interface ForgettingCurvePoint {
  readonly day: number;
  readonly retrievability: number;
}

export interface ForgettingCurveData {
  readonly points: readonly ForgettingCurvePoint[];
  readonly horizonDays: number;
  readonly targetDay: number;
}

export interface SentenceHighlightPart {
  readonly text: string;
  readonly highlighted: boolean;
}

const MS_PER_MINUTE = 60_000;
const MS_PER_HOUR = 3_600_000;
const MS_PER_DAY = 86_400_000;

// Matches FSRS-6 defaults in src-tauri/src/storage/fsrs.rs (w20 = 0.1542)
const FSRS_DECAY = -0.1542;
const FSRS_FACTOR = Math.pow(0.9, 1 / FSRS_DECAY) - 1;

export function getTotalDueCount(summary: FlashcardQueueSummary | null): number {
  if (!summary || typeof summary !== "object") return 0;
  const learning = Number.isFinite(summary.learningCount) ? summary.learningCount : 0;
  const due = Number.isFinite(summary.dueCount) ? summary.dueCount : 0;
  const fresh = Number.isFinite(summary.newAvailableToday) ? summary.newAvailableToday : 0;
  return learning + due + fresh;
}

export function formatIntervalMs(dueInMs: number): string {
  if (!Number.isFinite(dueInMs) || dueInMs <= 0) {
    return "立刻";
  }
  if (dueInMs < MS_PER_MINUTE) {
    return "< 1 分钟";
  }
  if (dueInMs < MS_PER_HOUR) {
    const mins = Math.max(1, Math.round(dueInMs / MS_PER_MINUTE));
    return `${mins} 分钟`;
  }
  if (dueInMs < MS_PER_DAY) {
    const hours = Math.max(1, Math.round(dueInMs / MS_PER_HOUR));
    return `${hours} 小时`;
  }
  const days = dueInMs / MS_PER_DAY;
  if (days < 30) {
    return `${Math.max(1, Math.round(days))} 天`;
  }
  if (days < 365) {
    const months = days / 30;
    return months < 10 ? `${Number(months.toFixed(1))} 个月` : `${Math.round(months)} 个月`;
  }
  const years = days / 365;
  return `${Number(years.toFixed(1))} 年`;
}

export function computeRetrievabilityAtDay(elapsedDays: number, stabilityDays: number): number {
  const safeStability = Math.max(0.1, stabilityDays);
  const safeElapsed = Math.max(0, elapsedDays);
  const raw = Math.pow(1 + (FSRS_FACTOR * safeElapsed) / safeStability, FSRS_DECAY);
  return Math.min(1, Math.max(0, raw));
}

export function computeCurrentRetrievability(
  fsrs: FsrsCardState | null,
  nowMs: number = Date.now(),
): number | null {
  if (!fsrs || !Number.isFinite(fsrs.stability) || fsrs.stability <= 0) {
    return null;
  }
  const elapsedDays = Math.max(0, (nowMs - fsrs.updatedAt) / MS_PER_DAY);
  return computeRetrievabilityAtDay(elapsedDays, fsrs.stability);
}

export function computeForgettingCurvePoints(
  stabilityDays: number,
  desiredRetention: number = 0.9,
  pointCount: number = 24,
): ForgettingCurveData {
  const safeStability = Math.max(0.1, Number.isFinite(stabilityDays) ? stabilityDays : 1);
  const safeRetention = Math.min(0.95, Math.max(0.8, desiredRetention));
  const targetDay =
    (safeStability / FSRS_FACTOR) * (Math.pow(safeRetention, 1 / FSRS_DECAY) - 1);
  const horizonDays = Math.max(2, Math.ceil(targetDay * 2.2));
  const steps = Math.max(4, pointCount);
  const points: ForgettingCurvePoint[] = [];
  for (let i = 0; i <= steps; i += 1) {
    const day = (horizonDays * i) / steps;
    points.push({
      day,
      retrievability: computeRetrievabilityAtDay(day, safeStability),
    });
  }
  return { points, horizonDays, targetDay };
}

function escapeRegExp(raw: string): string {
  return raw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function highlightTargetWordParts(
  sentence: string,
  word: string,
  lemma?: string,
): readonly SentenceHighlightPart[] {
  if (!sentence) {
    return [];
  }
  const candidates = [word.trim(), lemma?.trim() ?? ""]
    .filter((item) => item.length > 0)
    .sort((a, b) => b.length - a.length);
  const uniqueCandidates = Array.from(new Set(candidates.map((c) => c.toLowerCase())));
  if (uniqueCandidates.length === 0) {
    return [{ text: sentence, highlighted: false }];
  }

  const pattern = uniqueCandidates.map((c) => escapeRegExp(c)).join("|");
  const regex = new RegExp(`(?<![A-Za-z])(${pattern})(?![A-Za-z])`, "gi");
  const parts: SentenceHighlightPart[] = [];
  let lastIndex = 0;

  for (const match of sentence.matchAll(regex)) {
    const idx = match.index ?? 0;
    const text = match[0] ?? "";
    if (idx > lastIndex) {
      parts.push({ text: sentence.slice(lastIndex, idx), highlighted: false });
    }
    if (text.length > 0) {
      parts.push({ text, highlighted: true });
    }
    lastIndex = idx + text.length;
  }

  if (lastIndex < sentence.length) {
    parts.push({ text: sentence.slice(lastIndex), highlighted: false });
  }
  return parts.length > 0 ? parts : [{ text: sentence, highlighted: false }];
}

export function createInitialReviewStage(
  queue: readonly FlashcardReviewItem[],
  summary: FlashcardQueueSummary,
): ReviewStage {
  const first = queue[0];
  if (!first) {
    return { kind: "empty", summary };
  }
  return { kind: "front", item: first };
}

export function revealReviewStage(stage: ReviewStage): ReviewStage {
  if (stage.kind !== "front") {
    return stage;
  }
  return {
    kind: "revealed",
    item: stage.item,
    editingMeaning: false,
  };
}

export function setEditingMeaning(stage: ReviewStage, editing: boolean): ReviewStage {
  if (stage.kind !== "revealed") {
    return stage;
  }
  return {
    ...stage,
    editingMeaning: editing,
  };
}

export function recordSessionRating(
  stats: SessionReviewStats,
  rating: FsrsRatingValue,
): SessionReviewStats {
  return {
    reviewedCount: stats.reviewedCount + 1,
    againCount: stats.againCount + (rating === 1 ? 1 : 0),
    hardCount: stats.hardCount + (rating === 2 ? 1 : 0),
    goodCount: stats.goodCount + (rating === 3 ? 1 : 0),
    easyCount: stats.easyCount + (rating === 4 ? 1 : 0),
  };
}

export function undoSessionRating(
  stats: SessionReviewStats,
  rating: FsrsRatingValue,
): SessionReviewStats {
  return {
    reviewedCount: Math.max(0, stats.reviewedCount - 1),
    againCount: Math.max(0, stats.againCount - (rating === 1 ? 1 : 0)),
    hardCount: Math.max(0, stats.hardCount - (rating === 2 ? 1 : 0)),
    goodCount: Math.max(0, stats.goodCount - (rating === 3 ? 1 : 0)),
    easyCount: Math.max(0, stats.easyCount - (rating === 4 ? 1 : 0)),
  };
}

export function parseBulkFlashcardText(raw: string): QuickCreateFlashcardInput[] {
  const results: QuickCreateFlashcardInput[] = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("#")) {
      continue;
    }

    let delimiter: string | null = null;
    let parts: string[];
    if (rawLine.includes("\t")) {
      delimiter = "\t";
      parts = rawLine.split("\t");
    } else if (trimmed.includes("|")) {
      delimiter = "|";
      parts = trimmed.split("|");
    } else if (trimmed.includes(",")) {
      delimiter = ",";
      parts = trimmed.split(",");
    } else {
      parts = [trimmed];
    }

    const word = (parts[0] ?? "").trim();
    if (!word) {
      continue;
    }
    const senseMeaning = (parts[1] ?? "").trim();
    const sourceSentence =
      parts.length > 2 && delimiter !== null ? parts.slice(2).join(delimiter).trim() : "";

    results.push({
      word,
      ...(senseMeaning ? { senseMeaning } : {}),
      ...(sourceSentence ? { sourceSentence } : {}),
    });
  }
  return results;
}

export function applyDemoFlashcardRate(
  queue: readonly FlashcardReviewItem[],
  summary: FlashcardQueueSummary,
  item: FlashcardReviewItem,
  rating: FsrsRatingValue,
  learningStepsEnabled: boolean,
  nowMs: number = Date.now(),
): {
  readonly nextQueue: readonly FlashcardReviewItem[];
  readonly nextSummary: FlashcardQueueSummary;
} {
  const nextQueue = queue.filter((q) => q.card.id !== item.card.id);
  const requeue = learningStepsEnabled && (rating === 1 || (item.fsrs === null && rating <= 3));
  if (requeue) {
    const dueInMs =
      item.intervals.find((iv) => iv.rating === rating)?.dueInMs ??
      (rating === 3 ? 600_000 : 60_000);
    nextQueue.push({
      ...item,
      card: { ...item.card, learningStep: rating === 3 ? 1 : 0, updatedAt: nowMs },
      fsrs: {
        cardId: item.fsrs?.cardId ?? `sense:${item.card.id}`,
        stability: item.fsrs?.stability ?? 1.0,
        difficulty: item.fsrs?.difficulty ?? 5.0,
        dueAt: nowMs + dueInMs,
        reps: (item.fsrs?.reps ?? 0) + 1,
        lapses: (item.fsrs?.lapses ?? 0) + (rating === 1 && item.fsrs !== null ? 1 : 0),
        updatedAt: nowMs,
      },
    });
  }
  const nextSummary: FlashcardQueueSummary = {
    ...summary,
    learningCount: nextQueue.filter((q) => q.card.learningStep !== null).length,
    dueCount: nextQueue.filter((q) => q.card.learningStep === null && q.fsrs !== null).length,
    newAvailableToday: nextQueue.filter((q) => q.card.learningStep === null && q.fsrs === null)
      .length,
    newReviewedToday: summary.newReviewedToday + (item.fsrs === null ? 1 : 0),
  };
  return { nextQueue, nextSummary };
}

export function buildDemoFlashcardQueue(nowMs: number = Date.now()): {
  readonly queue: readonly FlashcardReviewItem[];
  readonly summary: FlashcardQueueSummary;
  readonly settings: FlashcardSettings;
} {
  const card1: FlashcardEntry = {
    id: "demo-fc-1",
    word: "execute",
    wordLower: "execute",
    lemma: "execute",
    pos: "v.",
    phonetic: "/ˈeksɪkjuːt/",
    sourceSentence:
      "The committee agreed to execute the merger agreement before the fiscal year closed.",
    contextHash: "demo-hash-1",
    senseMeaning: "签署并使（法律文件、协议）正式生效",
    dictGloss: "v. 执行；实施；签署（法律文件）；处决",
    sourceApp: "Safari",
    status: "active",
    learningStep: null,
    createdAt: nowMs - 4 * MS_PER_DAY,
    updatedAt: nowMs - 2 * MS_PER_DAY,
  };

  const card2: FlashcardEntry = {
    id: "demo-fc-2",
    word: "tempered",
    wordLower: "tempered",
    lemma: "temper",
    pos: "v.",
    phonetic: "/ˈtempəd/",
    sourceSentence:
      "Initial enthusiasm for the policy was tempered by concerns over its fiscal cost.",
    contextHash: "demo-hash-2",
    senseMeaning: "使缓和、冲淡（情绪或乐观预期）",
    dictGloss: "v. 缓和，调节；使回火 n. 脾气",
    sourceApp: "Economist",
    status: "active",
    learningStep: null,
    createdAt: nowMs - MS_PER_DAY,
    updatedAt: nowMs - MS_PER_DAY,
  };

  const item1: FlashcardReviewItem = {
    card: card1,
    fsrs: {
      cardId: "sense:demo-fc-1",
      stability: 6.4,
      difficulty: 5.1,
      dueAt: nowMs - 2 * MS_PER_HOUR,
      reps: 3,
      lapses: 0,
      updatedAt: nowMs - 4 * MS_PER_DAY,
    },
    intervals: [
      { rating: 1, dueInMs: MS_PER_MINUTE, requeueInSession: true },
      { rating: 2, dueInMs: 4 * MS_PER_DAY, requeueInSession: false },
      { rating: 3, dueInMs: 14 * MS_PER_DAY, requeueInSession: false },
      { rating: 4, dueInMs: 26 * MS_PER_DAY, requeueInSession: false },
    ],
    otherSenses: [
      {
        id: "demo-fc-1b",
        pos: "v.",
        senseMeaning: "执行、运行（计划或计算机指令）",
        sourceSentence: "The runtime can execute thousands of lightweight tasks concurrently.",
        status: "active",
      },
    ],
    recentLogs: [
      {
        id: 101,
        cardId: "sense:demo-fc-1",
        rating: 3,
        elapsedDays: 3.8,
        scheduledDays: 6.4,
        prevStability: 2.3,
        prevDifficulty: 5.3,
        newStability: 6.4,
        newDifficulty: 5.1,
        desiredRetention: 0.9,
        reviewedAt: nowMs - 4 * MS_PER_DAY,
      },
    ],
  };

  const item2: FlashcardReviewItem = {
    card: card2,
    fsrs: null,
    intervals: [
      { rating: 1, dueInMs: MS_PER_MINUTE, requeueInSession: true },
      { rating: 2, dueInMs: 5 * MS_PER_MINUTE, requeueInSession: true },
      { rating: 3, dueInMs: 10 * MS_PER_MINUTE, requeueInSession: true },
      { rating: 4, dueInMs: 8 * MS_PER_DAY, requeueInSession: false },
    ],
    otherSenses: [],
    recentLogs: [],
  };

  return {
    queue: [item1, item2],
    summary: {
      dueCount: 1,
      learningCount: 0,
      newAvailableToday: 1,
      newReviewedToday: 0,
      dailyNewLimit: 20,
      totalActive: 2,
      totalSuspended: 0,
    },
    settings: DEFAULT_FLASHCARD_SETTINGS,
  };
}
