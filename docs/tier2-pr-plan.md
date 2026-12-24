# Tier 2 professional baseline multi-PR plan

This plan breaks the five Tier 2 baseline workstreams for `grammatical-analysis` into six small, independently verifiable PRs. Every PR delivers one bounded change with unit, live, and performance checks. Do not start implementation until the operator approves this plan.

## Overview of changes

The plan adds production-grade reliability, offline capability, and diagnostics to `grammatical-analysis` using Shape B from the approved architecture. It replaces `eprintln!` with a rotating, redacting `tracing` file logger, adds WAL-safe SQLite backup, startup `PRAGMA quick_check` auto-recovery, and redacted diagnostics export, upgrades MDict with pure-Rust LZO1X decompression, decompression-bomb bounds, English lemmatization, and fuzzing, adds provider-native JSON Schema structured outputs with `$defs` compression and surface-token fidelity verification, adds offline Apple Vision screenshot OCR with startup warm-up, and adds offline `AVSpeechSynthesizer` US/UK pronunciation with live Accessibility revocation detection and an onboarding readiness banner.

## PR landing order and dependency graph

Landing order: (`PR-T2-01`, `PR-T2-02`, `PR-T2-03` in parallel from `trunk`) -> `PR-T2-04` and `PR-T2-05` -> `PR-T2-06`.

```text
trunk
	├── PR-T2-01 (redacted tracing + WAL backup/recovery + diagnostics zip)  [operator review-gated]
	│     └── PR-T2-05 (native macos_native.m + Apple Vision OCR + Alt+S)    [operator review-gated]
	│           └── PR-T2-06 (AVSpeechSynthesizer TTS + live TCC onboarding) [operator review-gated]
	├── PR-T2-02 (MDict Read+Seek + LZO1X + bounds + morphology + fuzzing)
	└── PR-T2-03 (provider JSON Schema with $defs + rejection cache)
	      └── PR-T2-04 (surface fidelity verifier + Repair UI + 100-sent eval) [operator review-gated]
```

### File ownership per PR

Each PR edits only its listed files so parallel branches from `trunk` do not conflict.

- `PR-T2-01`: `src-tauri/Cargo.toml`, `src-tauri/src/logging.rs`, `src-tauri/src/storage/backup.rs`, `src-tauri/src/storage/mod.rs`, `src-tauri/src/diagnostics.rs`, `src-tauri/src/commands/storage.rs`, `src-tauri/src/commands/window.rs`, `src-tauri/src/retrieval/bm25/loader.rs`, `src-tauri/src/os/selection_monitor/macos/tap.rs`, `src-tauri/src/lib.rs`, `src/components/SettingsDrawer/GeneralTab.tsx`, `src/components/SettingsDrawer/__tests__/SettingsDrawer.test.ts`
- `PR-T2-02`: `src-tauri/Cargo.toml`, `src-tauri/src/dict/mdict/lzo.rs`, `src-tauri/src/dict/mdict/parser.rs`, `src-tauri/src/dict/mdict/index.rs`, `src-tauri/src/dict/mdict/mod.rs`, `src-tauri/src/dict/mdict/tests.rs`, `src-tauri/src/dict/morphology.rs`, `src-tauri/src/dict/mod.rs`, `src-tauri/src/commands/dict.rs`, `src-tauri/fuzz/Cargo.toml`, `src-tauri/fuzz/fuzz_targets/parse_mdict.rs`
- `PR-T2-03`: `src-tauri/src/llm/schema.rs`, `src-tauri/src/llm/mod.rs`, `src-tauri/src/llm/provider.rs`, `src-tauri/src/llm/openai_compat.rs`, `src-tauri/src/llm/ollama.rs`, `src-tauri/src/llm/anthropic.rs`, `src-tauri/src/commands/state.rs`, `src-tauri/src/commands/analysis.rs`
- `PR-T2-04`: `src/domain/types.ts`, `src/domain/surfaceFidelity.ts`, `src/domain/parseCard.ts`, `src/domain/__tests__/surfaceFidelity.test.ts`, `src/components/UnifiedCard/FidelityWarningBanner.tsx`, `src/components/GrammarStage.tsx`, `scripts/eval-structured-outputs.mjs`
- `PR-T2-05`: `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/src/os/macos_native.m`, `src-tauri/src/os/ocr.rs`, `src-tauri/src/os/mod.rs`, `src-tauri/src/commands/system.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`, `src/components/SettingsDrawer/GeneralTab.tsx`, `src/components/SettingsDrawer/__tests__/SettingsDrawer.test.ts`
- `PR-T2-06`: `src-tauri/src/os/macos_native.m`, `src-tauri/src/os/tts.rs`, `src-tauri/src/os/mod.rs`, `src-tauri/src/os/selection_monitor/macos/tap.rs`, `src-tauri/src/commands/system.rs`, `src-tauri/src/lib.rs`, `src/domain/tts.ts`, `src/components/OnboardingBanner.tsx`, `src/components/__tests__/OnboardingBanner.test.ts`, `src/App.tsx`, `src/components/WordPopover/WordPopover.tsx`, `src/components/SettingsDrawer/GeneralTab.tsx`, `src/components/SettingsDrawer/__tests__/SettingsDrawer.test.ts`

---

## PR-T2-01. Structured logging, WAL-safe SQLite backup/recovery, and redacted diagnostics export

**Operator review-gated.** This PR changes startup database recovery behavior and adds backup, restore, and diagnostics controls to **Settings**.

- [ ] **Depends on:** `trunk`.
- [ ] **Files:** `src-tauri/Cargo.toml`, `src-tauri/src/logging.rs`, `src-tauri/src/storage/backup.rs`, `src-tauri/src/storage/mod.rs`, `src-tauri/src/diagnostics.rs`, `src-tauri/src/commands/storage.rs`, `src-tauri/src/commands/window.rs`, `src-tauri/src/retrieval/bm25/loader.rs`, `src-tauri/src/os/selection_monitor/macos/tap.rs`, `src-tauri/src/lib.rs`, `src/components/SettingsDrawer/GeneralTab.tsx`, `src/components/SettingsDrawer/__tests__/SettingsDrawer.test.ts`.
- [ ] **One change:** Replace runtime `eprintln!` calls with a rotating, redacting `tracing` file subscriber in `~/Library/Logs/com.grammaticalanalysis.app/`, add `PRAGMA busy_timeout = 5000`, startup `PRAGMA quick_check` auto-recovery from `.bak`, bidirectional `rusqlite::backup::Backup` snapshots and live restore, and a redacted Diagnostics `.zip` exporter with an unchecked-by-default opt-in checkbox for the last failing sentence in **Settings**.
- [ ] **Visible result:** Logs rotate cleanly under `~/Library/Logs/` with zero API keys or user sentences on disk, corrupt DB headers recover automatically from `.bak`, and **Settings -> General** provides one-click backup, restore, and redacted diagnostics export.
- [ ] **Unit verification:** `pnpm check && cargo test --offline --manifest-path src-tauri/Cargo.toml logging:: storage::backup:: diagnostics::` passes all redaction, rotation, header-corruption auto-recovery, concurrent `busy_timeout = 5000`, live WAL restore, and diagnostics zip leak-scan tests.
- [ ] **Live verification:** In the PR worktree, run `.agents/skills/verify/scripts/verify-ga.sh launch`, `.agents/skills/verify/scripts/verify-ga.sh doctor`, and `.agents/skills/verify/scripts/verify-ga.sh snapshot-ui settings-window "/?view=settings" "640,680"`. Click **立即备份** and **导出诊断** in **Settings -> General**, unzip the exported bundle, and run `rg "sk-|AIza|Bearer"` against both the zip contents and `~/Library/Logs/com.grammaticalanalysis.app/`. Pass predicate: the backup `.db` passes `sqlite3 PRAGMA quick_check`, the zip contains `summary.json` and scrubbed logs with zero `last-failing-sentence.txt` and zero secret matches, and `cleanup` exits 0.
- [ ] **Perf verification:** Metric: WAL-safe online backup latency on a 5,000-row WAL DB with active reader and startup `quick_check` overhead. Probe: timed `storage::backup::tests` benchmark on 5,000 uncheckpointed WAL rows. Trunk baseline: measure `Storage::open` startup time on `trunk` first. Fail threshold: 5,000-row backup > 50 ms or `Storage::open` regression > 25 ms over `trunk`.

## PR-T2-02. MDict LZO1X decompression, bounds hardening, morphology fallback, and fuzzing

- [ ] **Depends on:** `trunk`.
- [ ] **Files:** `src-tauri/Cargo.toml`, `src-tauri/src/dict/mdict/lzo.rs`, `src-tauri/src/dict/mdict/parser.rs`, `src-tauri/src/dict/mdict/index.rs`, `src-tauri/src/dict/mdict/mod.rs`, `src-tauri/src/dict/mdict/tests.rs`, `src-tauri/src/dict/morphology.rs`, `src-tauri/src/dict/mod.rs`, `src-tauri/src/commands/dict.rs`, `src-tauri/fuzz/Cargo.toml`, `src-tauri/fuzz/fuzz_targets/parse_mdict.rs`.
- [ ] **One change:** Refactor `parse_mdict_file` onto `Read + Seek`, add pure-Rust bounds-checked LZO1X (`0x01000000`) decompression, enforce a 64 MiB and `file_len` cap on every zlib, LZO, and `record_blocks` allocation, verify non-zero Adler-32 block checksums, add visited-set `@LINK` cycle protection, integrate irregular plus ECDICT `exchange` morphology fallback in both `MdictRegistry` (`lookup_entry_with_lemmas` and `lookup_first_enabled_plain_text`) and `DictManager`, and add a `cargo-fuzz` target plus a multi-seed (v1.2 zlib, v1.2 LZO, v2.0 UTF-16, encrypted key index) 1M-iteration release fuzz test.
- [ ] **Visible result:** LZO-compressed `.mdx` dictionaries import cleanly, inflected lookups (`went`, `sanctioned`, `mice`) resolve to base headwords in MDict and offline lookup, and malformed or decompression-bomb `.mdx` files return clean errors without panics or OOMs.
- [ ] **Unit verification:** `pnpm check && cargo test --offline --manifest-path src-tauri/Cargo.toml dict::` passes all LZO, zlib bomb, Adler-32 mismatch, redirect-cycle, and morphology tests; `cargo test --offline --release --manifest-path src-tauri/Cargo.toml fuzz_parse_mdict_bytes_1m_iterations_zero_panics -- --ignored` completes 1,000,000 multi-seed iterations with 0 panics.
- [ ] **Live verification:** In the PR worktree, launch via `.agents/skills/verify/scripts/verify-ga.sh launch`, import a real zlib or LZO `.mdx` fixture in **Settings -> Dictionaries**, look up `went` and `sanctioned` in the main window word tab, and run `.agents/skills/verify/scripts/verify-ga.sh cleanup`. Pass predicate: imported entry count > 0, `went` resolves to `go` and `sanctioned` resolves to `sanction`, and `cleanup` exits 0.
- [ ] **Perf verification:** Metric: 1M-iteration multi-seed fuzz throughput and single-word MDict lookup latency. Probe: wall-clock timing of `fuzz_parse_mdict_bytes_1m_iterations_zero_panics` in `--release` and `MdictRegistry::lookup_entry` over 100 lookups. Trunk baseline: measure `MdictRegistry::lookup_entry` latency on `trunk` first. Fail threshold: 1M fuzz iterations > 5 s in `--release` or single MDict lookup p95 > 10 ms.

## PR-T2-03. Provider-native structured outputs with $defs schema and rejection cache

- [ ] **Depends on:** `trunk`.
- [ ] **Files:** `src-tauri/src/llm/schema.rs`, `src-tauri/src/llm/mod.rs`, `src-tauri/src/llm/provider.rs`, `src-tauri/src/llm/openai_compat.rs`, `src-tauri/src/llm/ollama.rs`, `src-tauri/src/llm/anthropic.rs`, `src-tauri/src/commands/state.rs`, `src-tauri/src/commands/analysis.rs`.
- [ ] **One change:** Add `StructuredOutputSpec` and `grammar_card_json_schema()` using `$defs`-shared leaf definitions (`subToken`, `gapSlot`, `connector`) to cut payload size from ~10 KB to ~3 KB, wire `response_format` (`openai_compat.rs`), `format` (`ollama.rs`), and `output_config` (`anthropic.rs`) for `RenderMode::Unified3Layer`, and cache schema-unsupported `(provider_id, model)` pairs in `AppState` after a single HTTP 400/422 fallback retry so subsequent requests skip the failed round-trip. Keep `llm/mod.rs` at or below 1080 lines.
- [ ] **Visible result:** OpenAI, Gemini, Anthropic, and Ollama requests enforce JSON Schema structured outputs automatically and fall back cleanly once on unsupported models without emitting a premature error event.
- [ ] **Unit verification:** `pnpm check && cargo test --offline --manifest-path src-tauri/Cargo.toml llm:: commands::` passes, including mock-server tests verifying `response_format`/`format`/`output_config` payloads, 400/422 fallback retry, and second-request cache hit skipping schema.
- [ ] **Live verification:** In the PR worktree, run `.agents/skills/verify/scripts/verify-ga.sh probe-stream` against a configured local Ollama or cloud provider. Pass predicate: `artifacts/verify/$GA_VERIFY_RUN_ID/llm-stream-probe.log` returns a valid `StructuredGrammarCard` JSON payload with zero parse errors.
- [ ] **Perf verification:** Metric: serialized JSON Schema byte size and token overhead per request. Probe: unit assertion on `serde_json::to_string(&grammar_card_json_schema().schema).len()`. Trunk baseline: 0 bytes (unconstrained prompt on `trunk`); first-pass unrolled baseline was 9,938 bytes. Fail threshold: serialized schema > 4,500 bytes.

## PR-T2-04. Surface-text fidelity verifier, Repair banner UI, and 100-sentence eval harness

**Operator review-gated.** This PR adds the fidelity warning banner and one-click Repair action to the grammar card UI.

- [ ] **Depends on:** `PR-T2-03`.
- [ ] **Files:** `src/domain/types.ts`, `src/domain/surfaceFidelity.ts`, `src/domain/parseCard.ts`, `src/domain/__tests__/surfaceFidelity.test.ts`, `src/components/UnifiedCard/FidelityWarningBanner.tsx`, `src/components/GrammarStage.tsx`, `scripts/eval-structured-outputs.mjs`.
- [ ] **One change:** Add `verifySurfaceFidelity` in `surfaceFidelity.ts` (reading-order linearization excluding `GapSlot` elisions, typographic quote/dash/ligature normalization, and Myers/Levenshtein token diff), attach `fidelity` inside `parseGrammarCard`, render `FidelityWarningBanner` with a one-click **修复原文** button in `GrammarStage.tsx` when `divergenceRatio > 0`, and wire `scripts/eval-structured-outputs.mjs` to import real `parseGrammarCard` and `verifySurfaceFidelity` for `--offline` plus real HTTP provider calls for `--live`.
- [ ] **Visible result:** Silent word drops, mutations, or hallucinations in any analyzed sentence trigger a clear non-blocking warning banner with a one-click **修复原文** retry button, while valid `GapSlot` elisions and smart punctuation show zero warnings.
- [ ] **Unit verification:** `pnpm check && node scripts/eval-structured-outputs.mjs --offline` passes 100% of dropped, mutated, and extra-word fault injections with 0% false positives across all 100 golden sentences and `GapSlot`/typography fixtures.
- [ ] **Live verification:** In the PR worktree, run `.agents/skills/verify/scripts/verify-ga.sh launch`, `.agents/skills/verify/scripts/verify-ga.sh snapshot-ui main-window`, and render a fixture with a dropped word to inspect `FidelityWarningBanner` and click **修复原文**; run `node scripts/eval-structured-outputs.mjs --live` when provider API keys are present. Pass predicate: banner renders cleanly without overlapping `.app-topbar`, clicking **修复原文** re-triggers analysis, live parse failure rate < 1% across tested models, and `cleanup` exits 0.
- [ ] **Perf verification:** Metric: `parseGrammarCard` + `verifySurfaceFidelity` execution time on a 34-word complex sentence. Probe: existing `src/domain/__tests__/parseCard.bench.ts` run under Vitest. Trunk baseline: measure `parseCard.bench.ts` median on `trunk` first. Fail threshold: per-card parse + fidelity check > 2 ms or > 2x `trunk` baseline.

## PR-T2-05. Native Apple Vision offline OCR bridge and configurable Alt+S hotkey

**Operator review-gated.** This PR introduces a new global shortcut (`Alt+S`), Screen Recording TCC preflight, and native macOS Objective-C FFI compilation.

- [ ] **Depends on:** `PR-T2-01`.
- [ ] **Files:** `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/src/os/macos_native.m`, `src-tauri/src/os/ocr.rs`, `src-tauri/src/os/mod.rs`, `src-tauri/src/commands/system.rs`, `src-tauri/src/commands/mod.rs`, `src-tauri/src/lib.rs`, `src/components/SettingsDrawer/GeneralTab.tsx`, `src/components/SettingsDrawer/__tests__/SettingsDrawer.test.ts`.
- [ ] **One change:** Compile `macos_native.m` into the Rust binary via `cc` in `build.rs` (linking `Vision`, `CoreGraphics`, `Foundation`, `AppKit`), expose `VNRecognizeTextRequest` (`.accurate`, `usesLanguageCorrection = true`) plus a one-shot low-priority startup warm-up to eliminate the 35-second first-call cold start, add 2-column bounding-box reading-order reconstruction and soft-hyphen rejoining, wire `/usr/sbin/screencapture -i -x` with `TempFileGuard` and `CGPreflightScreenCaptureAccess`, register `Alt+S` (matching custom shortcuts via `HotkeySpec::parse`), and hydrate `ocr_hotkey` in `GeneralTab.tsx`.
- [ ] **Visible result:** Pressing `⌥S` (or a custom shortcut in **Settings -> General**) captures any screen region offline, recognizes single-column, dark-mode, and 2-column text into the main analysis window, cleans up temp files on Escape, and guides the user if Screen Recording permission is missing.
- [ ] **Unit verification:** `pnpm check && cargo test --offline --manifest-path src-tauri/Cargo.toml os::ocr::` passes 2-column reading-order and de-hyphenation tests; `cargo test --offline --manifest-path src-tauri/Cargo.toml benchmark_20_real_vision_ocr_screenshots_meets_cer_and_latency -- --ignored` passes 20 rendered light/dark/2-column screenshots with `CER <= 2%` and `p95 < 1500 ms`.
- [ ] **Live verification:** In the PR worktree, run `.agents/skills/verify/scripts/verify-ga.sh launch`, `.agents/skills/verify/scripts/verify-ga.sh doctor`, and `.agents/skills/verify/scripts/verify-ga.sh snapshot-ui settings-window "/?view=settings" "640,680"`. In a live macOS GUI session with Screen Recording granted, press `⌥S`, cancel once with Escape (verify zero leftover `/tmp/ga-ocr-*.png`), then capture a scanned PDF paragraph and a dark-mode slide. Pass predicate: recognized text populates the main window input accurately, zero temp files remain, and `cleanup` exits 0.
- [ ] **Perf verification:** Metric: warm Apple Vision `.accurate` OCR p95 latency and CER across 20 screenshots, plus idle RSS after startup warm-up. Probe: `benchmark_20_real_vision_ocr_screenshots_meets_cer_and_latency` plus `verify-ga.sh doctor` RSS reading. Trunk baseline: measure `doctor` idle RSS on `trunk` first. Fail threshold: warm OCR p95 >= 1,500 ms, average CER > 2%, or idle RSS > 200 MB.

## PR-T2-06. Offline AVSpeechSynthesizer TTS and live permission onboarding banner

**Operator review-gated.** This PR replaces browser Web Speech with native macOS `AVSpeechSynthesizer` and adds a live readiness checklist banner to the main window.

- [ ] **Depends on:** `PR-T2-05`.
- [ ] **Files:** `src-tauri/src/os/macos_native.m`, `src-tauri/src/os/tts.rs`, `src-tauri/src/os/mod.rs`, `src-tauri/src/os/selection_monitor/macos/tap.rs`, `src-tauri/src/commands/system.rs`, `src-tauri/src/lib.rs`, `src/domain/tts.ts`, `src/components/OnboardingBanner.tsx`, `src/components/__tests__/OnboardingBanner.test.ts`, `src/App.tsx`, `src/components/WordPopover/WordPopover.tsx`, `src/components/SettingsDrawer/GeneralTab.tsx`, `src/components/SettingsDrawer/__tests__/SettingsDrawer.test.ts`.
- [ ] **One change:** Add retained singleton `AVSpeechSynthesizer` US (`en-US`) and UK (`en-GB`) offline playback with immediate stop-on-retrigger in `macos_native.m` and `tts.rs`, wire `speakOffline` into `App.tsx`, `WordPopover.tsx`, and **Settings -> General** (US default, UK toggle), add a 2-second `AXIsProcessTrusted` revocation watcher in `tap.rs` that emits `permissions://accessibility-changed` and signals `CGEventTap` re-attach on live re-grant, fix `has_ready_provider` to recognize env-var and keyless local providers, and render `OnboardingBanner` showing live Accessibility, Screen Recording, Provider, and Dictionary readiness with Vitest coverage.
- [ ] **Visible result:** Clicking speak in the main window or word popover plays instant offline US/UK audio without stacking utterances, and revoking Accessibility surfaces an actionable setup banner within 5 seconds and clears automatically when re-granted.
- [ ] **Unit verification:** `pnpm check && cargo test --offline --manifest-path src-tauri/Cargo.toml os::tts::` passes all `OnboardingBanner` Vitest tests (missing permissions, live revocation un-dismiss, all-ready auto-hide) and native `AVSpeechSynthesizer` rapid re-trigger, accent switch, and stop tests.
- [ ] **Live verification:** In the PR worktree, run `.agents/skills/verify/scripts/verify-ga.sh launch`, `.agents/skills/verify/scripts/verify-ga.sh doctor`, and `.agents/skills/verify/scripts/verify-ga.sh snapshot-ui main-window`. In a macOS GUI session, click speak in US and UK modes rapidly, then run `tccutil reset Accessibility com.grammatical-analysis.app` while the app is open, wait <= 5 seconds, and re-grant Accessibility in System Settings. Pass predicate: audio switches cleanly without overlapping, the onboarding banner appears within 5 seconds of revocation, clears after re-grant, and `cleanup` exits 0.
- [ ] **Perf verification:** Metric: `speak_text` IPC dispatch latency and background TCC watcher CPU impact. Probe: timed `os::tts::tests` rapid re-trigger test and `verify-ga.sh doctor` CPU/RSS check. Trunk baseline: measure `doctor` idle CPU/RSS on `trunk` first. Fail threshold: `speak_text` call > 20 ms or idle CPU delta > 1%.

---

## Unproven items and open operator calls

The following items cannot be settled by offline tests or throwaway prototypes and stay unproven until live runs during PR verification.

- **Live multi-model structured-output failure rate (`PR-T2-04`):** Measuring `< 1%` parse failure across 100 sentences on OpenAI, Anthropic, Gemini, and a local 14B model requires live API keys and network access outside the offline sandbox.
- **`cargo-fuzz` libFuzzer execution (`PR-T2-02`):** `cargo-fuzz` is not installed in this environment, so only the deterministic 1M-iteration multi-seed Rust fuzz harness runs locally until `cargo-fuzz` is installed on a nightly toolchain.
- **Interactive macOS GUI flows (`PR-T2-05`, `PR-T2-06`):** Real `/usr/sbin/screencapture -i` crosshair selection, real scanned PDF/Kindle captures, audible `AVSpeechSynthesizer` quality check, and live `tccutil reset Accessibility` revocation/re-grant recovery require a live macOS desktop session.
