# Tier 4 architecture sketch (Arena-synthesized)

This document defines the types, signatures, module boundaries, and design tradeoffs for Tier 4 (`PR-T4-01` through `PR-T4-04`). It synthesizes three independent Arena proposals (`pro`, `inherit`, `flash`) scored by an independent read-only cross-judge, backed by throwaway byte-budget, URL-parsing, Anki-HTML, and UX prototypes.

## Arena synthesis summary

- **Chosen base:** Candidate 1 (`23/25` cross-judge score vs `18/25` for Candidate 2 and `18/25` for Candidate 3). Candidate 1 is the only proposal that keeps both Pass-1 (`4,262 B` verified) and Pass-2 (`4,195 B` verified) schemas well under the `4,500 B` ceiling without merging `mainToken`/`subToken`, eliminates Pass-2 failure coupling and latency tax on unambiguous sentences, hardens deep-link abuse surfaces end-to-end, and fixes real bugs in `ankiconnect.rs` and `window.rs`.
- **Grafts folded in:**
  1. **Streaming `context_note` guard (from Candidate 3):** Gate `<WordEncounterTimeline>` lazy-load/refresh and `<AnkiSyncButton>` on `state.llm.kind !== "streaming"` so fresh glosses persist to SQLite before display or Anki export.
  2. **Exit `UnifiedCard.tsx` grandfathering + controlled `parseMode` (from Candidates 2 and 3):** Extract `CardControlsBar.tsx`, `PatternPanel.tsx`, and `ConstituentPopover.tsx` so `UnifiedCard.tsx` drops from `1,028` lines to `~700` lines (below the standard `800`-line limit), and expose optional `parseMode`/`onParseModeChange` props for `GrammarStage.tsx`.
  3. **Story highlight jump + `addTags` compatibility (from Candidates 2 and 3):** Clicking a `**word**` highlight in `VocabStoryPanel` scrolls to and expands `<WordEncounterTimeline>` with inline FSRS rating controls. In `ankiconnect.rs`, ignore `"unsupported action"` on `addTags` so minimal mocks stay green.
  4. **`tauri::Url` + extra BiDi marks + `.finally()` bootstrap gate (from Candidates 2 and 3):** Parse deep links with `tauri::Url` (`tauri-2.12.7/src/lib.rs:92`) instead of coupling `os/` to `reqwest::Url`, extend `strip_control_and_bidi` with `U+200E`, `U+200F`, and `U+061C`, and gate `claim_pending_deep_links("main")` inside `.finally()` after `useAppDataSync`'s `Promise.all` settles (fixing the race against `buildDefaultProviders()[0]?.id` and surfacing an onboarding prompt if `providers` is empty).
- **Base blind spots resolved during grafting:**
  - Enrich `secondary_context_note` server-side inside `run_vocab_story_review` via `list_word_lookup_contexts_for_words` so unexpanded `VocabTab` rows need no extra IPC.
  - Bound `analysis_alternatives` at `MAX_ANALYSIS_ALTERNATIVES = 500` (LRU trim on insert) and clean up matching rows on history delete/clear.
  - Explicitly issue batched `addTags` for both `"grammatical-analysis"` (all updated note IDs) and `"blindspot"` (`blindspot_update_ids`).
- **Rejected alternatives:** Inline single-pass `alternativeParse` (`4,594 B` strict-safe, fails `4,500 B` ceiling, couples Pass-2 errors to primary card fallback, and adds latency/hallucination risk on unambiguous sentences); merging `mainToken`/`subToken` into one enum; recursive `$ref` clauses (`3,323 B`, rejected by gateways); adding `tauri-plugin-deep-link` or `tauri-plugin-single-instance`; storing stale `anki_synced_at` in SQLite; adding a tab bar inside the `400x260` `word-popover`.

---

## Pre-flight codebase constraints

| File | Current Lines / Size | CI Ceiling | Required Action |
| --- | ---: | ---: | --- |
| `src/components/UnifiedCard/UnifiedCard.tsx` | 1,028 lines | 1,030 | Extract `CardControlsBar`, `PatternPanel`, `ConstituentPopover` first (~700 lines) |
| `src-tauri/src/commands/word.rs` | 837 lines | 838 | Do not add commands here |
| `src-tauri/src/storage/vocab.rs` | 796 lines | 800 | Put batched context/sync queries in `src-tauri/src/storage/vocab_contexts.rs` |
| `src/components/WordPopover/WordPopoverContent.tsx` | 785 lines | 800 | Reuse shared `<WordEncounterTimeline>` and `<AnkiSyncButton>` |
| `src/components/SettingsDrawer/VocabTab.tsx` | 747 lines | 800 | Extract `<AnkiSettingsPanel>` and `<VocabStoryPanel>` |
| `src-tauri/src/llm/schema.rs` | 4,490 B | 4,500 B | Factor `ns`, `nb`, `r`, `oi`, `p` in `$defs` while keeping `mt`/`st` separate |

---

## Module contracts by PR

### PR-T4-01. Two-stage dual-view syntactic analysis and `UnifiedCard` extraction

- **Backend schemas (`src-tauri/src/llm/schema.rs`):**
  - Share `fn shared_tree_defs() -> serde_json::Value` with `ns` (`["string","null"]`), `nb` (`["boolean","null"]`), `r` (roles), `oi` (optional gap index), `p` (sentence pattern), separate `mt` (`enum: ["token"]`) and `st` (`enum: ["sub-token"]`), and non-recursive 4-level `clauseD1..clauseD4`.
  - Pass 1 `grammar_card_json_schema()` adds nullable `ambiguityNote` (`4,262 B` verified, `238 B` headroom).
  - Pass 2 `alternative_parse_json_schema()` validates `{ hasAlternative, explanation, alternative }` reusing `shared_tree_defs()` (`4,195 B` verified, `305 B` headroom). `hasAlternative: false` + `alternative: null` lets Pass 2 honestly refute a Pass-1 false alarm.
- **Prompts (`src-tauri/src/retrieval/prompt_builder.rs`):**
  - Add one concise rule in `OUTPUT_SCHEMA_BLOCK` instructing the model to emit `ambiguityNote: null` unless genuine structural ambiguity (PP-attachment, modifier/quantifier scope, coordination scope, reduced-clause control, or garden-path parsing) changes meaning.
  - Add `build_alternative_parse_prompt(source_text, primary_summary, ambiguity_note)` wrapping all untrusted inputs with `prompt_guard::wrap_untrusted_text` and appending `ANTI_INJECTION_DIRECTIVE`.
- **Cache table (`src-tauri/migrations/006_analysis_alternatives.sql`, `src-tauri/src/storage/alternatives.rs`):**
  - Keyed by `(source_hash, primary_hash, provider_id, model)` (`WITHOUT ROWID`), capped at `MAX_ANALYSIS_ALTERNATIVES = 500` via LRU trim on insert, and pruned when matching history entries are deleted or cleared. Never mutates `history.raw_json`.
- **Command (`src-tauri/src/commands/analysis_alt.rs`):**

```rust
pub const ALT_PARSE_REQUEST_PREFIX: &str = "alt-parse-";

#[tauri::command]
pub async fn run_alternative_parse(
    request: RunAlternativeParseInput,
    channel: Channel<AlternativeParseStreamEvent>,
    state: State<'_, AppState>,
) -> Result<(), String>;

#[tauri::command]
pub fn cancel_alternative_parse(request_id: String, state: State<'_, AppState>) -> Result<(), String>;

#[tauri::command]
pub fn get_cached_alternative_parse(
    source_text: String,
    primary_hash: String,
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<Option<CachedAlternativeParse>, String>;
```

- **Frontend types, parser, contrast view-model, and UI (`src/domain/types.ts`, `parseCard.ts`, `dualParseViewModel.ts`, `src/hooks/useAlternativeParse.ts`, `src/components/UnifiedCard/`):**

```ts
export interface AlternativeGrammarParse {
  readonly label: string;
  readonly meaning: string;
  readonly sentencePattern?: BasicSentencePattern;
  readonly parts: readonly SentencePart[];
  readonly recombination: string;
  readonly fidelity?: SurfaceFidelityReport;
}

export interface AlternativeParseResult {
  readonly hasAlternative: boolean;
  readonly explanation: string;
  readonly alternative: AlternativeGrammarParse | null;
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
): ActiveParseProjection;

export function computeParseContrast(
  primary: StructuredGrammarCard,
  alt: AlternativeGrammarParse,
): ParseContrastSummary;
```

  - `parseGrammarCard` treats `ambiguityNote: null | undefined` as omitted and rejects non-null non-string values.
  - `parseAlternativeParseResponse` runs independently of `parseGrammarCard` (Pass-2 errors show an inline retry notice without touching the primary card), strips orphan gaps, and runs `verifySurfaceFidelity`.
  - `useAlternativeParse` uses a module-level monotonic request counter and checks `cardIdentity` before committing streamed events.
  - Extract `CardControlsBar.tsx`, `PatternPanel.tsx`, and `ConstituentPopover.tsx` so `UnifiedCard.tsx` drops to `~700` lines. Render segmented `主解析` / `备选解析` toggle (`aria-pressed`, `UI_COPY.a11y` in `src/domain/copy.ts`) plus `computeParseContrast` inside `CardControlsBar`, resetting `foldedClauses`, `highlightedClauseId`, `focusState`, and `traceArcs` on toggle.

### PR-T4-02. Zero-crate `grammatical-analysis://` URL scheme and race-free cold start

- **OS registration (`src-tauri/Info.plist`):** Declare `CFBundleURLTypes` with scheme `grammatical-analysis` (merged by Tauri's macOS bundler; verified via `plutil -p` on built `.app/Contents/Info.plist`). Zero new crates in `Cargo.toml`.
- **Shared control/BiDi sanitizer (`src-tauri/src/llm/prompt_guard.rs`):** Extract `pub fn strip_control_and_bidi(raw: &str, allow_whitespace_controls: bool) -> String` stripping NUL, C0/DEL, and `U+200E`, `U+200F`, `U+061C`, `U+202A..=U+202E`, `U+2066..=U+2069` while leaving `<`, `>`, and `&` intact for UI display and `verifySurfaceFidelity` (`wrap_untrusted_text` continues escaping `<`/`>` at every LLM boundary).
- **Pure URL boundary (`src-tauri/src/os/deep_link.rs`, using `tauri::Url`):**

```rust
pub const DEEP_LINK_SCHEME: &str = "grammatical-analysis";
pub const MAX_RAW_URL_BYTES: usize = 32_768;
pub const MAX_DEEP_LINK_ANALYZE_CHARS: usize = 4_000;
pub const MAX_DEEP_LINK_LOOKUP_CHARS: usize = 128;
pub const MAX_DEEP_LINK_CONTEXT_CHARS: usize = 2_000;
pub const MAX_DEEP_LINK_APP_CHARS: usize = 64;
pub const MAX_PENDING_DEEP_LINKS: usize = 8;
pub const DEEP_LINK_DEDUP_WINDOW: Duration = Duration::from_millis(1_500);
pub const DEEP_LINK_RATE_WINDOW: Duration = Duration::from_secs(10);
pub const DEEP_LINK_MAX_PER_WINDOW: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DeepLinkAction {
    Analyze { text: String, source_app: Option<String> },
    Lookup { text: String, context_sentence: Option<String>, source_app: Option<String> },
}

pub fn parse_deep_link_url(raw: &str) -> Result<DeepLinkAction, DeepLinkError>;
```

  - Enforces 32 KiB pre-parse cap, scheme/host allowlist (`analyze` or `lookup` only), empty credentials/port/path, duplicate query-param rejection, per-action length caps, 1.5s burst dedup, and `6/10s` sliding-window rate limit. Never logs raw sentence text at `INFO`/`WARN`.
- **Atomic cold-start drain (`src-tauri/src/commands/deep_link.rs`, wired in `src-tauri/src/lib.rs` `RunEvent::Opened { urls }`):**
  - `claim_pending_deep_links(window_label: String) -> Result<Vec<PendingDeepLinkPayload>, String>` atomically marks the window ready and returns buffered actions in order (idempotent on repeat calls).
  - `main` invokes `claim_pending_deep_links("main")` inside `.finally()` after both event listeners mount and `useAppDataSync`'s `Promise.all` settles (preventing dispatch against the unhydrated default provider and showing an onboarding prompt if `providers` is empty).
  - `word-popover` invokes `claim_pending_deep_links("word-popover")` inside `.finally()` after its listener mounts and `get_selected_provider_id` settles. Warm-start links emit directly to `selection://captured` and `selection://word-lookup`.

### PR-T4-03. Official PopClip and Raycast ecosystem bridges

- **`integrations/popclip/GrammaticalAnalysis.popclipext/Config.yaml` and `README.md`:** Declarative URL actions (zero shell scripts), with `Lookup Word` gated by a 1–3 word regex (`^\s*\S+(?:\s+\S+){0,2}\s*$`) and `Analyze Sentence` available for any text selection, both passing `sourceApp=PopClip`.
- **`integrations/raycast/`:** TypeScript `@raycast/api` extension (`analyze-sentence.ts`, `lookup-word.ts`) reading optional argument or `getSelectedText()`, encoding with `encodeURIComponent` (`%20`, `%2B`, `%26`), and calling `open(...)`, plus zero-dependency shell script fallbacks using `python3` `urllib.parse.quote` (never raw shell interpolation).
- **`docs/integrations.md`** (linked from `README.md`): Setup, encoding rules (`%2B` required for literal `+`), limits, and `open -a` smoke tests.

### PR-T4-04. Shared encounter timeline, due/blindspot story review, and batched AnkiConnect sync

- **Batched SQLite context lookup (`src-tauri/src/storage/vocab_contexts.rs`):** Adds `list_word_lookup_contexts_for_words(words_lower, per_word_limit)` using `ROW_NUMBER() OVER (PARTITION BY word_lower ORDER BY last_seen_at DESC, rowid DESC)` chunked at 200 words per query (keeps `storage/vocab.rs` under 800 lines).
- **Shared `<WordEncounterTimeline>` and `<AnkiSyncButton>` (`src/components/WordEncounterTimeline/`, `src/components/AnkiSyncButton.tsx`, `src/domain/wordLookupViewModel.ts`):**
  - Preserve `prevLookupSentence` in `WordLookupViewModel`.
  - Render `<WordEncounterTimeline>` in `WordPopoverContent` (only when `lookupCount > 1`, collapsed by default as `已遇 N 次 · 展开时间线` to keep `400x260` clean), `WordLookupCard`, and `VocabTab`.
  - Gate lazy-load/refresh and `<AnkiSyncButton>` on `state.llm.kind !== "streaming"` so newly generated `context_note` values are written to SQLite first. Key state by `requestId` / `${wordLower}:${lookupCount}`.
  - Extend `handoff_sentence_to_main` (`src-tauri/src/commands/window.rs`) with `dismiss_popover: Option<bool>` (default `true`; passed `false` from `SettingsWindow` so pinned popovers stay open).
- **Due and blindspot story review (`src/components/SettingsDrawer/VocabTab.tsx`, `AnkiSettingsPanel.tsx`, `VocabStoryPanel.tsx`):**
  - Add `"due"` (`待复习`) filter tab backed by the single `list_due_review_words` fetch (deriving `dueWordSet` via `useMemo`).
  - Prioritize due and high-count words via `selectStoryWords`, enrich `secondary_context_note` server-side inside `run_vocab_story_review` via `list_word_lookup_contexts_for_words` (wrapped in `wrap_untrusted_text`), and let clicking a `**word**` highlight scroll to and expand that word's `<WordEncounterTimeline>` with FSRS rating controls.
- **Scoped, batched, tag-safe AnkiConnect (`src-tauri/src/ankiconnect.rs`, `src-tauri/src/commands/review.rs`):**
  - Add `AnkiSyncScope` (`All`, `Blindspot { min_count }`, `Due`, `Words { words }`), defaulting `scope: None` to `All`. Treat AnkiConnect as sole sync source of truth (no `anki_synced_at` column).
  - Batch note lookup (`1` `findNotes` + chunked `notesInfo` for multi-word sync; single-word `findNotes` for one-click sync).
  - Format deterministic HTML back field with up to 5 HTML-escaped contexts, call batched `addTags` on updates for `"grammatical-analysis"` and `"blindspot"` (`lookup_count >= 3`, ignoring `"unsupported action"` on minimal mocks), and return partial `addNotes` failures in `AnkiSyncSummary { added, updated, skipped, failed, errors }` instead of discarding the summary.
  - Preserve loopback-only `validate_ankiconnect_url` and `reqwest::redirect::Policy::none()`.

---

## Guardrails and invariants preserved

- Every non-test `.ts`, `.tsx`, and `.rs` file stays `<= 800` lines (`UnifiedCard.tsx` exits legacy grandfathering).
- Zero new crates in `Cargo.toml` or `Cargo.lock`; `cargo test --offline` remains self-contained.
- Both `grammar_card_json_schema()` (`4,262 B`) and `alternative_parse_json_schema()` (`4,195 B`) stay non-recursive, keep `mt`/`st` separate, and stay `<= 4,500 B`.
- All new `aria-label` strings live in `UI_COPY.a11y` in `src/domain/copy.ts` (`zh-CN`).
- All untrusted text passes through `prompt_guard::wrap_untrusted_text` + `append_anti_injection_directive` at LLM boundaries.
- `ankiconnect.rs` stays loopback-only with `redirect::Policy::none()`.
- `word-popover` preserves `footerRef.current?.offsetHeight` measurement and contains zero `:focus-within` selectors.
