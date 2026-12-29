import { invoke } from "@tauri-apps/api/core";
import { Effect, EffectState, type Window, getCurrentWindow } from "@tauri-apps/api/window";
import { type CardTheme, DEFAULT_THEME, getThemeDefinition, isCardTheme } from "./themes.ts";

export const THEME_STORAGE_KEY = "ga.cardTheme";
export const WINDOW_MATERIAL_STORAGE_KEY = "ga.windowMaterial";
export const MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY = "ga.mainWindowSizePreset";

export const MAIN_WINDOW_SIZE_PRESETS = [
  {
    id: "single",
    label: "单栏 (680×540)",
    width: 680,
    height: 540,
    description: "紧凑单栏阅读（默认，底栏不换行）",
  },
  {
    id: "dual",
    label: "双栏 (860×620)",
    width: 860,
    height: 620,
    description: "左语境右权威词典双栏精读",
  },
  {
    id: "max",
    label: "最大化 (1040×740)",
    width: 1040,
    height: 740,
    description: "克制宽屏大窗（按屏幕留边自适应）",
  },
] as const;

export type MainWindowSizePreset = (typeof MAIN_WINDOW_SIZE_PRESETS)[number]["id"];

export const DEFAULT_MAIN_WINDOW_SIZE_PRESET: MainWindowSizePreset = "single";

export function isMainWindowSizePreset(value: unknown): value is MainWindowSizePreset {
  return (
    typeof value === "string" && MAIN_WINDOW_SIZE_PRESETS.some((entry) => entry.id === value)
  );
}

export function readStoredMainWindowSizePreset(): MainWindowSizePreset {
  if (typeof window === "undefined") {
    return DEFAULT_MAIN_WINDOW_SIZE_PRESET;
  }
  try {
    const stored = window.localStorage.getItem(MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY);
    return isMainWindowSizePreset(stored) ? stored : DEFAULT_MAIN_WINDOW_SIZE_PRESET;
  } catch {
    return DEFAULT_MAIN_WINDOW_SIZE_PRESET;
  }
}

export function persistStoredMainWindowSizePreset(preset: MainWindowSizePreset): void {
  if (typeof window === "undefined") {
    return;
  }
  try {
    window.localStorage.setItem(MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY, preset);
  } catch {}
}

export const GLASS_WINDOW_MATERIALS = [
  { id: "popover", label: "Popover", description: "强毛玻璃（默认，自适应明暗）" },
  { id: "hudWindow", label: "HUD Window", description: "深邃浮窗玻璃（与划词浮窗一致）" },
  { id: "sidebar", label: "Sidebar", description: "柔和侧栏磨砂" },
  { id: "underWindowBackground", label: "Under Window", description: "沉稳微透底板" },
] as const;

export type GlassWindowMaterial = (typeof GLASS_WINDOW_MATERIALS)[number]["id"];
export type WindowMaterial = GlassWindowMaterial | "solid";

export const DEFAULT_WINDOW_MATERIAL: WindowMaterial = "popover";
export const WORD_POPOVER_CORNER_RADIUS = 16;

const GLASS_EFFECT_BY_MATERIAL: Readonly<Record<GlassWindowMaterial, Effect>> = {
  popover: Effect.Popover,
  hudWindow: Effect.HudWindow,
  sidebar: Effect.Sidebar,
  underWindowBackground: Effect.UnderWindowBackground,
};

export function isWindowMaterial(value: unknown): value is WindowMaterial {
  return (
    value === "solid" ||
    (typeof value === "string" && GLASS_WINDOW_MATERIALS.some((entry) => entry.id === value))
  );
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function currentTauriWindow(): Window | null {
  if (!isTauriRuntime()) {
    return null;
  }
  try {
    return getCurrentWindow();
  } catch {
    return null;
  }
}

export function readStoredTheme(): CardTheme {
  if (typeof window === "undefined") {
    return DEFAULT_THEME;
  }
  try {
    const stored = window.localStorage.getItem(THEME_STORAGE_KEY);
    return isCardTheme(stored) ? stored : DEFAULT_THEME;
  } catch {
    return DEFAULT_THEME;
  }
}

export function readStoredWindowMaterial(): WindowMaterial {
  if (typeof window === "undefined") {
    return DEFAULT_WINDOW_MATERIAL;
  }
  try {
    const stored = window.localStorage.getItem(WINDOW_MATERIAL_STORAGE_KEY);
    return isWindowMaterial(stored) ? stored : DEFAULT_WINDOW_MATERIAL;
  } catch {
    return DEFAULT_WINDOW_MATERIAL;
  }
}

export function applyDocumentTheme(theme: CardTheme, options?: { persist?: boolean }): void {
  if (typeof document !== "undefined") {
    document.documentElement.dataset.cardTheme = theme;
  }
  if (options?.persist && typeof window !== "undefined") {
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, theme);
    } catch {}
  }
}

export function applyDocumentWindowMaterial(
  material: WindowMaterial,
  options?: { persist?: boolean },
): void {
  if (typeof document !== "undefined") {
    document.documentElement.dataset.windowMaterial = material;
  }
  if (options?.persist && typeof window !== "undefined") {
    try {
      window.localStorage.setItem(WINDOW_MATERIAL_STORAGE_KEY, material);
    } catch {}
  }
}

export function syncNativeWindowTheme(theme: CardTheme): void {
  const appWindow = currentTauriWindow();
  if (!appWindow) {
    return;
  }
  const themeDef = getThemeDefinition(theme);
  void appWindow.setTheme(themeDef.nativeTheme).catch(() => {});
}

const REDUCED_TRANSPARENCY_QUERY = "(prefers-reduced-transparency: reduce)";
const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

let lastRequestedMaterial: WindowMaterial | null = null;
let lastRequestedRadius: number | undefined;
let boundReducedTransparencyMql: MediaQueryList | null = null;
let boundReducedTransparencyListener: (() => void) | null = null;
let cachedNativeGlassSupport: boolean | null = null;
let pendingNativeGlassProbe: Promise<boolean> | null = null;

export function resetNativeGlassSupportCacheForTests(): void {
  cachedNativeGlassSupport = null;
  pendingNativeGlassProbe = null;
}

export async function probeNativeGlassSupport(): Promise<boolean> {
  if (!isTauriRuntime()) {
    return true;
  }
  if (cachedNativeGlassSupport !== null) {
    return cachedNativeGlassSupport;
  }
  if (pendingNativeGlassProbe !== null) {
    return pendingNativeGlassProbe;
  }
  pendingNativeGlassProbe = (async () => {
    try {
      const supported = await invoke<boolean>("supports_native_glass");
      cachedNativeGlassSupport = supported !== false;
    } catch {
      cachedNativeGlassSupport = true;
    } finally {
      pendingNativeGlassProbe = null;
    }
    if (!cachedNativeGlassSupport) {
      applyDocumentWindowMaterial("solid", { persist: false });
      const appWindow = currentTauriWindow();
      if (appWindow) {
        void appWindow.clearEffects().catch(() => {});
      }
    }
    return cachedNativeGlassSupport;
  })();
  return pendingNativeGlassProbe;
}

function matchMediaSafe(query: string): MediaQueryList | null {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return null;
  }
  try {
    return window.matchMedia(query);
  } catch {
    return null;
  }
}

export function prefersReducedTransparency(): boolean {
  return matchMediaSafe(REDUCED_TRANSPARENCY_QUERY)?.matches === true;
}

export function prefersReducedMotion(): boolean {
  return matchMediaSafe(REDUCED_MOTION_QUERY)?.matches === true;
}

export function subscribeReducedTransparency(onChange: (reduced: boolean) => void): () => void {
  const mql = matchMediaSafe(REDUCED_TRANSPARENCY_QUERY);
  if (!mql) {
    return () => {};
  }
  const listener = () => {
    onChange(mql.matches);
  };
  if (typeof mql.addEventListener === "function") {
    mql.addEventListener("change", listener);
    return () => {
      mql.removeEventListener("change", listener);
    };
  }
  if (typeof mql.addListener === "function") {
    mql.addListener(listener);
    return () => {
      mql.removeListener(listener);
    };
  }
  return () => {};
}

function applyNativeMaterialEffect(material: WindowMaterial, radius?: number): void {
  const appWindow = currentTauriWindow();
  if (!appWindow) {
    return;
  }
  if (cachedNativeGlassSupport === false) {
    applyDocumentWindowMaterial("solid", { persist: false });
    void appWindow.clearEffects().catch(() => {});
    return;
  }
  if (material === "solid" || prefersReducedTransparency()) {
    void appWindow.clearEffects().catch(() => {});
    return;
  }
  const effects = [GLASS_EFFECT_BY_MATERIAL[material]];
  void appWindow
    .setEffects(
      radius !== undefined
        ? { effects, state: EffectState.Active, radius }
        : { effects, state: EffectState.Active },
    )
    .catch(() => {});
}

function ensureReducedTransparencyListener(): void {
  const mql = matchMediaSafe(REDUCED_TRANSPARENCY_QUERY);
  if (!mql || mql === boundReducedTransparencyMql) {
    return;
  }
  if (boundReducedTransparencyMql && boundReducedTransparencyListener) {
    if (typeof boundReducedTransparencyMql.removeEventListener === "function") {
      boundReducedTransparencyMql.removeEventListener("change", boundReducedTransparencyListener);
    } else if (typeof boundReducedTransparencyMql.removeListener === "function") {
      boundReducedTransparencyMql.removeListener(boundReducedTransparencyListener);
    }
  }
  const listener = () => {
    if (lastRequestedMaterial !== null) {
      applyNativeMaterialEffect(lastRequestedMaterial, lastRequestedRadius);
    }
  };
  if (typeof mql.addEventListener === "function") {
    mql.addEventListener("change", listener);
  } else if (typeof mql.addListener === "function") {
    mql.addListener(listener);
  }
  boundReducedTransparencyMql = mql;
  boundReducedTransparencyListener = listener;
}

export function syncNativeWindowMaterial(
  material: WindowMaterial,
  options?: { readonly radius?: number },
): void {
  lastRequestedMaterial = material;
  lastRequestedRadius = options?.radius;
  ensureReducedTransparencyListener();
  applyNativeMaterialEffect(material, options?.radius);
  if (cachedNativeGlassSupport === null && isTauriRuntime()) {
    void probeNativeGlassSupport();
  }
}
