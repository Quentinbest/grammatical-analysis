import {
  type EcdictInflection,
  type EcdictPosGroup,
  formatRelativeLookupAge,
  parseEcdictExchange,
  parseEcdictPosGroups,
} from "./ecdictFormat.ts";
import type { WordLookupState } from "../hooks/useWordLookup.ts";

export interface ContextSegment {
  readonly text: string;
  readonly highlighted: boolean;
}

export interface WordLookupViewModel {
  readonly displayLemma: string | null;
  readonly showLemmaArrow: boolean;
  readonly tags: readonly string[];
  readonly collinsStars: number;
  readonly posGroups: readonly EcdictPosGroup[];
  readonly inflections: readonly EcdictInflection[];
  readonly prevLookupText: string | null;
  readonly prevLookupSentence: string | null;
  readonly contextSegments: readonly ContextSegment[];
}

export function splitHighlightedSentence(
  sentence: string,
  word: string,
): readonly ContextSegment[] {
  if (!sentence) {
    return [];
  }
  const trimmed = word.trim();
  const escaped = trimmed.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  if (!escaped) {
    return [{ text: sentence, highlighted: false }];
  }
  const useWordBoundary = /^[A-Za-z0-9]+$/.test(trimmed);
  const regex = new RegExp(useWordBoundary ? `(\\b${escaped}\\b)` : `(${escaped})`, "ig");
  const parts = sentence.split(regex);
  const segments: ContextSegment[] = [];
  for (let idx = 0; idx < parts.length; idx += 1) {
    const part = parts[idx];
    if (part && part.length > 0) {
      segments.push({ text: part, highlighted: idx % 2 === 1 });
    }
  }
  return segments;
}

export function buildWordLookupViewModel(
  state: Extract<WordLookupState, { readonly kind: "active" }>,
): WordLookupViewModel {
  const offlineEntry = state.offline?.kind === "hit" ? state.offline.entry : null;
  const displayLemma =
    (state.llm.kind === "ready" ? state.llm.card.lemma : null) ||
    offlineEntry?.matchedLemma ||
    null;
  const showLemmaArrow =
    displayLemma !== null &&
    displayLemma.trim().length > 0 &&
    displayLemma.trim().toLowerCase() !== state.word.trim().toLowerCase();

  const tags = offlineEntry?.tag
    ? offlineEntry.tag
        .split(/\s+/)
        .filter((t) => t.length > 0)
        .slice(0, 4)
    : [];

  const collinsStars = offlineEntry && offlineEntry.collins > 0 ? offlineEntry.collins : 0;

  const posGroups = offlineEntry
    ? parseEcdictPosGroups(offlineEntry.translation, offlineEntry.definition ?? "")
    : [];
  const inflections = offlineEntry ? parseEcdictExchange(offlineEntry.exchange ?? "") : [];

  const prevLookupText = (() => {
    const prev = state.previousLookup;
    if (!prev) {
      return null;
    }
    const age = formatRelativeLookupAge(prev.lastSeenAt);
    const appPart = prev.sourceApp.trim() ? `于 ${prev.sourceApp.trim()}` : "";
    if (!appPart && !age) {
      return null;
    }
    return `上次查${appPart}${appPart && age ? " · " : ""}${age}`;
  })();

  const prevLookupSentence = state.previousLookup?.sourceSentence?.trim() || null;

  const contextSegments = state.contextSentence
    ? splitHighlightedSentence(state.contextSentence, state.word)
    : [];

  return {
    displayLemma,
    showLemmaArrow,
    tags,
    collinsStars,
    posGroups,
    inflections,
    prevLookupText,
    prevLookupSentence,
    contextSegments,
  };
}
