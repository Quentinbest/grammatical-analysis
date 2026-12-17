# Agent instructions

Run `pnpm check` and `cargo test --offline --manifest-path src-tauri/Cargo.toml` before committing.

## Rules and enforcement

| Rule | Enforced by |
| --- | --- |
| Keep `version` identical across `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, and `src-tauri/Cargo.lock` | `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Keep `index.html` and `src/styles/tokens.css` synced with `DEFAULT_THEME` and `solidBackground` in `CARD_THEMES` (`src/domain/themes.ts`), and keep `main` and `settings` in `src-tauri/tauri.conf.json` configured with `transparent: true`, no `backgroundColor`, and `windowEffects.effects` containing `"popover"` | `checkThemeAndTokenParity` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Keep `.sent-wrap` `z-index` strictly below sticky `.app-topbar` and preserve chrome stacking order | `checkZIndexLayering` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Pair every CSS rule using `var(--btn-active-bg)` with `color: var(--btn-active-fg)` across all `src/**/*.css` files | `checkActiveButtonContrastPairing` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Keep `MAIN_WINDOW_SIZE_PRESETS` (`single`, `dual`, `max`) in `src/domain/windowAppearance.ts` synced with `MainWindowSizePreset::logical_size` in `src-tauri/src/os/floating_window.rs` and `main.width`/`main.height` in `src-tauri/tauri.conf.json` | `checkMainWindowSizePresetParity` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Keep non-test `src/**/*.{ts,tsx}` and `src-tauri/src/**/*.rs` files at `<= 800` lines (and never grow grandfathered legacy files past their recorded ceilings) | `checkModuleLineLimits` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Sync `get_selected_provider_id` in secondary windows (`WordPopover.tsx`, `SettingsWindow.tsx`), use module-level monotonic request IDs (never `useRef(0)`) in `useWordLookup.ts`/`useWordFollowup.ts`, and never cancel follow-up/escalation streams with global prefixes in `src-tauri/src/commands/word.rs` | `checkCrossWindowAndCancellationInvariants` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Guard `.unmaximize()` with `#[cfg(not(target_os = "macos"))]` in any Rust file that also calls `.set_size(...)` | `checkMacOsUnmaximizeGuard` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Keep `box-sizing: border-box` on `.selection-pill-root`, drive `selection-pill` hover via `.is-hovered` + `selection-pill://pointer` (never `:hover`/`:focus-visible` or `keydown` listeners) with `.blur()` reset, avoid `.wp-meta-disclosure:focus-within` in `WordPopover.css`, and measure `footerRef.current?.offsetHeight` instead of hardcoding `.wp-footer` height in `WordPopover.tsx` | `checkNonActivatingWindowInvariants` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Reject non-null invalid optional fields in Rust word-context/escalation JSON before persisting to L2 cache | `extract_note_and_lemma_rejects_invalid_optional_field_types` and `word_escalation_rejects_invalid_optional_fields_and_preserves_l2_cache` in `src-tauri/src/commands/word.rs` (`cargo test` and `.github/workflows/ci.yml`) |
| Run TypeScript typechecking, Vite build, and Vitest together on every change | `pnpm check` and `.github/workflows/ci.yml` |
| Omit `max_tokens` and `num_predict` by default on OpenAI-compatible and Ollama requests; use `8192` on Anthropic | `default_request_omits_token_cap_for_openai_and_ollama_and_uses_8192_for_anthropic` in `src-tauri/src/llm/mod.rs` |
| Treat JSON `null` as omitted on optional `StructuredGrammarCard` fields while rejecting non-null invalid types | `src/domain/__tests__/parseCard.test.ts` (`pnpm check` and `.github/workflows/ci.yml`) |
| Never leak API keys or unsaved secret drafts across distinct provider `apiKeyRef` values | `commands::tests::resolve_api_key_does_not_leak_openai_env_to_custom_provider` in `src-tauri/src/commands.rs` and `src/components/SettingsDrawer/__tests__/SettingsDrawer.test.ts` |
| Keep local SQLite persistence, BM25 retrieval, and SSE/NDJSON parsers green on every PR | `cargo test --manifest-path src-tauri/Cargo.toml` in `.github/workflows/ci.yml` |
