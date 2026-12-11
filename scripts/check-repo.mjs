import fs from "node:fs";
import path from "node:path";

const root = process.cwd();
const errors = [];

function readText(relPath) {
  return fs.readFileSync(path.join(root, relPath), "utf8");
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
  for (const label of ["main", "settings"]) {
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
        `src-tauri/tauri.conf.json "${label}" window must omit "backgroundColor" (found "${win.backgroundColor}") so native underWindowBackground vibrancy is not painted over.`,
      );
    }
    const effects = win.windowEffects?.effects;
    if (!Array.isArray(effects) || !effects.includes("underWindowBackground")) {
      errors.push(
        `src-tauri/tauri.conf.json "${label}" window must include "underWindowBackground" in windowEffects.effects.`,
      );
    }
  }

  const tokensCss = readText("src/styles/tokens.css");
  const drawerCss = readText("src/components/SettingsDrawer/SettingsDrawer.css");
  const wordCardCss = readText("src/components/WordLookupCard/WordLookupCard.css");
  const cardTsx = readText("src/components/UnifiedCard/UnifiedCard.tsx");
  const usedVars = new Set(
    [
      ...(tokensCss + "\n" + drawerCss + "\n" + wordCardCss + "\n" + cardTsx).matchAll(
        /var\((--[a-z0-9-]+)\)/g,
      ),
    ].map((m) => m[1]),
  );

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
  const cssFiles = [
    "src/styles/tokens.css",
    "src/components/SettingsDrawer/SettingsDrawer.css",
    "src/components/WordLookupCard/WordLookupCard.css",
  ];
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

checkVersionParity();
checkThemeAndTokenParity();
checkZIndexLayering();
checkActiveButtonContrastPairing();

if (errors.length > 0) {
  for (const err of errors) {
    console.error(`check-repo FAIL: ${err}`);
  }
  process.exit(1);
}

console.log("check-repo ok: release manifests, theme parity, z-index layering, and active contrast are in sync.");
