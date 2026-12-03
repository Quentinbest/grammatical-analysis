import type {
  BasicSentencePattern,
  ClauseGroup,
  ClauseId,
  GapIndex,
  SentencePart,
  StructuredGrammarCard,
  SyntacticRole,
  TokenId,
} from "./types.ts";

export type FoldedClauses = ReadonlySet<ClauseId>;

export type TokenNoteRole = SyntacticRole | "conn" | "gap";

export interface TokenNote {
  readonly title: string;
  readonly note: string;
  readonly role: TokenNoteRole;
}

export interface ConstituentFocusState {
  readonly lockedId: TokenId | null;
  readonly hoveredId: TokenId | null;
  readonly suppressedHoverId: TokenId | null;
}

export const IDLE_CONSTITUENT_FOCUS: ConstituentFocusState = {
  lockedId: null,
  hoveredId: null,
  suppressedHoverId: null,
};

export function hoverConstituent(
  state: ConstituentFocusState,
  id: TokenId,
): ConstituentFocusState {
  if (state.suppressedHoverId === id) {
    return state;
  }
  if (state.hoveredId === id && state.suppressedHoverId === null) {
    return state;
  }
  return {
    lockedId: state.lockedId,
    hoveredId: id,
    suppressedHoverId: null,
  };
}

export function leaveConstituent(
  state: ConstituentFocusState,
  id: TokenId,
): ConstituentFocusState {
  const nextHovered = state.hoveredId === id ? null : state.hoveredId;
  const nextSuppressed = state.suppressedHoverId === id ? null : state.suppressedHoverId;
  if (nextHovered === state.hoveredId && nextSuppressed === state.suppressedHoverId) {
    return state;
  }
  return {
    lockedId: state.lockedId,
    hoveredId: nextHovered,
    suppressedHoverId: nextSuppressed,
  };
}

export function toggleLockConstituent(
  state: ConstituentFocusState,
  id: TokenId,
): ConstituentFocusState {
  if (state.lockedId === id) {
    return {
      lockedId: null,
      hoveredId: null,
      suppressedHoverId: id,
    };
  }
  return {
    lockedId: id,
    hoveredId: state.hoveredId === id ? id : null,
    suppressedHoverId: null,
  };
}

export function pruneConstituentFocus(
  state: ConstituentFocusState,
  isVisible: (id: TokenId) => boolean,
): ConstituentFocusState {
  const nextLocked = state.lockedId !== null && isVisible(state.lockedId) ? state.lockedId : null;
  const nextHovered =
    state.hoveredId !== null && isVisible(state.hoveredId) ? state.hoveredId : null;
  const nextSuppressed =
    state.suppressedHoverId !== null && isVisible(state.suppressedHoverId)
      ? state.suppressedHoverId
      : null;
  if (
    nextLocked === state.lockedId &&
    nextHovered === state.hoveredId &&
    nextSuppressed === state.suppressedHoverId
  ) {
    return state;
  }
  return {
    lockedId: nextLocked,
    hoveredId: nextHovered,
    suppressedHoverId: nextSuppressed,
  };
}

export function resolveActiveConstituentId(state: ConstituentFocusState): TokenId | null {
  return state.hoveredId ?? state.lockedId;
}

export function isConstituentLocked(state: ConstituentFocusState): boolean {
  const active = resolveActiveConstituentId(state);
  return active !== null && state.lockedId === active;
}

export interface ClausePatternItem {
  readonly clauseId: ClauseId;
  readonly badge: string;
  readonly pattern: BasicSentencePattern;
  readonly skeleton: string;
  readonly depth: number;
}

export interface SentencePatternSummary {
  readonly sentenceKind: "simple" | "complex";
  readonly mainPattern: BasicSentencePattern;
  readonly mainSkeleton: string;
  readonly clauses: readonly ClausePatternItem[];
}

export function createEmptyFoldState(): FoldedClauses {
  return new Set<ClauseId>();
}

export function toggleClauseFold(
  folded: FoldedClauses,
  clauseId: ClauseId,
): FoldedClauses {
  const next = new Set<ClauseId>(folded);
  if (next.has(clauseId)) {
    next.delete(clauseId);
  } else {
    next.add(clauseId);
  }
  return next;
}

function findClausePath(clause: ClauseGroup, targetId: ClauseId): ClauseId[] | null {
  if (clause.id === targetId) {
    return [clause.id];
  }
  for (const item of clause.items) {
    if (item.kind === "clause") {
      const childPath = findClausePath(item, targetId);
      if (childPath !== null) {
        return [clause.id, ...childPath];
      }
    }
  }
  return null;
}

export function unfoldClausePath(
  card: StructuredGrammarCard,
  folded: FoldedClauses,
  clauseId: ClauseId,
): FoldedClauses {
  for (const part of card.parts) {
    if (part.kind !== "clause") {
      continue;
    }
    const path = findClausePath(part, clauseId);
    if (path !== null) {
      if (!path.some((id) => folded.has(id))) {
        return folded;
      }
      const next = new Set<ClauseId>(folded);
      for (const id of path) {
        next.delete(id);
      }
      return next;
    }
  }
  return folded;
}

function collectClauseIds(clause: ClauseGroup, target: Set<ClauseId>): void {
  target.add(clause.id);
  for (const item of clause.items) {
    if (item.kind === "clause") {
      collectClauseIds(item, target);
    }
  }
}

export function setAllClausesFolded(
  card: StructuredGrammarCard,
  shouldFold: boolean,
): FoldedClauses {
  if (!shouldFold) {
    return new Set<ClauseId>();
  }
  const next = new Set<ClauseId>();
  for (const part of card.parts) {
    if (part.kind === "clause") {
      collectClauseIds(part, next);
    }
  }
  return next;
}

export function hasFoldableClauses(card: StructuredGrammarCard): boolean {
  return card.parts.some((part) => part.kind === "clause");
}

export function shouldBreakBeforePart(
  parts: readonly SentencePart[],
  idx: number,
): boolean {
  if (idx <= 0 || idx >= parts.length) {
    return false;
  }
  const part = parts[idx];
  const prevPart = parts[idx - 1];
  if (!part || !prevPart || part.kind === "punct") {
    return false;
  }
  if (part.kind === "connector") {
    return true;
  }
  if (part.kind === "clause") {
    return prevPart.kind !== "connector";
  }
  if (prevPart.kind === "clause") {
    return true;
  }
  return prevPart.kind === "punct" && idx >= 2 && parts[idx - 2]?.kind === "clause";
}

export function hasLineBreakTargets(card: StructuredGrammarCard): boolean {
  return card.parts.some((_, idx) => shouldBreakBeforePart(card.parts, idx));
}

export function areAllClausesFolded(
  card: StructuredGrammarCard,
  folded: FoldedClauses,
): boolean {
  let topLevelCount = 0;
  for (const part of card.parts) {
    if (part.kind === "clause") {
      topLevelCount += 1;
      if (!folded.has(part.id)) {
        return false;
      }
    }
  }
  return topLevelCount > 0;
}

function findClauseFoldedState(
  clause: ClauseGroup,
  targetId: ClauseId,
  folded: FoldedClauses,
  ancestorFolded: boolean,
): boolean | null {
  const selfFolded = ancestorFolded || folded.has(clause.id);
  if (clause.id === targetId) {
    return selfFolded;
  }
  for (const item of clause.items) {
    if (item.kind === "clause") {
      const found = findClauseFoldedState(item, targetId, folded, selfFolded);
      if (found !== null) {
        return found;
      }
    }
  }
  return null;
}

export function isClauseFolded(
  card: StructuredGrammarCard,
  clauseId: ClauseId,
  folded: FoldedClauses,
): boolean {
  for (const part of card.parts) {
    if (part.kind === "clause") {
      const found = findClauseFoldedState(part, clauseId, folded, false);
      if (found !== null) {
        return found;
      }
    }
  }
  return false;
}

function clauseHasVisibleGapSlots(clause: ClauseGroup, folded: FoldedClauses): boolean {
  if (folded.has(clause.id)) {
    return false;
  }
  for (const item of clause.items) {
    if (item.kind === "gap") {
      return true;
    }
    if (item.kind === "clause" && clauseHasVisibleGapSlots(item, folded)) {
      return true;
    }
  }
  return false;
}

export function hasVisibleGapSlots(
  card: StructuredGrammarCard,
  folded: FoldedClauses,
): boolean {
  for (const part of card.parts) {
    if (part.kind === "clause" && clauseHasVisibleGapSlots(part, folded)) {
      return true;
    }
  }
  return false;
}

function clauseHasGapSlots(clause: ClauseGroup): boolean {
  for (const item of clause.items) {
    if (item.kind === "gap") {
      return true;
    }
    if (item.kind === "clause" && clauseHasGapSlots(item)) {
      return true;
    }
  }
  return false;
}

export function hasGapSlots(card: StructuredGrammarCard): boolean {
  for (const part of card.parts) {
    if (part.kind === "clause" && clauseHasGapSlots(part)) {
      return true;
    }
  }
  return false;
}

function clauseHasOmittedHints(clause: ClauseGroup): boolean {
  if (clause.omittedHint !== undefined && clause.omittedHint.length > 0) {
    return true;
  }
  for (const item of clause.items) {
    if (item.kind === "clause" && clauseHasOmittedHints(item)) {
      return true;
    }
  }
  return false;
}

export function hasOmittedHints(card: StructuredGrammarCard): boolean {
  for (const part of card.parts) {
    if (part.kind === "clause" && clauseHasOmittedHints(part)) {
      return true;
    }
  }
  return false;
}

export function shouldDrawGapArc(sameLine: boolean, isSelected: boolean): boolean {
  return sameLine || isSelected;
}

export function formatGapTitle(index: GapIndex): string {
  return `空位 □${index}`;
}

function isTokenVisibleInClause(
  clause: ClauseGroup,
  id: TokenId,
  folded: FoldedClauses,
  showGapLayer: boolean,
): boolean {
  if (folded.has(clause.id)) {
    return false;
  }
  for (const item of clause.items) {
    switch (item.kind) {
      case "sub-token":
      case "connector":
        if (item.id === id) {
          return true;
        }
        break;
      case "gap":
        if (item.id === id) {
          return showGapLayer;
        }
        break;
      case "clause":
        if (isTokenVisibleInClause(item, id, folded, showGapLayer)) {
          return true;
        }
        break;
      default: {
        const _exhaustive: never = item;
        return _exhaustive;
      }
    }
  }
  return false;
}

export function isTokenVisible(
  card: StructuredGrammarCard,
  id: TokenId,
  folded: FoldedClauses,
  showGapLayer: boolean,
): boolean {
  for (const part of card.parts) {
    switch (part.kind) {
      case "token":
      case "connector":
        if (part.id === id) {
          return true;
        }
        break;
      case "clause":
        if (isTokenVisibleInClause(part, id, folded, showGapLayer)) {
          return true;
        }
        break;
      case "punct":
        break;
      default: {
        const _exhaustive: never = part;
        return _exhaustive;
      }
    }
  }
  return false;
}

function findTokenNoteInClause(clause: ClauseGroup, id: TokenId): TokenNote | null {
  for (const item of clause.items) {
    switch (item.kind) {
      case "sub-token":
        if (item.id === id && item.note.trim().length > 0) {
          return { title: item.text, note: item.note, role: item.role };
        }
        break;
      case "gap":
        if (item.id === id && item.note.trim().length > 0) {
          return { title: formatGapTitle(item.index), note: item.note, role: "gap" };
        }
        break;
      case "connector":
        if (item.id === id && item.note.trim().length > 0) {
          return { title: item.text, note: item.note, role: "conn" };
        }
        break;
      case "clause": {
        const nested = findTokenNoteInClause(item, id);
        if (nested !== null) {
          return nested;
        }
        break;
      }
      default: {
        const _exhaustive: never = item;
        return _exhaustive;
      }
    }
  }
  return null;
}

export function findTokenNote(
  card: StructuredGrammarCard,
  id: TokenId | null,
): TokenNote | null {
  if (id === null) {
    return null;
  }

  for (const part of card.parts) {
    switch (part.kind) {
      case "token":
        if (part.id === id && part.note.trim().length > 0) {
          return { title: part.text, note: part.note, role: part.role };
        }
        break;
      case "connector":
        if (part.id === id && part.note.trim().length > 0) {
          return { title: part.text, note: part.note, role: "conn" };
        }
        break;
      case "clause": {
        const found = findTokenNoteInClause(part, id);
        if (found !== null) {
          return found;
        }
        break;
      }
      case "punct":
        break;
      default: {
        const _exhaustive: never = part;
        return _exhaustive;
      }
    }
  }

  return null;
}

function derivePatternFromRoleCounts(objCount: number, compCount: number): BasicSentencePattern {
  if (objCount >= 2) {
    return "S+V+O+O";
  }
  if (objCount >= 1 && compCount >= 1) {
    return "S+V+O+C";
  }
  if (objCount >= 1) {
    return "S+V+O";
  }
  if (compCount >= 1) {
    return "S+V+C";
  }
  return "S+V";
}

function isObjectClauseBadge(badge: string): boolean {
  return (
    badge.includes("宾语从句") ||
    badge.includes("宾语子句") ||
    badge.includes("名词子句") ||
    badge.includes("名词从句") ||
    badge.includes("受词子句")
  );
}

function collectClausePatterns(
  clause: ClauseGroup,
  depth: number,
  target: ClausePatternItem[],
): void {
  let hasSubj = false;
  let seenPred = false;
  let objCount = 0;
  let compCount = 0;
  let postPredGapCount = 0;
  let stopPatternCount = false;
  const skeletonParts: string[] = [];
  const nestedClauses: ClauseGroup[] = [];

  for (const item of clause.items) {
    switch (item.kind) {
      case "sub-token":
        if (!stopPatternCount) {
          if (item.role === "subj") {
            hasSubj = true;
          } else if (item.role === "pred") {
            seenPred = true;
          } else if (item.role === "obj") {
            objCount += 1;
          } else if (item.role === "comp") {
            compCount += 1;
          }
        }
        if (item.role !== "mod") {
          skeletonParts.push(item.text);
        }
        break;
      case "gap":
        if (!stopPatternCount && seenPred) {
          postPredGapCount += 1;
        }
        skeletonParts.push(`□${item.index}`);
        break;
      case "clause":
        if (!stopPatternCount && seenPred && isObjectClauseBadge(item.badge)) {
          objCount += 1;
        }
        nestedClauses.push(item);
        break;
      case "connector":
        if (seenPred) {
          stopPatternCount = true;
        }
        break;
      default: {
        const _exhaustive: never = item;
        return _exhaustive;
      }
    }
  }

  const effectiveObjCount = hasSubj ? objCount + postPredGapCount : objCount;

  target.push({
    clauseId: clause.id,
    badge: clause.badge,
    pattern: clause.pattern ?? derivePatternFromRoleCounts(effectiveObjCount, compCount),
    skeleton: skeletonParts.join(" · "),
    depth,
  });

  for (const nested of nestedClauses) {
    collectClausePatterns(nested, depth + 1, target);
  }
}

export function deriveSentencePatternSummary(
  card: StructuredGrammarCard,
): SentencePatternSummary {
  let seenMainPred = false;
  let stopMainPatternCount = false;
  let mainObjCount = 0;
  let mainCompCount = 0;
  const mainSkeletonParts: string[] = [];
  const clauses: ClausePatternItem[] = [];

  for (const part of card.parts) {
    switch (part.kind) {
      case "token":
        if (!stopMainPatternCount) {
          if (part.role === "pred") {
            seenMainPred = true;
          } else if (part.role === "obj") {
            mainObjCount += 1;
          } else if (part.role === "comp") {
            mainCompCount += 1;
          }
        }
        if (part.role !== "mod") {
          mainSkeletonParts.push(part.text);
        }
        break;
      case "clause":
        if (!stopMainPatternCount && seenMainPred && isObjectClauseBadge(part.badge)) {
          mainObjCount += 1;
        }
        collectClausePatterns(part, 1, clauses);
        break;
      case "connector":
        if (seenMainPred) {
          stopMainPatternCount = true;
        }
        break;
      case "punct":
        break;
      default: {
        const _exhaustive: never = part;
        return _exhaustive;
      }
    }
  }

  return {
    sentenceKind: clauses.length > 0 ? "complex" : "simple",
    mainPattern: card.sentencePattern ?? derivePatternFromRoleCounts(mainObjCount, mainCompCount),
    mainSkeleton: mainSkeletonParts.join(" · "),
    clauses,
  };
}
