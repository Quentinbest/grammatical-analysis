import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const errors = [];

function readText(relPath) {
  return fs.readFileSync(path.join(root, relPath), "utf8");
}

function walkFiles(relDir, predicate, out = []) {
  const absDir = path.join(root, relDir);
  if (!fs.existsSync(absDir)) {
    return out;
  }
  for (const entry of fs.readdirSync(absDir, { withFileTypes: true })) {
    const relPath = path.posix.join(relDir, entry.name);
    if (entry.isDirectory()) {
      if (["node_modules", "target", "dist", "__tests__"].includes(entry.name)) {
        continue;
      }
      walkFiles(relPath, predicate, out);
    } else if (predicate(relPath)) {
      out.push(relPath);
    }
  }
  return out;
}

function checkVersionParity() {
  const pkg = JSON.parse(readText("package.json"));
  const tauriConf = JSON.parse(readText("src-tauri/tauri.conf.json"));
  const cargoToml = readText("src-tauri/Cargo.toml");
  const cargoLock = readText("src-tauri/Cargo.lock");
  const cargoMatch = /^version\s*=\s*"([^"]+)"/m.exec(cargoToml);
  const cargoLockMatch =
    /\[\[package\]\]\r?\nname\s*=\s*"grammatical-analysis"\r?\nversion\s*=\s*"([^"]+)"/m.exec(
      cargoLock,
    );

  const versions = {
    "package.json": pkg.version,
    "src-tauri/tauri.conf.json": tauriConf.version,
    "src-tauri/Cargo.toml": cargoMatch?.[1] ?? "<missing>",
    "src-tauri/Cargo.lock": cargoLockMatch?.[1] ?? "<missing>",
  };

  const unique = new Set(Object.values(versions));
  if (unique.size !== 1) {
    const details = Object.entries(versions)
      .map(([file, ver]) => `${file}=${ver}`)
      .join(", ");
    errors.push(
      `Version mismatch across release manifests (${details}). Update package.json, src-tauri/tauri.conf.json, and src-tauri/Cargo.toml together, then run cargo check --offline --manifest-path src-tauri/Cargo.toml to sync src-tauri/Cargo.lock.`,
    );
  }
}

function checkThemeAndTokenParity() {
  const themesSrc = readText("src/domain/themes.ts");
  const defaultThemeMatch = /export const DEFAULT_THEME\s*:\s*CardTheme\s*=\s*"([^"]+)"/.exec(themesSrc);
  const defaultTheme = defaultThemeMatch?.[1];
  if (!defaultTheme) {
    errors.push("Could not parse DEFAULT_THEME from src/domain/themes.ts.");
    return;
  }

  const themeEntries = [];
  const entryRegex = /\{\s*id:\s*"([^"]+)"[\s\S]*?solidBackground:\s*"([^"]+)"[\s\S]*?\}/g;
  for (const match of themesSrc.matchAll(entryRegex)) {
    themeEntries.push({ id: match[1], solidBackground: match[2] });
  }
  if (themeEntries.length === 0) {
    errors.push("Could not parse CARD_THEMES entries from src/domain/themes.ts.");
    return;
  }

  const defaultDef = themeEntries.find((entry) => entry.id === defaultTheme);
  if (!defaultDef) {
    errors.push(`DEFAULT_THEME "${defaultTheme}" is not listed in CARD_THEMES in src/domain/themes.ts.`);
    return;
  }

  const indexHtml = readText("index.html");
  const htmlThemeMatch = /<html[^>]*data-card-theme="([^"]+)"/.exec(indexHtml);
  if (htmlThemeMatch?.[1] !== defaultTheme) {
    errors.push(
      `index.html data-card-theme="${htmlThemeMatch?.[1] ?? "<missing>"}" does not match DEFAULT_THEME="${defaultTheme}" in src/domain/themes.ts.`,
    );
  }

  const tauriConf = JSON.parse(readText("src-tauri/tauri.conf.json"));
  for (const label of ["main", "settings", "flashcard-review"]) {
    const win = tauriConf.app?.windows?.find((entry) => entry.label === label);
    if (!win) {
      errors.push(`src-tauri/tauri.conf.json is missing the "${label}" window definition.`);
      continue;
    }
    if (win.transparent !== true) {
      errors.push(
        `src-tauri/tauri.conf.json "${label}" window must set "transparent": true for frosted glass chrome.`,
      );
    }
    if (win.backgroundColor !== undefined) {
      errors.push(
        `src-tauri/tauri.conf.json "${label}" window must omit "backgroundColor" (found "${win.backgroundColor}") so native popover vibrancy is not painted over.`,
      );
    }
    const effects = win.windowEffects?.effects;
    if (!Array.isArray(effects) || !effects.includes("popover")) {
      errors.push(
        `src-tauri/tauri.conf.json "${label}" window must include "popover" in windowEffects.effects.`,
      );
    }
  }

  const opaqueConfPath = path.join(root, "src-tauri/tauri.opaque.conf.json");
  if (fs.existsSync(opaqueConfPath)) {
    const opaqueConf = JSON.parse(readText("src-tauri/tauri.opaque.conf.json"));
    if (opaqueConf.app?.macOSPrivateApi !== false) {
      errors.push("src-tauri/tauri.opaque.conf.json must set app.macOSPrivateApi to false.");
    }
    const opaqueWindows = opaqueConf.app?.windows ?? [];
    for (const label of ["main", "selection-pill", "word-popover", "settings", "flashcard-review"]) {
      const win = opaqueWindows.find((entry) => entry.label === label);
      if (!win) {
        errors.push(`src-tauri/tauri.opaque.conf.json is missing the "${label}" window definition.`);
        continue;
      }
      if (win.transparent !== false) {
        errors.push(`src-tauri/tauri.opaque.conf.json "${label}" window must set "transparent": false.`);
      }
      if (win.windowEffects !== undefined) {
        errors.push(`src-tauri/tauri.opaque.conf.json "${label}" window must omit windowEffects.`);
      }
      if (
        (label === "main" || label === "settings" || label === "flashcard-review") &&
        win.backgroundColor !== defaultDef.solidBackground
      ) {
        errors.push(
          `src-tauri/tauri.opaque.conf.json "${label}" backgroundColor="${win.backgroundColor ?? "<missing>"}" does not match DEFAULT_THEME solidBackground="${defaultDef.solidBackground}".`,
        );
      }
    }
  }

  const tokensCss = readText("src/styles/tokens.css");
  const allCssFiles = walkFiles("src", (p) => p.endsWith(".css"));
  const allTsxFiles = walkFiles("src", (p) => p.endsWith(".tsx"));
  const cssCorpus = [
    ...allCssFiles.map((relPath) => readText(relPath)),
    ...allTsxFiles.map((relPath) => readText(relPath)),
  ].join("\n");
  const usedVars = new Set([...cssCorpus.matchAll(/var\((--[a-z0-9-]+)\)/g)].map((m) => m[1]));

  const sharedVars = new Set(["--font-ui", "--font-sent", "--font-mono"]);

  for (const theme of themeEntries) {
    const marker = `[data-card-theme="${theme.id}"]`;
    const start = tokensCss.indexOf(marker);
    if (start === -1) {
      errors.push(`Theme "${theme.id}" from src/domain/themes.ts has no ${marker} block in src/styles/tokens.css.`);
      continue;
    }
    const openBrace = tokensCss.indexOf("{", start);
    const closeBrace = tokensCss.indexOf("}", openBrace);
    const block = tokensCss.slice(openBrace + 1, closeBrace);
    const frameBgMatch = /--frame-bg\s*:\s*([^;]+);/.exec(block);
    const frameBg = frameBgMatch?.[1]?.trim();
    if (frameBg !== theme.solidBackground) {
      errors.push(
        `Theme "${theme.id}" --frame-bg="${frameBg ?? "<missing>"}" in src/styles/tokens.css does not match solidBackground="${theme.solidBackground}" in src/domain/themes.ts.`,
      );
    }

    const defs = new Set([...block.matchAll(/(--[a-z0-9-]+)\s*:/g)].map((m) => m[1]));
    const missing = [...usedVars].filter(
      (v) => !defs.has(v) && !(theme.id !== defaultTheme && sharedVars.has(v)),
    );
    if (missing.length > 0) {
      errors.push(
        `Theme "${theme.id}" in src/styles/tokens.css is missing referenced CSS variables: ${missing.join(", ")}.`,
      );
    }
  }
}

function readSelectorZIndex(css, selector, fileLabel) {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const ruleRegex = new RegExp(`(?:^|\\n)\\s*${escaped}\\s*\\{([^}]*)\\}`, "m");
  const match = ruleRegex.exec(css);
  if (!match) {
    errors.push(`Missing CSS rule "${selector}" in ${fileLabel} for z-index layering check.`);
    return null;
  }
  const zMatch = /z-index\s*:\s*(\d+)\s*;/.exec(match[1]);
  if (!zMatch) {
    errors.push(`Missing integer z-index on "${selector}" in ${fileLabel}.`);
    return null;
  }
  return Number(zMatch[1]);
}

function checkZIndexLayering() {
  const tokensCss = readText("src/styles/tokens.css");
  const drawerCss = readText("src/components/SettingsDrawer/SettingsDrawer.css");

  const sentWrapZ = readSelectorZIndex(tokensCss, ".sent-wrap", "src/styles/tokens.css");
  const topbarZ = readSelectorZIndex(
    drawerCss,
    ".app-topbar",
    "src/components/SettingsDrawer/SettingsDrawer.css",
  );
  const footerZ = readSelectorZIndex(
    drawerCss,
    ".app-footer-bar",
    "src/components/SettingsDrawer/SettingsDrawer.css",
  );
  const drawerZ = readSelectorZIndex(
    drawerCss,
    ".drawer-backdrop",
    "src/components/SettingsDrawer/SettingsDrawer.css",
  );
  const modelPopZ = readSelectorZIndex(
    drawerCss,
    ".model-picker-popover",
    "src/components/SettingsDrawer/SettingsDrawer.css",
  );
  const themePopZ = readSelectorZIndex(
    drawerCss,
    ".theme-picker-popover",
    "src/components/SettingsDrawer/SettingsDrawer.css",
  );

  if (sentWrapZ !== null && topbarZ !== null && !(sentWrapZ > 0 && sentWrapZ < topbarZ)) {
    errors.push(
      `z-index collision: .sent-wrap (${sentWrapZ} in src/styles/tokens.css) must be > 0 and strictly < .app-topbar (${topbarZ} in src/components/SettingsDrawer/SettingsDrawer.css) so scrolled sentences never paint over the sticky input bar.`,
    );
  }
  if (topbarZ !== null && footerZ !== null && !(topbarZ < footerZ)) {
    errors.push(
      `z-index order: .app-topbar (${topbarZ}) must be strictly < .app-footer-bar (${footerZ}) in src/components/SettingsDrawer/SettingsDrawer.css.`,
    );
  }
  if (footerZ !== null && drawerZ !== null && !(footerZ < drawerZ)) {
    errors.push(
      `z-index order: .app-footer-bar (${footerZ}) must be strictly < .drawer-backdrop (${drawerZ}) in src/components/SettingsDrawer/SettingsDrawer.css.`,
    );
  }
  if (footerZ !== null && modelPopZ !== null && !(footerZ < modelPopZ)) {
    errors.push(
      `z-index order: .app-footer-bar (${footerZ}) must be strictly < .model-picker-popover (${modelPopZ}) in src/components/SettingsDrawer/SettingsDrawer.css.`,
    );
  }
  if (footerZ !== null && themePopZ !== null && !(footerZ < themePopZ)) {
    errors.push(
      `z-index order: .app-footer-bar (${footerZ}) must be strictly < .theme-picker-popover (${themePopZ}) in src/components/SettingsDrawer/SettingsDrawer.css.`,
    );
  }
}

function checkActiveButtonContrastPairing() {
  const cssFiles = walkFiles("src", (p) => p.endsWith(".css"));
  const ruleBlockRegex = /([^{}]+)\{([^{}]+)\}/g;

  for (const relPath of cssFiles) {
    const css = readText(relPath);
    for (const match of css.matchAll(ruleBlockRegex)) {
      const selector = match[1].trim();
      const body = match[2];
      if (!/background(?:-color)?\s*:\s*var\(--btn-active-bg\)/.test(body)) {
        continue;
      }
      if (!/(?:^|[;\s])color\s*:\s*var\(--btn-active-fg\)/.test(body)) {
        errors.push(
          `Active background contrast bug: "${selector}" in ${relPath} sets var(--btn-active-bg) without setting color: var(--btn-active-fg), which makes text invisible on light themes.`,
        );
      }
    }
  }
}

function checkMainWindowSizePresetParity() {
  const tsSrc = readText("src/domain/windowAppearance.ts");
  const rustSrc = readText("src-tauri/src/os/floating_window.rs");
  const tauriConf = JSON.parse(readText("src-tauri/tauri.conf.json"));

  const tsPresets = {};
  for (const match of tsSrc.matchAll(
    /id:\s*"(single|dual|max)"[\s\S]*?width:\s*(\d+)[\s\S]*?height:\s*(\d+)/g,
  )) {
    tsPresets[match[1]] = { width: Number(match[2]), height: Number(match[3]) };
  }

  const rustPresets = {};
  for (const [id, variant] of [
    ["single", "Single"],
    ["dual", "Dual"],
    ["max", "Max"],
  ]) {
    const m = new RegExp(
      `Self::${variant}\\s*=>\\s*\\(\\s*([\\d.]+)\\s*,\\s*([\\d.]+)\\s*\\)`,
    ).exec(rustSrc);
    if (m) {
      rustPresets[id] = { width: Number(m[1]), height: Number(m[2]) };
    }
  }

  for (const id of ["single", "dual", "max"]) {
    const tsVal = tsPresets[id];
    const rustVal = rustPresets[id];
    if (!tsVal || !rustVal) {
      errors.push(
        `MainWindowSizePreset "${id}" missing in src/domain/windowAppearance.ts or src-tauri/src/os/floating_window.rs.`,
      );
      continue;
    }
    if (tsVal.width !== rustVal.width || tsVal.height !== rustVal.height) {
      errors.push(
        `MainWindowSizePreset "${id}" mismatch: src/domain/windowAppearance.ts has ${tsVal.width}x${tsVal.height} while src-tauri/src/os/floating_window.rs has ${rustVal.width}x${rustVal.height}. Keep both tables identical.`,
      );
    }
  }

  const mainWin = tauriConf.app?.windows?.find((w) => w.label === "main");
  if (mainWin && tsPresets.single) {
    if (mainWin.width !== tsPresets.single.width || mainWin.height !== tsPresets.single.height) {
      errors.push(
        `src-tauri/tauri.conf.json main window size (${mainWin.width}x${mainWin.height}) does not match default "single" preset (${tsPresets.single.width}x${tsPresets.single.height}) in src/domain/windowAppearance.ts.`,
      );
    }
  }
}

function checkModuleLineLimits() {
  const MAX_LINES = 800;
  const GRANDFATHERED_CEILINGS = {
    "src-tauri/src/word_lookup.rs": 1162,
    "src/components/SettingsDrawer/SettingsDrawer.tsx": 1114,
    "src-tauri/src/llm/mod.rs": 1080,
    "src-tauri/src/commands/word.rs": 838,
  };

  const files = [
    ...walkFiles("src", (p) => /\.(ts|tsx)$/.test(p)),
    ...walkFiles("src-tauri/src", (p) => p.endsWith(".rs")),
  ];

  for (const relPath of files) {
    const lineCount = readText(relPath).split("\n").length;
    const limit = GRANDFATHERED_CEILINGS[relPath] ?? MAX_LINES;
    if (lineCount > limit) {
      errors.push(
        `File size ceiling exceeded: ${relPath} has ${lineCount} lines (limit ${limit}). Split by domain (e.g. src-tauri/src/commands/*.rs or src/hooks/*.ts) instead of growing a monolith.`,
      );
    }
  }
}

function checkCrossWindowAndCancellationInvariants() {
  for (const relPath of [
    "src/components/WordPopover/WordPopover.tsx",
    "src/components/SettingsWindow/SettingsWindow.tsx",
  ]) {
    const src = readText(relPath);
    if (!src.includes("get_selected_provider_id")) {
      errors.push(
        `Secondary window provider drift: ${relPath} must hydrate selected_provider_id via invoke("get_selected_provider_id") instead of falling back to providers[0] or null.`,
      );
    }
  }

  for (const relPath of [
    "src/hooks/useWordFollowup.ts",
    "src/hooks/useWordLookup.ts",
    "src/hooks/useAlternativeParse.ts",
  ]) {
    const src = readText(relPath);
    if (/(?:counter|req(?:uest)?(?:Counter|Seq))Ref\s*=\s*useRef\s*\(\s*0\s*\)/i.test(src)) {
      errors.push(
        `RequestId remount collision: ${relPath} uses per-instance useRef(0), which collides with Rust PreCancelled tombstones on key={state.requestId} remounts. Use a module-level monotonic counter instead.`,
      );
    }
  }

  const wordCmdSrc = readText("src-tauri/src/commands/word.rs");
  const followupScopedCall = wordCmdSrc.match(/(?<!fn\s)followup_cancellation_prefix\(/g) ?? [];
  const escalationScopedCall = wordCmdSrc.match(/(?<!fn\s)escalation_cancellation_prefix\(/g) ?? [];
  if (
    /cancel_word_in_flight_prefix\(\s*WORD_FOLLOWUP_REQUEST_PREFIX\s*\)/.test(wordCmdSrc) ||
    followupScopedCall.length === 0
  ) {
    errors.push(
      `Cross-window cancellation bug: src-tauri/src/commands/word.rs must scope follow-up cancellation via followup_cancellation_prefix(...) instead of cancelling shared WORD_FOLLOWUP_REQUEST_PREFIX.`,
    );
  }
  if (
    /cancel_word_in_flight_prefix\(\s*WORD_ESCALATION_REQUEST_PREFIX\s*\)/.test(wordCmdSrc) ||
    escalationScopedCall.length === 0
  ) {
    errors.push(
      `Cross-window cancellation bug: src-tauri/src/commands/word.rs must scope escalation cancellation via escalation_cancellation_prefix(...) instead of cancelling shared WORD_ESCALATION_REQUEST_PREFIX.`,
    );
  }
}

function checkMacOsUnmaximizeGuard() {
  const rsFiles = walkFiles("src-tauri/src", (p) => p.endsWith(".rs"));
  for (const relPath of rsFiles) {
    const src = readText(relPath);
    if (!src.includes(".unmaximize()") || !src.includes(".set_size(")) {
      continue;
    }
    const lines = src.split("\n");
    for (let i = 0; i < lines.length; i += 1) {
      if (!lines[i].includes(".unmaximize()")) {
        continue;
      }
      const prevWindow = lines.slice(Math.max(0, i - 3), i).join("\n");
      if (!prevWindow.includes('#[cfg(not(target_os = "macos"))]')) {
        errors.push(
          `macOS NSWindow::zoom race: ${relPath}:${i + 1} calls .unmaximize() in a file that also calls .set_size() without #[cfg(not(target_os = "macos"))]. On macOS, async unmaximize() re-maximizes the window after synchronous set_size().`,
        );
      }
    }
  }
}

function checkNonActivatingWindowInvariants() {
  const tokensCss = readText("src/styles/tokens.css");
  const pillRootBlock = tokensCss.match(/\.selection-pill-root[^{]*\{[^}]*\}/g)?.join("\n") ?? "";
  if (!pillRootBlock.includes("box-sizing: border-box")) {
    errors.push(
      `Missing border-box reset: .selection-pill-root in src/styles/tokens.css must set box-sizing: border-box so prototypes using global border-box do not inflate capsule height from 34px to 42px.`,
    );
  }
  if (/\.selection-pill-action[^{]*:(?:hover|focus-visible)/.test(tokensCss)) {
    errors.push(
      `Non-activating hover bug: src/styles/tokens.css must not drive .selection-pill-action expansion via :hover or :focus-visible. macOS suppresses NSMouseMoved on focus: false WKWebView windows and latches hover across hide()/show(). Use .is-hovered driven by SelectionPill.tsx and selection-pill://pointer.`,
    );
  }

  const pillTsx = readText("src/components/SelectionPill/SelectionPill.tsx");
  if (!pillTsx.includes("selection-pill://pointer") || !pillTsx.includes(".blur()")) {
    errors.push(
      `Non-activating hover/reset missing: src/components/SelectionPill/SelectionPill.tsx must subscribe to selection-pill://pointer and blur document.activeElement on reset.`,
    );
  }
  if (/addEventListener\(\s*["']keydown["']/.test(pillTsx)) {
    errors.push(
      `Dead keyboard listener: src/components/SelectionPill/SelectionPill.tsx runs inside a focus: false window where window keydown listeners do not fire. Handle global Escape in src-tauri/src/os/selection_monitor/macos/tap.rs.`,
    );
  }

  const popoverCss = readText("src/components/WordPopover/WordPopover.css");
  if (/\.wp-meta-disclosure:focus-within/.test(popoverCss)) {
    errors.push(
      `Sticky disclosure bug: src/components/WordPopover/WordPopover.css must not use .wp-meta-disclosure:focus-within, which keeps the popover forced open after click-to-close. Use .is-open toggled state.`,
    );
  }

  const popoverTsx = readText("src/components/WordPopover/WordPopover.tsx");
  if (!popoverTsx.includes("footerRef.current?.offsetHeight")) {
    errors.push(
      `Hardcoded footer height: src/components/WordPopover/WordPopover.tsx must measure footerRef.current?.offsetHeight (with fallback for jsdom) instead of hardcoding a magic pixel height that drifts from .wp-footer CSS.`,
    );
  }
}

function checkTier1SecurityAndReleaseInvariants() {
  const cargoToml = readText("src-tauri/Cargo.toml");
  const libRs = readText("src-tauri/src/lib.rs");
  if (/\btauri-plugin-sql\b/.test(cargoToml) || /\btauri_plugin_sql\b/.test(libRs)) {
    errors.push(
      `Unused SQL plugin exposure: remove tauri-plugin-sql from src-tauri/Cargo.toml and src-tauri/src/lib.rs. Use Storage (rusqlite) in src-tauri/src/storage/mod.rs instead.`,
    );
  }

  for (const capFile of walkFiles("src-tauri/capabilities", (p) => p.endsWith(".json"))) {
    const capText = readText(capFile);
    if (/["']sql:[^"']*["']/.test(capText)) {
      errors.push(
        `Least-privilege violation: ${capFile} grants a sql:* WebView capability. Remove it and route persistence through Rust commands in src-tauri/src/commands/storage.rs.`,
      );
    }
  }

  for (const sqlFile of walkFiles("src-tauri/migrations", (p) => p.endsWith(".sql"))) {
    const sqlText = readText(sqlFile);
    if (/CREATE\s+TABLE(?:\s+IF\s+NOT\s+EXISTS)?\s+api_keys\b/i.test(sqlText)) {
      errors.push(
        `Plaintext secret table regression: ${sqlFile} creates legacy api_keys table. Store secrets via SecretStore in src-tauri/src/storage/secrets.rs instead.`,
      );
    }
  }

  const tauriConf = JSON.parse(readText("src-tauri/tauri.conf.json"));
  const updaterConf = tauriConf.plugins?.updater ?? {};
  const createUpdaterArtifacts = Boolean(tauriConf.bundle?.createUpdaterArtifacts);
  const pubkey = typeof updaterConf.pubkey === "string" ? updaterConf.pubkey.trim() : "";
  if (Object.prototype.hasOwnProperty.call(updaterConf, "pubkey") && pubkey.length === 0) {
    errors.push(
      `Updater build failure: src-tauri/tauri.conf.json sets an empty plugins.updater.pubkey, which breaks tauri build. Omit pubkey in base config and inject it via --config in .github/workflows/release.yml when signing secrets are present.`,
    );
  }
  if (createUpdaterArtifacts && pubkey.length === 0) {
    errors.push(
      `Updater config mismatch: src-tauri/tauri.conf.json sets bundle.createUpdaterArtifacts=true without a non-empty plugins.updater.pubkey. Keep createUpdaterArtifacts=false in base config and enable it via release.yml override.`,
    );
  }
  const endpoints = Array.isArray(updaterConf.endpoints) ? updaterConf.endpoints : [];
  if (endpoints.some((u) => typeof u === "string" && u.includes("/OWNER/"))) {
    errors.push(
      `Placeholder updater endpoint: replace /OWNER/ in src-tauri/tauri.conf.json plugins.updater.endpoints with the real repository owner.`,
    );
  }
  if (pubkey.length === 0 && /\.plugin\(\s*tauri_plugin_updater::Builder::new\(\)\.build\(\)\s*\)/.test(libRs)) {
    const setupIdx = libRs.indexOf(".setup(");
    const pluginIdx = libRs.indexOf("tauri_plugin_updater::Builder::new().build()");
    if (setupIdx === -1 || pluginIdx < setupIdx) {
      errors.push(
        `Updater startup panic: src-tauri/src/lib.rs registers tauri_plugin_updater unconditionally while src-tauri/tauri.conf.json omits plugins.updater.pubkey. Guard registration on a non-empty pubkey inside .setup(...).`,
      );
    }
  }

  for (const clipFile of walkFiles("src-tauri/src/os/clipboard", (p) => p.endsWith(".rs"))) {
    if (clipFile.endsWith("tests.rs")) {
      continue;
    }
    const clipSrc = readText(clipFile);
    if (/\b(?:pbpaste|pbcopy|osascript|CAPTURE_SENTINEL)\b/.test(clipSrc)) {
      errors.push(
        `Legacy clipboard shell-out regression: ${clipFile} references pbpaste/pbcopy/osascript/CAPTURE_SENTINEL. Use native NSPasteboard and CGEventPost in src-tauri/src/os/clipboard/macos.rs.`,
      );
    }
  }

  if (fs.existsSync(path.join(root, "knowledge/book"))) {
    errors.push(
      `Copyrighted corpus regression: knowledge/book/ must not exist. Bundle original syntax cards under knowledge/cards/ instead.`,
    );
  }
  const corpusAuditFiles = [
    "src-tauri/tauri.conf.json",
    "README.md",
    ...walkFiles("prompts", (p) => p.endsWith(".md")),
    ...walkFiles("knowledge", (p) => p.endsWith(".md")),
  ];
  for (const relPath of corpusAuditFiles) {
    if (!fs.existsSync(path.join(root, relPath))) {
      continue;
    }
    const text = readText(relPath);
    if (/knowledge\/book|旋元佑/.test(text)) {
      errors.push(
        `Residual copyrighted book reference in ${relPath}. Point to knowledge/cards/ and clean-room syntax reference wording instead.`,
      );
    }
  }

  const extraBins = walkFiles("src-tauri/src/bin", (p) => p.endsWith(".rs"));
  if (extraBins.length > 0) {
    errors.push(
      `Universal macOS bundle hazard: extra Cargo binary targets found in src-tauri/src/bin/ (${extraBins.join(", ")}). Tauri universal-apple-darwin only lipo-merges the default app binary and fails bundling extra [[bin]] targets. Move dev/probe tools to src-tauri/examples/ instead.`,
    );
  }

  if (fs.existsSync(path.join(root, ".github/workflows/release.yml"))) {
    const releaseYml = readText(".github/workflows/release.yml");
    if (/^\s*APPLE_CERTIFICATE:\s*\$\{\{\s*secrets\.APPLE_CERTIFICATE\s*\}\}/m.test(releaseYml)) {
      errors.push(
        `Unsigned release workflow hazard: .github/workflows/release.yml binds APPLE_CERTIFICATE directly to secrets.APPLE_CERTIFICATE, which exports an empty string when unset and breaks tauri-bundler codesign. Export optional signing env vars to GITHUB_ENV only when non-empty.`,
      );
    }
    if (!releaseYml.includes("APPLE_SIGNING_IDENTITY=-")) {
      errors.push(
        `Missing ad-hoc signing fallback: .github/workflows/release.yml must export APPLE_SIGNING_IDENTITY=- when Apple Developer ID secrets are unset so macOS TCC can match the bundle's designated requirement.`,
      );
    }
    if (!releaseYml.includes("codesign --verify --deep --strict")) {
      errors.push(
        `Missing macOS signature gate: .github/workflows/release.yml must run codesign --verify --deep --strict on the bundled .app.`,
      );
    }
  }
}

function checkUnifiedZhCnAriaLabels() {
  const tsxFiles = walkFiles("src", (p) => p.endsWith(".tsx"));
  const attrRegex = /aria-label\s*=\s*(?:"([^"]+)"|\{\s*["']([^"']+)["']\s*\})/g;

  for (const relPath of tsxFiles) {
    const src = readText(relPath);
    for (const match of src.matchAll(attrRegex)) {
      const label = (match[1] ?? match[2] ?? "").trim();
      if (!label) {
        continue;
      }
      if (/[A-Za-z]/.test(label) && !/[\u4e00-\u9fff]/.test(label)) {
        errors.push(
          `English-only aria-label regression: ${relPath} uses aria-label="${label}". Use unified zh-CN labels from UI_COPY.a11y in src/domain/copy.ts instead.`,
        );
      }
    }
  }
}

function checkPromptGuardAndUrlSecurityInvariants() {
  for (const relPath of [
    "src-tauri/src/commands/analysis.rs",
    "src-tauri/src/commands/review.rs",
    "src-tauri/src/retrieval/prompt_builder.rs",
  ]) {
    const src = readText(relPath);
    if (!src.includes("wrap_untrusted_text") || !src.includes("append_anti_injection_directive")) {
      errors.push(
        `Prompt-injection guardrail missing: ${relPath} must wrap untrusted input via wrap_untrusted_text and append_anti_injection_directive from src-tauri/src/llm/prompt_guard.rs.`,
      );
    }
  }

  const altCmdSrc = readText("src-tauri/src/commands/analysis_alt.rs");
  if (!altCmdSrc.includes("build_alternative_parse_prompt")) {
    errors.push(
      `Prompt-injection guardrail missing: src-tauri/src/commands/analysis_alt.rs must build Pass 2 prompts via build_alternative_parse_prompt in src-tauri/src/retrieval/prompt_builder.rs.`,
    );
  }
  const putAltIdx = altCmdSrc.indexOf("put_analysis_alternative(");
  const validateAltIdx = altCmdSrc.lastIndexOf("is_valid_alternative_parse_json(", putAltIdx);
  if (putAltIdx !== -1 && (validateAltIdx === -1 || putAltIdx - validateAltIdx > 300)) {
    errors.push(
      `Unvalidated LLM cache write: src-tauri/src/commands/analysis_alt.rs must validate Pass 2 JSON with is_valid_alternative_parse_json(...) immediately before calling put_analysis_alternative(...).`,
    );
  }

  const wordLookupSrc = readText("src-tauri/src/word_lookup.rs");
  if (
    !wordLookupSrc.includes("UNTRUSTED_INPUT_TAG") ||
    !wordLookupSrc.includes("sanitize_untrusted_text") ||
    !wordLookupSrc.includes("append_anti_injection_directive")
  ) {
    errors.push(
      `Prompt-injection guardrail missing: src-tauri/src/word_lookup.rs must delimit untrusted input with UNTRUSTED_INPUT_TAG, sanitize_untrusted_text, and append_anti_injection_directive from src-tauri/src/llm/prompt_guard.rs.`,
    );
  }

  for (const relPath of ["src-tauri/src/commands/storage.rs", "src-tauri/src/llm/provider.rs"]) {
    const src = readText(relPath);
    if (!src.includes("validate_provider_base_url")) {
      errors.push(
        `Unvalidated provider URL: ${relPath} must validate provider base URLs via validate_provider_base_url in src-tauri/src/llm/provider.rs.`,
      );
    }
  }

  const ankiSrc = readText("src-tauri/src/ankiconnect.rs");
  if (!ankiSrc.includes("validate_ankiconnect_url") || !ankiSrc.includes("Policy::none()")) {
    errors.push(
      `AnkiConnect SSRF/redirect hazard: src-tauri/src/ankiconnect.rs must enforce validate_ankiconnect_url and reqwest::redirect::Policy::none().`,
    );
  }
}

function checkMacOsFloatingWindowInvariants() {
  const osFiles = walkFiles("src-tauri/src/os", (p) => p.endsWith(".m") || p.endsWith(".rs"));
  for (const relPath of osFiles) {
    const src = readText(relPath);
    if (/\bobject_setClass\s*\(/.test(src)) {
      errors.push(
        `AppKit KVO dealloc crash hazard: ${relPath} calls object_setClass(...), which crashes Tauri NSWindow KVO observers on dealloc. Keep the NSWindow class intact and configure behavior in ga_configure_floating_window (src-tauri/src/os/macos_native.m).`,
      );
    }
  }

  for (const relPath of [
    "src-tauri/src/os/floating_window.rs",
    "src-tauri/src/os/lookup_popover.rs",
  ]) {
    const src = readText(relPath);
    if (!src.includes("resolve_macos_logical_work_area") || !src.includes("Position::Logical")) {
      errors.push(
        `macOS floating coordinate regression: ${relPath} must clamp against AppKit logical NSScreen.visibleFrame via macos_window::resolve_macos_logical_work_area() and apply Position::Logical on macOS instead of physical pixel coordinates.`,
      );
    }
  }
}

checkVersionParity();
checkThemeAndTokenParity();
checkZIndexLayering();
checkActiveButtonContrastPairing();
checkMainWindowSizePresetParity();
checkModuleLineLimits();
checkCrossWindowAndCancellationInvariants();
checkMacOsUnmaximizeGuard();
checkNonActivatingWindowInvariants();
checkTier1SecurityAndReleaseInvariants();
checkUnifiedZhCnAriaLabels();
checkPromptGuardAndUrlSecurityInvariants();
checkMacOsFloatingWindowInvariants();

if (errors.length > 0) {
  for (const err of errors) {
    console.error(`check-repo FAIL: ${err}`);
  }
  process.exit(1);
}

console.log(
  "check-repo ok: release manifests, theme parity, z-index layering, active contrast, window presets, module ceilings, cross-window sync, and macOS resize guards are in sync.",
);
