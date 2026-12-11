# Agent instructions

Run `pnpm check` and `cargo test --offline --manifest-path src-tauri/Cargo.toml` before committing.

## Rules and enforcement

| Rule | Enforced by |
| --- | --- |
| Keep `version` identical across `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, and `src-tauri/Cargo.lock` | `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Keep `index.html` and `src/styles/tokens.css` synced with `DEFAULT_THEME` and `solidBackground` in `CARD_THEMES` (`src/domain/themes.ts`), and keep `main` and `settings` in `src-tauri/tauri.conf.json` configured with `transparent: true`, no `backgroundColor`, and `windowEffects.effects` containing `"underWindowBackground"` | `checkThemeAndTokenParity` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Keep `.sent-wrap` `z-index` strictly below sticky `.app-topbar` and preserve chrome stacking order | `checkZIndexLayering` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Pair every CSS rule using `var(--btn-active-bg)` with `color: var(--btn-active-fg)` | `checkActiveButtonContrastPairing` in `scripts/check-repo.mjs` (`pnpm check` and `.github/workflows/ci.yml`) |
| Run TypeScript typechecking, Vite build, and Vitest together on every change | `pnpm check` and `.github/workflows/ci.yml` |
| Omit `max_tokens` and `num_predict` by default on OpenAI-compatible and Ollama requests; use `8192` on Anthropic | `default_request_omits_token_cap_for_openai_and_ollama_and_uses_8192_for_anthropic` in `src-tauri/src/llm/mod.rs` |
| Treat JSON `null` as omitted on optional `StructuredGrammarCard` fields while rejecting non-null invalid types | `src/domain/__tests__/parseCard.test.ts` (`pnpm check` and `.github/workflows/ci.yml`) |
| Never leak API keys or unsaved secret drafts across distinct provider `apiKeyRef` values | `commands::tests::resolve_api_key_does_not_leak_openai_env_to_custom_provider` in `src-tauri/src/commands.rs` and `src/components/SettingsDrawer/__tests__/SettingsDrawer.test.ts` |
| Keep local SQLite persistence, BM25 retrieval, and SSE/NDJSON parsers green on every PR | `cargo test --manifest-path src-tauri/Cargo.toml` in `.github/workflows/ci.yml` |
