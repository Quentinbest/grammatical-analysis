// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CARD_THEMES, DEFAULT_THEME } from "../themes.ts";
import {
  DEFAULT_MAIN_WINDOW_SIZE_PRESET,
  DEFAULT_WINDOW_MATERIAL,
  GLASS_WINDOW_MATERIALS,
  MAIN_WINDOW_SIZE_PRESETS,
  MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY,
  THEME_STORAGE_KEY,
  WINDOW_MATERIAL_STORAGE_KEY,
  WORD_POPOVER_CORNER_RADIUS,
  applyDocumentTheme,
  applyDocumentWindowMaterial,
  isMainWindowSizePreset,
  persistStoredMainWindowSizePreset,
  prefersReducedMotion,
  prefersReducedTransparency,
  readStoredMainWindowSizePreset,
  readStoredTheme,
  readStoredWindowMaterial,
  resetNativeGlassSupportCacheForTests,
  subscribeReducedTransparency,
  syncNativeWindowMaterial,
  syncNativeWindowTheme,
} from "../windowAppearance.ts";

function createMemoryStorage(): Storage {
  const store = new Map<string, string>();
  return {
    get length() {
      return store.size;
    },
    clear() {
      store.clear();
    },
    getItem(key: string) {
      return store.get(key) ?? null;
    },
    key(index: number) {
      return Array.from(store.keys())[index] ?? null;
    },
    removeItem(key: string) {
      store.delete(key);
    },
    setItem(key: string, value: string) {
      store.set(key, String(value));
    },
  };
}

describe("windowAppearance", () => {
  let originalLocalStorageDescriptor: PropertyDescriptor | undefined;

  beforeEach(() => {
    originalLocalStorageDescriptor = Object.getOwnPropertyDescriptor(window, "localStorage");
    Object.defineProperty(window, "localStorage", {
      configurable: true,
      writable: true,
      value: createMemoryStorage(),
    });
    delete document.documentElement.dataset.cardTheme;
    delete document.documentElement.dataset.windowMaterial;
    resetNativeGlassSupportCacheForTests();
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  });

  afterEach(() => {
    delete document.documentElement.dataset.cardTheme;
    delete document.documentElement.dataset.windowMaterial;
    if (originalLocalStorageDescriptor) {
      Object.defineProperty(window, "localStorage", originalLocalStorageDescriptor);
    } else {
      Reflect.deleteProperty(window, "localStorage");
    }
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  });

  it("readStoredTheme returns stored valid theme and falls back to default when missing, invalid, or throwing", () => {
    expect(readStoredTheme()).toBe(DEFAULT_THEME);

    for (const def of CARD_THEMES) {
      window.localStorage.setItem(THEME_STORAGE_KEY, def.id);
      expect(readStoredTheme()).toBe(def.id);
    }

    window.localStorage.setItem(THEME_STORAGE_KEY, "legacy-dark");
    expect(readStoredTheme()).toBe(DEFAULT_THEME);

    Object.defineProperty(window, "localStorage", {
      configurable: true,
      get() {
        throw new Error("storage blocked");
      },
    });
    expect(readStoredTheme()).toBe(DEFAULT_THEME);
  });

  it("applyDocumentTheme updates dataset and only persists to localStorage when persist is true", () => {
    applyDocumentTheme("warm-paper");
    expect(document.documentElement.dataset.cardTheme).toBe("warm-paper");
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBeNull();

    applyDocumentTheme("sage-study", { persist: false });
    expect(document.documentElement.dataset.cardTheme).toBe("sage-study");
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBeNull();

    applyDocumentTheme("editorial-slate", { persist: true });
    expect(document.documentElement.dataset.cardTheme).toBe("editorial-slate");
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe("editorial-slate");

    Object.defineProperty(window, "localStorage", {
      configurable: true,
      get() {
        throw new Error("quota exceeded");
      },
    });
    expect(() => applyDocumentTheme("oxford-navy", { persist: true })).not.toThrow();
    expect(document.documentElement.dataset.cardTheme).toBe("oxford-navy");
  });

  it("syncNativeWindowTheme no-ops outside Tauri runtime and syncs native theme without overriding background color in Tauri", async () => {
    const invokeMock = vi.fn();

    expect(() => syncNativeWindowTheme("warm-paper")).not.toThrow();
    expect(invokeMock).not.toHaveBeenCalled();

    Reflect.set(window, "__TAURI_INTERNALS__", {
      invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
      metadata: {
        currentWindow: { label: "settings" },
      },
    });

    invokeMock.mockResolvedValue(undefined);
    for (const def of CARD_THEMES) {
      syncNativeWindowTheme(def.id);
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_theme", {
        label: "settings",
        value: def.nativeTheme,
      });
    }
    expect(invokeMock).not.toHaveBeenCalledWith(
      "plugin:window|set_background_color",
      expect.anything(),
    );

    invokeMock.mockReset();
    invokeMock.mockRejectedValue(new Error("ipc rejected"));
    expect(() => syncNativeWindowTheme("warm-paper")).not.toThrow();
    await Promise.resolve();
    expect(invokeMock).toHaveBeenCalledTimes(1);
  });

  it("reads, applies, and syncs window material including solid mode via setEffects and clearEffects", async () => {
    expect(readStoredWindowMaterial()).toBe(DEFAULT_WINDOW_MATERIAL);

    window.localStorage.setItem(WINDOW_MATERIAL_STORAGE_KEY, "hudWindow");
    expect(readStoredWindowMaterial()).toBe("hudWindow");

    window.localStorage.setItem(WINDOW_MATERIAL_STORAGE_KEY, "solid");
    expect(readStoredWindowMaterial()).toBe("solid");

    window.localStorage.setItem(WINDOW_MATERIAL_STORAGE_KEY, "invalid-material");
    expect(readStoredWindowMaterial()).toBe(DEFAULT_WINDOW_MATERIAL);

    applyDocumentWindowMaterial("sidebar", { persist: true });
    expect(document.documentElement.dataset.windowMaterial).toBe("sidebar");
    expect(window.localStorage.getItem(WINDOW_MATERIAL_STORAGE_KEY)).toBe("sidebar");

    const invokeMock = vi.fn().mockResolvedValue(undefined);
    Reflect.set(window, "__TAURI_INTERNALS__", {
      invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
      metadata: {
        currentWindow: { label: "main" },
      },
    });

    for (const entry of GLASS_WINDOW_MATERIALS) {
      syncNativeWindowMaterial(entry.id);
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
        label: "main",
        value: {
          effects: [entry.id],
          state: "active",
        },
      });
    }

    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    syncNativeWindowMaterial("solid");
    expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
      label: "main",
      value: null,
    });
  });

  it("locks window material to solid and clears effects when supports_native_glass returns false", async () => {
    const invokeMock = vi.fn((cmd: string, _args?: Record<string, unknown>) => {
      if (cmd === "supports_native_glass") {
        return Promise.resolve(false);
      }
      return Promise.resolve(undefined);
    });
    Reflect.set(window, "__TAURI_INTERNALS__", {
      invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
      metadata: {
        currentWindow: { label: "main" },
      },
    });

    applyDocumentWindowMaterial("popover", { persist: false });
    syncNativeWindowMaterial("popover");
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(document.documentElement.dataset.windowMaterial).toBe("solid");
    expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
      label: "main",
      value: null,
    });
  });

  it("validates, persists, and reads main window size presets with single default fallback", () => {
    expect(readStoredMainWindowSizePreset()).toBe(DEFAULT_MAIN_WINDOW_SIZE_PRESET);
    expect(MAIN_WINDOW_SIZE_PRESETS.map((p) => [p.id, p.width, p.height])).toEqual([
      ["single", 680, 540],
      ["dual", 860, 620],
      ["max", 1040, 740],
    ]);

    for (const preset of MAIN_WINDOW_SIZE_PRESETS) {
      expect(isMainWindowSizePreset(preset.id)).toBe(true);
      persistStoredMainWindowSizePreset(preset.id);
      expect(window.localStorage.getItem(MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY)).toBe(preset.id);
      expect(readStoredMainWindowSizePreset()).toBe(preset.id);
    }

    expect(isMainWindowSizePreset("wide")).toBe(false);
    expect(isMainWindowSizePreset(null)).toBe(false);
    window.localStorage.setItem(MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY, "wide");
    expect(readStoredMainWindowSizePreset()).toBe("single");

    Object.defineProperty(window, "localStorage", {
      configurable: true,
      get() {
        throw new Error("storage blocked");
      },
    });
    expect(readStoredMainWindowSizePreset()).toBe("single");
    expect(() => persistStoredMainWindowSizePreset("dual")).not.toThrow();
  });

  it("forces clearEffects when prefers-reduced-transparency is active and responds to matchMedia change events", () => {
    const originalMatchMedia = window.matchMedia;
    let reducedTransparency = true;
    let reducedMotion = true;
    const listeners = new Set<() => void>();

    const reducedTransparencyMql = {
      get matches() {
        return reducedTransparency;
      },
      media: "(prefers-reduced-transparency: reduce)",
      onchange: null,
      addEventListener: (_type: string, cb: () => void) => {
        listeners.add(cb);
      },
      removeEventListener: (_type: string, cb: () => void) => {
        listeners.delete(cb);
      },
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => true,
    } as unknown as MediaQueryList;

    const reducedMotionMql = {
      get matches() {
        return reducedMotion;
      },
      media: "(prefers-reduced-motion: reduce)",
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => true,
    } as unknown as MediaQueryList;

    window.matchMedia = vi.fn((query: string) =>
      query === "(prefers-reduced-transparency: reduce)"
        ? reducedTransparencyMql
        : reducedMotionMql,
    );

    const invokeMock = vi.fn().mockResolvedValue(undefined);
    Reflect.set(window, "__TAURI_INTERNALS__", {
      invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
      metadata: {
        currentWindow: { label: "main" },
      },
    });

    try {
      expect(prefersReducedTransparency()).toBe(true);
      expect(prefersReducedMotion()).toBe(true);

      const observedChanges: boolean[] = [];
      const unsubscribe = subscribeReducedTransparency((reduced) => {
        observedChanges.push(reduced);
      });

      syncNativeWindowMaterial("popover");
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
        label: "main",
        value: null,
      });

      invokeMock.mockClear();
      reducedTransparency = false;
      reducedMotion = false;
      for (const cb of listeners) {
        cb();
      }

      expect(prefersReducedTransparency()).toBe(false);
      expect(prefersReducedMotion()).toBe(false);
      expect(observedChanges).toEqual([false]);
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
        label: "main",
        value: {
          effects: ["popover"],
          state: "active",
        },
      });

      invokeMock.mockClear();
      reducedTransparency = true;
      for (const cb of listeners) {
        cb();
      }
      expect(observedChanges).toEqual([false, true]);
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
        label: "main",
        value: null,
      });

      invokeMock.mockClear();
      reducedTransparency = false;
      syncNativeWindowMaterial("hudWindow", { radius: WORD_POPOVER_CORNER_RADIUS });
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
        label: "main",
        value: {
          effects: ["hudWindow"],
          state: "active",
          radius: WORD_POPOVER_CORNER_RADIUS,
        },
      });

      invokeMock.mockClear();
      reducedTransparency = true;
      for (const cb of listeners) {
        cb();
      }
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
        label: "main",
        value: null,
      });

      invokeMock.mockClear();
      reducedTransparency = false;
      for (const cb of listeners) {
        cb();
      }
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_effects", {
        label: "main",
        value: {
          effects: ["hudWindow"],
          state: "active",
          radius: WORD_POPOVER_CORNER_RADIUS,
        },
      });

      unsubscribe();
    } finally {
      window.matchMedia = originalMatchMedia;
    }
  });
});
