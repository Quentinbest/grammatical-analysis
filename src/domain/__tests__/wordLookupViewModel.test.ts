import { describe, expect, it } from "vitest";
import type { WordLookupState } from "../../hooks/useWordLookup.ts";
import {
  buildWordLookupViewModel,
  splitHighlightedSentence,
} from "../wordLookupViewModel.ts";

describe("splitHighlightedSentence", () => {
  it("highlights whole-word matches case-insensitively with word boundaries", () => {
    const segments = splitHighlightedSentence(
      "The bank clerk walked past the riverbank to the Bank.",
      "bank",
    );
    expect(segments).toEqual([
      { text: "The ", highlighted: false },
      { text: "bank", highlighted: true },
      { text: " clerk walked past the riverbank to the ", highlighted: false },
      { text: "Bank", highlighted: true },
      { text: ".", highlighted: false },
    ]);
  });

  it("matches phrases containing spaces or punctuation without word boundaries", () => {
    const segments = splitHighlightedSentence("We should follow up on this.", "follow up");
    expect(segments).toEqual([
      { text: "We should ", highlighted: false },
      { text: "follow up", highlighted: true },
      { text: " on this.", highlighted: false },
    ]);
  });

  it("returns unhighlighted text when word is empty and empty array when sentence is empty", () => {
    expect(splitHighlightedSentence("Hello world", "   ")).toEqual([
      { text: "Hello world", highlighted: false },
    ]);
    expect(splitHighlightedSentence("", "hello")).toEqual([]);
  });
});

describe("buildWordLookupViewModel", () => {
  it("derives lemma arrow, tags, collins stars, POS groups, inflections, prev lookup, and context segments", () => {
    const state: Extract<WordLookupState, { readonly kind: "active" }> = {
      kind: "active",
      requestId: "word-req-1",
      word: "went",
      contextSentence: "She went home early.",
      sourceApp: "Preview",
      offline: {
        kind: "hit",
        entry: {
          word: "go",
          matchedLemma: "go",
          phonetic: "ɡəʊ",
          translation: "v. 去；离开",
          definition: "v. move from one place to another",
          pos: "v",
          collins: 5,
          oxford: true,
          tag: "zk gk cet4 cet6 ielts",
          exchange: "p:went/d:gone/i:going/3:goes",
        },
      },
      lookupCount: 3,
      previousLookup: {
        lastSeenAt: Date.now() - 120_000,
        sourceApp: "Safari",
        sourceSentence: null,
      },
      llm: {
        kind: "ready",
        card: {
          kind: "structured",
          word: "went",
          lemma: "go",
          pos: "v.",
          contextMeaning: "去了",
          note: "过去式",
        },
        rawJson: "{}",
        latencyMs: 210,
      },
      escalation: { kind: "idle" },
    };

    const vm = buildWordLookupViewModel(state);
    expect(vm.displayLemma).toBe("go");
    expect(vm.showLemmaArrow).toBe(true);
    expect(vm.tags).toEqual(["zk", "gk", "cet4", "cet6"]);
    expect(vm.collinsStars).toBe(5);
    expect(vm.posGroups).toHaveLength(1);
    expect(vm.posGroups[0]?.pos).toBe("v.");
    expect(vm.posGroups[0]?.zhSenses).toEqual(["去；离开"]);
    expect(vm.posGroups[0]?.enDefs).toEqual(["move from one place to another"]);
    expect(vm.inflections.map((i) => `${i.code}:${i.value}`)).toEqual([
      "p:went",
      "d:gone",
      "i:going",
      "3:goes",
    ]);
    expect(vm.prevLookupText).toBe("上次查于 Safari · 2 分钟前");
    expect(vm.contextSegments).toEqual([
      { text: "She ", highlighted: false },
      { text: "went", highlighted: true },
      { text: " home early.", highlighted: false },
    ]);
  });

  it("hides lemma arrow when lemma matches word case-insensitively and handles missing offline hit", () => {
    const state: Extract<WordLookupState, { readonly kind: "active" }> = {
      kind: "active",
      requestId: "word-req-2",
      word: "Sanction",
      contextSentence: null,
      sourceApp: null,
      offline: { kind: "not-found" },
      lookupCount: 1,
      previousLookup: null,
      llm: {
        kind: "ready",
        card: {
          kind: "structured",
          word: "Sanction",
          lemma: "sanction",
          pos: "n.",
          contextMeaning: "制裁",
          note: "",
        },
        rawJson: "{}",
        latencyMs: 150,
      },
      escalation: { kind: "idle" },
    };

    const vm = buildWordLookupViewModel(state);
    expect(vm.displayLemma).toBe("sanction");
    expect(vm.showLemmaArrow).toBe(false);
    expect(vm.tags).toEqual([]);
    expect(vm.collinsStars).toBe(0);
    expect(vm.posGroups).toEqual([]);
    expect(vm.inflections).toEqual([]);
    expect(vm.prevLookupText).toBeNull();
    expect(vm.contextSegments).toEqual([]);
  });
});
