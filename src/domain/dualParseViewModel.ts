import { deriveSentencePatternSummary } from "./cardViewModel.ts";
import type {
  AlternativeGrammarParse,
  ClauseGroup,
  ClauseItem,
  ParseViewMode,
  SentencePart,
  StructuredGrammarCard,
} from "./types.ts";

export interface ActiveParseProjection {
  readonly mode: ParseViewMode;
  readonly card: StructuredGrammarCard;
  readonly isAlternativeActive: boolean;
  readonly label: string | null;
}

export interface ParseContrastSummary {
  readonly patternShift: string | null;
  readonly badgeDelta: string | null;
  readonly identicalStructure: boolean;
}

export function resolveActiveParse(
  card: StructuredGrammarCard,
  alt: AlternativeGrammarParse | null,
  mode: ParseViewMode,
): ActiveParseProjection {
  if (mode === "alternative" && alt !== null) {
    return {
      mode: "alternative",
      card: {
        kind: "structured",
        sourceText: card.sourceText,
        meaning: alt.meaning,
        ...(alt.sentencePattern !== undefined ? { sentencePattern: alt.sentencePattern } : {}),
        parts: alt.parts,
        recombination: alt.recombination,
        caveatNote: card.caveatNote,
        ambiguityNote: card.ambiguityNote ?? null,
        bookRef: card.bookRef,
        ...(alt.fidelity !== undefined ? { fidelity: alt.fidelity } : {}),
      },
      isAlternativeActive: true,
      label: alt.label,
    };
  }

  return {
    mode: "primary",
    card,
    isAlternativeActive: false,
    label: null,
  };
}

function fingerprintClauseItem(item: ClauseItem): string {
  switch (item.kind) {
    case "sub-token":
      return `st:${item.role}:${item.antecedentIndex ?? ""}:${item.text.trim().toLowerCase()}`;
    case "gap":
      return `g:${item.index}`;
    case "connector":
      return `cn:${item.badge.trim()}:${item.text.trim().toLowerCase()}`;
    case "clause":
      return fingerprintClause(item);
    default: {
      const _exhaustive: never = item;
      return _exhaustive;
    }
  }
}

function fingerprintClause(clause: ClauseGroup): string {
  const inner = clause.items.map(fingerprintClauseItem).join(",");
  return `cl:${clause.badge.trim()}:${clause.pattern ?? ""}:${clause.connector?.trim() ?? ""}:${clause.omittedHint?.trim() ?? ""}[${inner}]`;
}

function fingerprintParts(parts: readonly SentencePart[]): string {
  return parts
    .map((part) => {
      switch (part.kind) {
        case "token":
          return `t:${part.role}:${part.antecedentIndex ?? ""}:${part.text.trim().toLowerCase()}`;
        case "connector":
          return `cn:${part.badge.trim()}:${part.text.trim().toLowerCase()}`;
        case "punct":
          return `p:${part.text.trim()}`;
        case "clause":
          return fingerprintClause(part);
        default: {
          const _exhaustive: never = part;
          return _exhaustive;
        }
      }
    })
    .join("|");
}

function collectClauseBadgesFromClause(clause: ClauseGroup, target: string[]): void {
  target.push(clause.badge.trim());
  for (const item of clause.items) {
    if (item.kind === "clause") {
      collectClauseBadgesFromClause(item, target);
    }
  }
}

function collectClauseBadges(parts: readonly SentencePart[]): string[] {
  const badges: string[] = [];
  for (const part of parts) {
    if (part.kind === "clause") {
      collectClauseBadgesFromClause(part, badges);
    }
  }
  return badges;
}

function computeBadgeDelta(primaryBadges: readonly string[], altBadges: readonly string[]): string | null {
  const primaryKey = primaryBadges.join(" / ");
  const altKey = altBadges.join(" / ");
  if (primaryKey === altKey) {
    return null;
  }
  if (primaryBadges.length === 0 && altBadges.length > 0) {
    return `新增 ${altKey}`;
  }
  if (primaryBadges.length > 0 && altBadges.length === 0) {
    return `简化 ${primaryKey}`;
  }
  return `${primaryKey} → ${altKey}`;
}

export function computeParseContrast(
  primary: StructuredGrammarCard,
  alt: AlternativeGrammarParse,
): ParseContrastSummary {
  const altProjection = resolveActiveParse(primary, alt, "alternative").card;
  const primaryPattern = deriveSentencePatternSummary(primary).mainPattern;
  const altPattern = deriveSentencePatternSummary(altProjection).mainPattern;

  const patternShift =
    primaryPattern !== altPattern ? `${primaryPattern} → ${altPattern}` : null;

  const badgeDelta = computeBadgeDelta(
    collectClauseBadges(primary.parts),
    collectClauseBadges(alt.parts),
  );

  const identicalStructure =
    primaryPattern === altPattern &&
    fingerprintParts(primary.parts) === fingerprintParts(alt.parts);

  return {
    patternShift,
    badgeDelta,
    identicalStructure,
  };
}

function fnv1aHex(input: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0).toString(16).padStart(8, "0");
}

export function computePrimaryParseHash(card: StructuredGrammarCard): string {
  const basis = `${card.sourceText.trim()}::${card.sentencePattern ?? ""}::${fingerprintParts(card.parts)}`;
  const h1 = fnv1aHex(basis);
  const h2 = fnv1aHex(`v2:${basis}`);
  return `${h1}${h2}`;
}

export function summarizePrimaryParseForPrompt(card: StructuredGrammarCard): string {
  const pattern = deriveSentencePatternSummary(card).mainPattern;
  const badges = collectClauseBadges(card.parts);
  const structure = fingerprintParts(card.parts);
  const badgePart = badges.length > 0 ? `; clauses=[${badges.join(", ")}]` : "";
  return `pattern=${pattern}${badgePart}; meaning=${card.meaning}; tree=${structure}`;
}
