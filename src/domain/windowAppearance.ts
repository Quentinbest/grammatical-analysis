import { type Window, getCurrentWindow } from "@tauri-apps/api/window";
import { type CardTheme, DEFAULT_THEME, getThemeDefinition, isCardTheme } from "./themes.ts";

export const THEME_STORAGE_KEY = "ga.cardTheme";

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

export function syncNativeWindowTheme(theme: CardTheme): void {
  const appWindow = currentTauriWindow();
  if (!appWindow) {
    return;
  }
  const themeDef = getThemeDefinition(theme);
  void appWindow.setTheme(themeDef.nativeTheme).catch(() => {});
  void appWindow.setBackgroundColor(themeDef.windowBackground).catch(() => {});
}
