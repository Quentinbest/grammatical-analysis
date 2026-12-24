import type { ClauseGroup, SentencePart, SurfaceFidelityReport } from "./types.ts";

function normalizeTypography(input: string): string {
  return input
    .normalize("NFC")
    .replace(/[\u2018\u2019\u201A\u201B\u2032]/g, "'")
    .replace(/[\u201C\u201D\u201E\u201F\u2033]/g, '"')
    .replace(/[\u2013\u2014]/g, " ")
    .replace(/\u2212/g, "-")
    .replace(/\u2026/g, "...")
    .replace(/\uFB00/g, "ff")
    .replace(/\uFB01/g, "fi")
    .replace(/\uFB02/g, "fl")
    .replace(/\uFB03/g, "ffi")
    .replace(/\uFB04/g, "ffl")
    .replace(/\u00A0/g, " ");
}

/**
 * Tokenize surface text into normalized Unicode word tokens for alignment checking.
 * Preserves contractions (`don't`, `that'd`), hyphenated compounds, and accented Unicode letters
 * while treating em/en dashes as word separators.
 */
export function tokenizeSurfaceWords(text: string): string[] {
  const normalized = normalizeTypography(text);
  const matches = normalized.match(/[\p{L}\p{N}]+(?:['-][\p{L}\p{N}]+)*/gu);
  if (!matches) {
    return [];
  }
  return matches.map((tok) => tok.replace(/^'+|'+$/g, "")).filter((tok) => tok.length > 0);
}

function appendSurfaceFragment(fragments: string[], raw: string): void {
  const trimmed = raw.trim();
  if (!trimmed) {
    return;
  }
  // Attach split leading-apostrophe contractions (e.g. "that" + "'d be" -> "that'd be")
  // or "n't" to the preceding word fragment so split tokens match `sourceText`.
  const normalized = normalizeTypography(trimmed);
  if (
    fragments.length > 0 &&
    /^(?:'(?:d|s|ll|ve|re|m|t)|n't)\b/i.test(normalized)
  ) {
    fragments[fragments.length - 1] = `${fragments[fragments.length - 1]}${normalized}`;
  } else {
    fragments.push(normalized);
  }
}

function collectClauseFragments(clause: ClauseGroup, fragments: string[]): void {
  const connector = clause.connector?.trim();
  // Mirror UnifiedCard.tsx rendering semantics exactly: `clause.connector` is suppressed
  // ONLY when `clause.items[0]?.kind === "connector"`.
  const hasLeadingInlineConnector = clause.items[0]?.kind === "connector";
  if (connector && !hasLeadingInlineConnector) {
    appendSurfaceFragment(fragments, connector);
  }

  for (const item of clause.items) {
    if (item.kind === "gap") {
      continue;
    }
    if (item.kind === "clause") {
      collectClauseFragments(item, fragments);
    } else {
      appendSurfaceFragment(fragments, item.text);
    }
  }
}

/** Linearize `parts` in exact rendered reading order, excluding elided `GapSlot` nodes. */
export function linearizeCardSurfaceTokens(parts: readonly SentencePart[]): string[] {
  const fragments: string[] = [];
  for (const part of parts) {
    if (part.kind === "clause") {
      collectClauseFragments(part, fragments);
    } else if (part.kind === "punct") {
      continue;
    } else {
      appendSurfaceFragment(fragments, part.text);
    }
  }
  return tokenizeSurfaceWords(fragments.join(" "));
}

/**
 * Deterministically compare linearized card tokens against `sourceText`.
 * Flags any dropped, inserted, or mutated word tokens while ignoring `GapSlot`
 * elisions and typographic punctuation normalization.
 */
export function verifySurfaceFidelity(
  sourceText: string,
  parts: readonly SentencePart[],
): SurfaceFidelityReport {
  const expected = tokenizeSurfaceWords(sourceText);
  const actual = linearizeCardSurfaceTokens(parts);

  if (expected.length === 0) {
    return {
      ok: true,
      divergenceRatio: 0,
      missingTokens: [],
      extraTokens: [],
      mutatedPairs: [],
      summary: "",
    };
  }

  const m = expected.length;
  const n = actual.length;
  const dp: number[][] = Array.from({ length: m + 1 }, () => new Array<number>(n + 1).fill(0));
  for (let i = 0; i <= m; i += 1) {
    dp[i]![0] = i;
  }
  for (let j = 0; j <= n; j += 1) {
    dp[0]![j] = j;
  }

  for (let i = 1; i <= m; i += 1) {
    const eLow = expected[i - 1]!.toLowerCase();
    for (let j = 1; j <= n; j += 1) {
      const aLow = actual[j - 1]!.toLowerCase();
      const subCost = eLow === aLow ? 0 : 1;
      dp[i]![j] = Math.min(
        dp[i - 1]![j]! + 1,
        dp[i]![j - 1]! + 1,
        dp[i - 1]![j - 1]! + subCost,
      );
    }
  }

  const missingTokens: string[] = [];
  const extraTokens: string[] = [];
  const mutatedPairs: { readonly expected: string; readonly actual: string }[] = [];

  let i = m;
  let j = n;
  while (i > 0 || j > 0) {
    if (
      i > 0 &&
      j > 0 &&
      expected[i - 1]!.toLowerCase() === actual[j - 1]!.toLowerCase() &&
      dp[i]![j] === dp[i - 1]![j - 1]
    ) {
      i -= 1;
      j -= 1;
    } else if (i > 0 && j > 0 && dp[i]![j] === dp[i - 1]![j - 1]! + 1) {
      mutatedPairs.push({ expected: expected[i - 1]!, actual: actual[j - 1]! });
      i -= 1;
      j -= 1;
    } else if (i > 0 && dp[i]![j] === dp[i - 1]![j]! + 1) {
      missingTokens.push(expected[i - 1]!);
      i -= 1;
    } else {
      extraTokens.push(actual[j - 1]!);
      j -= 1;
    }
  }

  missingTokens.reverse();
  extraTokens.reverse();
  mutatedPairs.reverse();

  const editDistance = dp[m]![n]!;
  const divergenceRatio = editDistance / Math.max(m, n);
  const ok = editDistance === 0;

  const segments: string[] = [];
  if (missingTokens.length > 0) {
    segments.push(`漏词: ${missingTokens.slice(0, 4).join(", ")}`);
  }
  if (mutatedPairs.length > 0) {
    segments.push(
      `改动: ${mutatedPairs
        .slice(0, 3)
        .map((p) => `${p.expected}→${p.actual}`)
        .join(", ")}`,
    );
  }
  if (extraTokens.length > 0) {
    segments.push(`多余词: ${extraTokens.slice(0, 4).join(", ")}`);
  }

  return {
    ok,
    divergenceRatio,
    missingTokens,
    extraTokens,
    mutatedPairs,
    summary: segments.join(" · "),
  };
}
