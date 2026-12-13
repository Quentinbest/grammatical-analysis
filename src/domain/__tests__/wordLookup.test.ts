import { describe, expect, it } from "vitest";
import {
  formatWordLookupsAsAnkiTsv,
  formatWordLookupsAsMarkdown,
} from "../exportWordLookups.ts";
import {
  type WordLookupEntry,
  isEscalatableReason,
  isEscalatedModelLabel,
  parseWordContextCard,
} from "../wordLookup.ts";

describe("parseWordContextCard", () => {
  it("parses valid JSON with or without markdown fences", () => {
    const fenced =
      '```json\n{"word":"sanction","lemma":"sanction","pos":"v.","context_meaning":"批准；认可","note":"在句中表示董事会拒绝批准预算超支。"}\n```';
    const card = parseWordContextCard(fenced, "sanction");
    expect(card).toEqual({
      kind: "structured",
      word: "sanction",
      lemma: "sanction",
      pos: "v.",
      contextMeaning: "批准；认可",
      note: "在句中表示董事会拒绝批准预算超支。",
    });
  });

  it("falls back cleanly when JSON is malformed or missing context_meaning", () => {
    const malformed = parseWordContextCard("{not json", "bank");
    expect(malformed.kind).toBe("fallback");
    expect(malformed.word).toBe("bank");

    const missing = parseWordContextCard('{"word":"bank","lemma":"bank"}', "bank");
    expect(missing.kind).toBe("fallback");
    if (missing.kind === "fallback") {
      expect(missing.parseError).toContain("context_meaning");
    }
  });

  it("treats JSON null as omitted on sense_index and english_hint while accepting valid values", () => {
    const withNulls = parseWordContextCard(
      JSON.stringify({
        word: "sanction",
        lemma: "sanction",
        pos: "v.",
        context_meaning: "批准；认可",
        note: "正式场合表示批准。",
        sense_index: null,
        english_hint: null,
      }),
      "sanction",
    );
    expect(withNulls).toEqual({
      kind: "structured",
      word: "sanction",
      lemma: "sanction",
      pos: "v.",
      contextMeaning: "批准；认可",
      note: "正式场合表示批准。",
    });

    const withValues = parseWordContextCard(
      JSON.stringify({
        word: "sanction",
        lemma: "sanction",
        pos: "v.",
        context_meaning: "批准；认可",
        note: "正式场合表示批准。",
        sense_index: 2,
        english_hint: "give official approval",
      }),
      "sanction",
    );
    expect(withValues).toEqual({
      kind: "structured",
      word: "sanction",
      lemma: "sanction",
      pos: "v.",
      contextMeaning: "批准；认可",
      note: "正式场合表示批准。",
      senseIndex: 2,
      englishHint: "give official approval",
    });
  });

  it("rejects non-null invalid types for sense_index and english_hint", () => {
    const badSenseType = parseWordContextCard(
      JSON.stringify({
        word: "sanction",
        context_meaning: "批准",
        sense_index: "2",
      }),
      "sanction",
    );
    expect(badSenseType.kind).toBe("fallback");
    if (badSenseType.kind === "fallback") {
      expect(badSenseType.parseError).toContain("sense_index");
    }

    const zeroSense = parseWordContextCard(
      JSON.stringify({
        word: "sanction",
        context_meaning: "批准",
        sense_index: 0,
      }),
      "sanction",
    );
    expect(zeroSense.kind).toBe("fallback");

    const badHintType = parseWordContextCard(
      JSON.stringify({
        word: "sanction",
        context_meaning: "批准",
        english_hint: 42,
      }),
      "sanction",
    );
    expect(badHintType.kind).toBe("fallback");
    if (badHintType.kind === "fallback") {
      expect(badHintType.parseError).toContain("english_hint");
    }
  });

  it("parses escalate reasons and omits missing, null, or invalid values", () => {
    for (const reason of ["NONE", "MISSING_SENSE", "IDIOM_METAPHOR", "COMPLEX_SYNTAX"] as const) {
      const card = parseWordContextCard(
        JSON.stringify({
          word: "boil",
          context_meaning: "徒劳无功",
          escalate: reason,
        }),
        "boil",
      );
      expect(card.kind).toBe("structured");
      if (card.kind === "structured") {
        expect(card.escalate).toBe(reason);
      }
    }

    for (const invalidValue of [null, "BOGUS", 123, true]) {
      const card = parseWordContextCard(
        JSON.stringify({
          word: "boil",
          context_meaning: "煮沸",
          escalate: invalidValue,
        }),
        "boil",
      );
      expect(card.kind).toBe("structured");
      if (card.kind === "structured") {
        expect(card.escalate).toBeUndefined();
      }
    }

    expect(isEscalatableReason("IDIOM_METAPHOR")).toBe(true);
    expect(isEscalatableReason("NONE")).toBe(false);
    expect(isEscalatableReason(undefined)).toBe(false);
    expect(isEscalatedModelLabel("gpt-4.1-mini -> claude-sonnet-4")).toBe(true);
    expect(isEscalatedModelLabel("gpt-4.1-mini")).toBe(false);
  });
});

describe("exportWordLookups", () => {
  const sampleEntries: readonly WordLookupEntry[] = [
    {
      id: "wl-1",
      word: "sanction",
      wordLower: "sanction",
      lemma: "sanction",
      contextNote: "批准；认可\n用于正式场合",
      sourceSentence: "The board refused to sanction\tthe overrun | urgently.",
      sourceApp: "Google Chrome",
      lookupCount: 3,
      firstLookedUpAt: 1700000000000,
      lastLookedUpAt: 1700000005000,
    },
  ];

  it("formats Anki TSV with escaped tabs, quotes, HTML angle brackets, and newlines", () => {
    const tsv = formatWordLookupsAsAnkiTsv([
      {
        ...sampleEntries[0]!,
        sourceSentence: 'The <board> refused to "sanction"\tthe overrun | urgently.',
      },
    ]);
    expect(tsv).toBe(
      "sanction\tsanction\t批准；认可<br>用于正式场合\tThe &lt;board&gt; refused to &quot;sanction&quot; the overrun | urgently.\tGoogle Chrome\t3",
    );
  });

  it("formats Markdown table with escaped pipes and single-line cells", () => {
    const md = formatWordLookupsAsMarkdown(sampleEntries);
    const lines = md.split("\n");
    expect(lines).toHaveLength(3);
    expect(lines[2]).toContain("批准；认可 用于正式场合");
    expect(lines[2]).toContain("The board refused to sanction\tthe overrun \\| urgently.");
    expect(lines[2]).toContain("| 3 |");
  });
});
