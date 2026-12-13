export type SelectionMode = "word" | "grammar";

export type DictStatus =
  | { readonly kind: "ready"; readonly entryCount: number; readonly sizeBytes: number }
  | { readonly kind: "missing" }
  | {
      readonly kind: "downloading";
      readonly downloadedBytes: number;
      readonly totalBytes: number | null;
    }
  | { readonly kind: "error"; readonly message: string };

export interface OfflineDictEntry {
  readonly word: string;
  readonly matchedLemma: string | null;
  readonly phonetic: string;
  readonly translation: string;
  readonly definition?: string;
  readonly exchange?: string;
  readonly pos: string;
  readonly collins: number;
  readonly oxford: boolean;
  readonly tag: string;
}

export interface PreviousWordLookup {
  readonly sourceApp: string;
  readonly lastSeenAt: number;
  readonly sourceSentence: string | null;
}

export interface WordLookupContextEntry {
  readonly id: string;
  readonly wordLower: string;
  readonly contextHash: string;
  readonly sourceSentence: string;
  readonly contextNote: string;
  readonly sourceApp: string;
  readonly seenCount: number;
  readonly firstSeenAt: number;
  readonly lastSeenAt: number;
}

export type OfflineLookupOutcome =
  | { readonly kind: "hit"; readonly entry: OfflineDictEntry }
  | { readonly kind: "not-found" }
  | { readonly kind: "dictionary-not-installed" };

export type EscalateReason =
  | "NONE"
  | "MISSING_SENSE"
  | "IDIOM_METAPHOR"
  | "COMPLEX_SYNTAX";

export interface WordContextCard {
  readonly kind: "structured";
  readonly word: string;
  readonly lemma: string;
  readonly pos: string;
  readonly contextMeaning: string;
  readonly note: string;
  readonly senseIndex?: number;
  readonly englishHint?: string;
  readonly escalate?: EscalateReason;
}

export interface FallbackWordContextCard {
  readonly kind: "fallback";
  readonly word: string;
  readonly rawText: string;
  readonly parseError: string;
}

export type ParsedWordContextCard = WordContextCard | FallbackWordContextCard;

export type WordLookupStreamEvent =
  | {
      readonly kind: "offline-ready";
      readonly outcome: OfflineLookupOutcome;
      readonly dictStatus: DictStatus;
      readonly lookupCount: number | null;
      readonly previousLookup?: PreviousWordLookup | null;
      readonly llmSkipped?: boolean;
    }
  | { readonly kind: "token-delta"; readonly chunk: string }
  | {
      readonly kind: "completed";
      readonly rawJson: string;
      readonly latencyMs: number;
      readonly cached?: boolean;
      readonly modelLabel?: string;
      readonly escalationAvailable?: boolean;
      readonly l2ProviderId?: string | null;
    }
  | { readonly kind: "failed"; readonly code: string; readonly message: string };

export interface RunWordEscalationInput {
  readonly requestId: string;
  readonly word: string;
  readonly contextSentence: string | null;
  readonly sourceApp: string | null;
  readonly lemma: string | null;
  readonly l2RawJson: string | null;
  readonly l2ProviderId: string | null;
  readonly l2ModelLabel: string | null;
  readonly mainProviderId: string | null;
  readonly escalateReason: EscalateReason | null;
}

export type WordEscalationStreamEvent =
  | { readonly kind: "token-delta"; readonly chunk: string }
  | {
      readonly kind: "completed";
      readonly rawJson: string;
      readonly latencyMs: number;
      readonly modelLabel?: string;
    }
  | { readonly kind: "failed"; readonly code: string; readonly message: string };

export function isEscalatedModelLabel(modelLabel?: string | null): boolean {
  return Boolean(modelLabel && modelLabel.includes(" -> "));
}

export function isEscalatableReason(reason?: EscalateReason | null): boolean {
  return reason !== undefined && reason !== null && reason !== "NONE";
}

export function formatEscalateReasonLabel(reason?: EscalateReason | null): string {
  switch (reason) {
    case "MISSING_SENSE":
      return "词典缺义项";
    case "IDIOM_METAPHOR":
      return "习语 / 隐喻";
    case "COMPLEX_SYNTAX":
      return "复杂句法";
    default:
      return "深度辨析";
  }
}

export interface RunWordFollowupInput {
  readonly requestId: string;
  readonly word: string;
  readonly contextSentence: string | null;
  readonly lemma: string | null;
  readonly currentMeaning: string | null;
  readonly question: string;
  readonly providerId: string | null;
}

export type WordFollowupStreamEvent =
  | { readonly kind: "token-delta"; readonly chunk: string }
  | {
      readonly kind: "completed";
      readonly answer: string;
      readonly latencyMs: number;
      readonly modelLabel?: string;
    }
  | { readonly kind: "failed"; readonly code: string; readonly message: string };

export interface WordFollowupPreset {
  readonly id: "synonyms" | "collocations" | "example";
  readonly label: string;
  readonly question: string;
}

export const WORD_FOLLOWUP_PRESETS: readonly WordFollowupPreset[] = [
  {
    id: "synonyms",
    label: "近义词辨析",
    question: "列出2-3个与当前语境最接近的常见近义词，并简要说明它们的语气、搭配或使用场景区别。",
  },
  {
    id: "collocations",
    label: "固定搭配",
    question: "给出该词在当前义项下最常用的3-4个地道固定搭配或短语，并附简短中文释义。",
  },
  {
    id: "example",
    label: "换个例句",
    question: "用该词在当前义项下造2个自然、简洁的英文例句，并附中文翻译。",
  },
];

export interface WordLookupEntry {
  readonly id: string;
  readonly word: string;
  readonly wordLower: string;
  readonly lemma: string;
  readonly contextNote: string;
  readonly sourceSentence: string | null;
  readonly sourceApp: string;
  readonly lookupCount: number;
  readonly firstLookedUpAt: number;
  readonly lastLookedUpAt: number;
}

export interface WordLookupWithContexts extends WordLookupEntry {
  readonly contexts: readonly WordLookupContextEntry[];
}

export type FsrsRatingValue = 1 | 2 | 3 | 4;

export interface FsrsCardState {
  readonly cardId: string;
  readonly stability: number;
  readonly difficulty: number;
  readonly dueAt: number;
  readonly reps: number;
  readonly lapses: number;
  readonly updatedAt: number;
}

export interface DueReviewWord extends WordLookupEntry {
  readonly fsrs: FsrsCardState;
}

export interface WordLookupTriggerEvent {
  readonly word: string;
  readonly contextSentence: string | null;
  readonly sourceApp: string | null;
  readonly latencyMs: number;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function stripMarkdownFences(raw: string): string {
  const trimmed = raw.trim();
  const fenced = /^```(?:json)?\s*([\s\S]*?)\s*```$/i.exec(trimmed);
  return fenced?.[1]?.trim() ?? trimmed;
}

function readOptionalTrimmedString(obj: Record<string, unknown>, key: string): string | null {
  const value = obj[key];
  if (value === undefined || value === null) {
    return null;
  }
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function readOptionalPositiveIntField(
  obj: Record<string, unknown>,
  keys: readonly string[],
): { readonly ok: true; readonly value: number | undefined } | { readonly ok: false } {
  for (const key of keys) {
    if (!(key in obj)) {
      continue;
    }
    const raw = obj[key];
    if (raw === undefined || raw === null) {
      return { ok: true, value: undefined };
    }
    if (typeof raw === "number" && Number.isInteger(raw) && raw >= 1) {
      return { ok: true, value: raw };
    }
    return { ok: false };
  }
  return { ok: true, value: undefined };
}

function readOptionalStrictStringField(
  obj: Record<string, unknown>,
  keys: readonly string[],
): { readonly ok: true; readonly value: string | undefined } | { readonly ok: false } {
  for (const key of keys) {
    if (!(key in obj)) {
      continue;
    }
    const raw = obj[key];
    if (raw === undefined || raw === null) {
      return { ok: true, value: undefined };
    }
    if (typeof raw === "string") {
      const trimmed = raw.trim();
      return { ok: true, value: trimmed.length > 0 ? trimmed : undefined };
    }
    return { ok: false };
  }
  return { ok: true, value: undefined };
}

function readOptionalEscalateReason(obj: Record<string, unknown>): EscalateReason | undefined {
  const raw = obj.escalate;
  if (typeof raw !== "string") {
    return undefined;
  }
  const normalized = raw.trim().toUpperCase();
  if (
    normalized === "NONE" ||
    normalized === "MISSING_SENSE" ||
    normalized === "IDIOM_METAPHOR" ||
    normalized === "COMPLEX_SYNTAX"
  ) {
    return normalized;
  }
  return undefined;
}

export function parseWordContextCard(rawJson: string, fallbackWord: string): ParsedWordContextCard {
  const cleaned = stripMarkdownFences(rawJson);
  let parsed: unknown;
  try {
    parsed = JSON.parse(cleaned);
  } catch (err) {
    return {
      kind: "fallback",
      word: fallbackWord.trim(),
      rawText: rawJson,
      parseError: err instanceof Error ? err.message : "invalid JSON",
    };
  }

  if (!isRecord(parsed)) {
    return {
      kind: "fallback",
      word: fallbackWord.trim(),
      rawText: rawJson,
      parseError: "expected JSON object",
    };
  }

  const contextMeaning =
    readOptionalTrimmedString(parsed, "context_meaning") ??
    readOptionalTrimmedString(parsed, "contextMeaning");
  const note = readOptionalTrimmedString(parsed, "note");

  if (!contextMeaning) {
    return {
      kind: "fallback",
      word: fallbackWord.trim(),
      rawText: rawJson,
      parseError: "missing context_meaning",
    };
  }

  const senseIndexResult = readOptionalPositiveIntField(parsed, ["sense_index", "senseIndex"]);
  if (!senseIndexResult.ok) {
    return {
      kind: "fallback",
      word: fallbackWord.trim(),
      rawText: rawJson,
      parseError: "invalid sense_index",
    };
  }

  const englishHintResult = readOptionalStrictStringField(parsed, ["english_hint", "englishHint"]);
  if (!englishHintResult.ok) {
    return {
      kind: "fallback",
      word: fallbackWord.trim(),
      rawText: rawJson,
      parseError: "invalid english_hint",
    };
  }

  const word = readOptionalTrimmedString(parsed, "word") ?? fallbackWord.trim();
  const lemma = readOptionalTrimmedString(parsed, "lemma") ?? word.toLowerCase();
  const pos = readOptionalTrimmedString(parsed, "pos") ?? "";
  const escalate = readOptionalEscalateReason(parsed);

  return {
    kind: "structured",
    word,
    lemma,
    pos,
    contextMeaning,
    note: note ?? "",
    ...(senseIndexResult.value !== undefined ? { senseIndex: senseIndexResult.value } : {}),
    ...(englishHintResult.value !== undefined ? { englishHint: englishHintResult.value } : {}),
    ...(escalate !== undefined ? { escalate } : {}),
  };
}
