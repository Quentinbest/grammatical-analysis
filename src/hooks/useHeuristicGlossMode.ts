import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";

export const PREF_HEURISTIC_GLOSS_MODE = "heuristic_gloss_mode";
const LOCAL_STORAGE_KEY = "ga.pref.heuristic_gloss_mode";
const LOCAL_EVENT_NAME = "ga:heuristic-gloss-mode";

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function parseHeuristicGlossPreference(raw: string | null | undefined): boolean {
  if (!raw) {
    return false;
  }
  const normalized = raw.trim().toLowerCase();
  return normalized === "true" || normalized === "1" || normalized === "on";
}

function readLocalPreference(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  try {
    return parseHeuristicGlossPreference(window.localStorage.getItem(LOCAL_STORAGE_KEY));
  } catch {
    return false;
  }
}

function writeLocalPreference(enabled: boolean): void {
  if (typeof window === "undefined") {
    return;
  }
  const encoded = enabled ? "true" : "false";
  try {
    window.localStorage.setItem(LOCAL_STORAGE_KEY, encoded);
  } catch {}
  window.dispatchEvent(new CustomEvent<boolean>(LOCAL_EVENT_NAME, { detail: enabled }));
}

export interface UseHeuristicGlossModeResult {
  readonly enabled: boolean;
  readonly setEnabled: (next: boolean) => Promise<void>;
}

export function useHeuristicGlossMode(): UseHeuristicGlossModeResult {
  const [enabled, setEnabledState] = useState<boolean>(readLocalPreference);

  useEffect(() => {
    let active = true;

    const loadFromBackend = async () => {
      if (!isTauriRuntime()) {
        return;
      }
      try {
        const prefs = await invoke<Record<string, string>>("get_app_preferences");
        if (!active || !prefs) {
          return;
        }
        if (PREF_HEURISTIC_GLOSS_MODE in prefs) {
          const next = parseHeuristicGlossPreference(prefs[PREF_HEURISTIC_GLOSS_MODE]);
          setEnabledState(next);
          try {
            window.localStorage.setItem(LOCAL_STORAGE_KEY, next ? "true" : "false");
          } catch {}
        }
      } catch {}
    };

    void loadFromBackend();

    const onLocalEvent = (event: Event) => {
      const custom = event as CustomEvent<boolean>;
      if (typeof custom.detail === "boolean") {
        setEnabledState(custom.detail);
      }
    };

    const onStorage = (event: StorageEvent) => {
      if (event.key === LOCAL_STORAGE_KEY) {
        setEnabledState(parseHeuristicGlossPreference(event.newValue));
      }
    };

    window.addEventListener(LOCAL_EVENT_NAME, onLocalEvent);
    window.addEventListener("storage", onStorage);

    let unlisten: (() => void) | null = null;
    if (isTauriRuntime()) {
      void listen<{ readonly key?: string; readonly value?: string }>(
        "preferences://updated",
        (event) => {
          if (!active || event.payload?.key !== PREF_HEURISTIC_GLOSS_MODE) {
            return;
          }
          const next = parseHeuristicGlossPreference(event.payload.value);
          setEnabledState(next);
          try {
            window.localStorage.setItem(LOCAL_STORAGE_KEY, next ? "true" : "false");
          } catch {}
        },
      ).then((fn) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      });
    }

    return () => {
      active = false;
      window.removeEventListener(LOCAL_EVENT_NAME, onLocalEvent);
      window.removeEventListener("storage", onStorage);
      unlisten?.();
    };
  }, []);

  const setEnabled = useCallback(async (next: boolean) => {
    setEnabledState(next);
    writeLocalPreference(next);
    if (!isTauriRuntime()) {
      return;
    }
    await invoke("set_app_preference", {
      key: PREF_HEURISTIC_GLOSS_MODE,
      value: next ? "true" : "false",
    });
  }, []);

  return { enabled, setEnabled };
}
