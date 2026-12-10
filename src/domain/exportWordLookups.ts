import type { WordLookupEntry } from "./wordLookup.ts";

function sanitizeTsvField(raw: string): string {
  return raw
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("\t", " ")
    .replace(/\r\n|\r|\n/g, "<br>")
    .trim();
}

function sanitizeMarkdownCell(raw: string): string {
  return raw
    .replaceAll("|", "\\|")
    .replace(/\r\n|\r|\n/g, " ")
    .trim();
}

export function formatWordLookupsAsAnkiTsv(entries: readonly WordLookupEntry[]): string {
  const lines = entries.map((entry) =>
    [
      sanitizeTsvField(entry.word),
      sanitizeTsvField(entry.lemma),
      sanitizeTsvField(entry.contextNote),
      sanitizeTsvField(entry.sourceSentence ?? ""),
      sanitizeTsvField(entry.sourceApp),
      String(entry.lookupCount),
    ].join("\t"),
  );
  return lines.join("\n");
}

export function formatWordLookupsAsMarkdown(entries: readonly WordLookupEntry[]): string {
  const header = [
    "| Word | Lemma | Meaning / Note | Context Sentence | Source | Count |",
    "| --- | --- | --- | --- | --- | ---: |",
  ];
  const rows = entries.map((entry) =>
    `| ${sanitizeMarkdownCell(entry.word)} | ${sanitizeMarkdownCell(entry.lemma)} | ${sanitizeMarkdownCell(entry.contextNote)} | ${sanitizeMarkdownCell(entry.sourceSentence ?? "")} | ${sanitizeMarkdownCell(entry.sourceApp)} | ${entry.lookupCount} |`,
  );
  return [...header, ...rows].join("\n");
}
