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

export interface WordContextCard {
  readonly kind: "structured";
  readonly word: string;
  readonly lemma: string;
  readonly pos: string;
  readonly contextMeaning: string;
  readonly note: string;
  readonly senseIndex?: number;
  readonly englishHint?: string;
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
    }
  | { readonly kind: "failed"; readonly code: string; readonly message: string };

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

  return {
    kind: "structured",
    word,
    lemma,
    pos,
    contextMeaning,
    note: note ?? "",
    ...(senseIndexResult.value !== undefined ? { senseIndex: senseIndexResult.value } : {}),
    ...(englishHintResult.value !== undefined ? { englishHint: englishHintResult.value } : {}),
  };
}
