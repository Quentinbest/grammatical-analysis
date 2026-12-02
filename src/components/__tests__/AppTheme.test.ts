// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  Channel: class MockChannel {
    onmessage: ((event: unknown) => void) | null = null;
  },
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

import { App } from "../../App.tsx";

const THEME_STORAGE_KEY = "ga.cardTheme";

function getThemeTrigger(container: HTMLElement): HTMLButtonElement | null {
  return container.querySelector<HTMLButtonElement>('button[aria-label="Theme"]');
}

function getThemeOption(container: HTMLElement, themeId: string): HTMLButtonElement | null {
  return container.querySelector<HTMLButtonElement>(
    `[role="listbox"][aria-label="Theme"] button[role="option"][data-theme-id="${themeId}"]`,
  );
}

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

describe("App root and window theme synchronization", () => {
  let container: HTMLDivElement;
  let root: Root;
  let originalLocalStorageDescriptor: PropertyDescriptor | undefined;

  beforeEach(() => {
    Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
    originalLocalStorageDescriptor = Object.getOwnPropertyDescriptor(window, "localStorage");
    Object.defineProperty(window, "localStorage", {
      configurable: true,
      writable: true,
      value: createMemoryStorage(),
    });
    delete document.documentElement.dataset.cardTheme;
    window.localStorage.removeItem(THEME_STORAGE_KEY);
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
    invokeMock.mockReset();
    listenMock.mockReset();
    listenMock.mockResolvedValue(() => {});
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    delete document.documentElement.dataset.cardTheme;
    window.localStorage.removeItem(THEME_STORAGE_KEY);
    if (originalLocalStorageDescriptor) {
      Object.defineProperty(window, "localStorage", originalLocalStorageDescriptor);
    } else {
      Reflect.deleteProperty(window, "localStorage");
    }
    Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
  });

  it("mounts with oxford-navy and switches across all 4 themes via the Swatch Menu", () => {
    act(() => {
      root.render(createElement(App));
    });

    expect(document.documentElement.dataset.cardTheme).toBe("oxford-navy");
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe("oxford-navy");

    const trigger = getThemeTrigger(container);
    expect(trigger).not.toBeNull();
    expect(trigger?.getAttribute("aria-haspopup")).toBe("listbox");
    expect(trigger?.getAttribute("aria-expanded")).toBe("false");
    expect(trigger?.textContent).toContain("Oxford Navy");

    const selections = [
      { id: "warm-paper", label: "Warm Paper" },
      { id: "sage-study", label: "Sage Study" },
      { id: "editorial-slate", label: "Editorial Slate" },
      { id: "oxford-navy", label: "Oxford Navy" },
    ] as const;

    for (const next of selections) {
      act(() => {
        getThemeTrigger(container)?.click();
      });

      expect(getThemeTrigger(container)?.getAttribute("aria-expanded")).toBe("true");
      const options = container.querySelectorAll('[role="listbox"][aria-label="Theme"] [role="option"]');
      expect(options.length).toBe(4);

      const option = getThemeOption(container, next.id);
      expect(option).not.toBeNull();

      act(() => {
        option?.click();
      });

      expect(document.documentElement.dataset.cardTheme).toBe(next.id);
      expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe(next.id);
      expect(getThemeTrigger(container)?.getAttribute("aria-expanded")).toBe("false");
      expect(getThemeTrigger(container)?.textContent).toContain(next.label);
    }
  });

  it("restores valid stored theme and falls back to oxford-navy on legacy or invalid stored values", () => {
    window.localStorage.setItem(THEME_STORAGE_KEY, "sage-study");

    act(() => {
      root.render(createElement(App));
    });
    expect(document.documentElement.dataset.cardTheme).toBe("sage-study");

    act(() => {
      root.unmount();
    });
    window.localStorage.setItem(THEME_STORAGE_KEY, "dark-ink");
    root = createRoot(container);

    act(() => {
      root.render(createElement(App));
    });
    expect(document.documentElement.dataset.cardTheme).toBe("oxford-navy");
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe("oxford-navy");
  });

  it("closes the Swatch Menu on Escape and outside click", () => {
    act(() => {
      root.render(createElement(App));
    });

    act(() => {
      getThemeTrigger(container)?.click();
    });
    expect(container.querySelector('[role="listbox"][aria-label="Theme"]')).not.toBeNull();

    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(container.querySelector('[role="listbox"][aria-label="Theme"]')).toBeNull();

    act(() => {
      getThemeTrigger(container)?.click();
    });
    expect(container.querySelector('[role="listbox"][aria-label="Theme"]')).not.toBeNull();

    act(() => {
      document.body.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    });
    expect(container.querySelector('[role="listbox"][aria-label="Theme"]')).toBeNull();
  });

  it("syncs native Tauri window theme and background color for all 4 themes without throwing on rejected IPC", async () => {
    Reflect.set(window, "__TAURI_INTERNALS__", {
      invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
      metadata: {
        currentWindow: { label: "main" },
      },
    });

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "list_providers") return [];
      if (cmd === "list_actions") return [];
      if (cmd === "list_history") return [];
      if (cmd === "list_api_key_refs") return [];
      if (cmd === "plugin:window|set_theme" || cmd === "plugin:window|set_background_color") {
        return undefined;
      }
      return undefined;
    });

    await act(async () => {
      root.render(createElement(App));
    });

    expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_theme", {
      label: "main",
      value: "dark",
    });
    expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_background_color", {
      label: "main",
      value: "#10192a",
    });

    const cases = [
      { id: "warm-paper", nativeTheme: "light", bg: "#f3eee5", reject: true },
      { id: "sage-study", nativeTheme: "light", bg: "#ebf2ed", reject: false },
      { id: "editorial-slate", nativeTheme: "light", bg: "#f3f6f9", reject: false },
    ] as const;

    for (const item of cases) {
      if (item.reject) {
        invokeMock.mockRejectedValueOnce(new Error("permission denied"));
        invokeMock.mockRejectedValueOnce(new Error("permission denied"));
      }

      await act(async () => {
        getThemeTrigger(container)?.click();
      });
      await act(async () => {
        getThemeOption(container, item.id)?.click();
      });

      expect(document.documentElement.dataset.cardTheme).toBe(item.id);
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_theme", {
        label: "main",
        value: item.nativeTheme,
      });
      expect(invokeMock).toHaveBeenCalledWith("plugin:window|set_background_color", {
        label: "main",
        value: item.bg,
      });
    }
  });
});
