import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useState } from "react";
import { buildDefaultProviders } from "../../domain/modelCatalog.ts";
import {
  type CardTheme,
  type CustomAction,
  DEFAULT_THEME,
  type ProviderConfig,
  getThemeDefinition,
  isCardTheme,
} from "../../domain/types.ts";
import type { WordLookupEntry } from "../../domain/wordLookup.ts";
import { type HistoryEntry, SettingsDrawer } from "../SettingsDrawer/index.ts";
import "../../styles/tokens.css";

const THEME_STORAGE_KEY = "ga.cardTheme";

function readStoredTheme(): CardTheme {
  try {
    const raw = window.localStorage.getItem(THEME_STORAGE_KEY);
    return isCardTheme(raw) ? raw : DEFAULT_THEME;
  } catch {
    return DEFAULT_THEME;
  }
}

export function SettingsWindow() {
  const [theme, setTheme] = useState<CardTheme>(readStoredTheme);
  const [providers, setProviders] = useState<readonly ProviderConfig[]>(buildDefaultProviders);
  const [configuredKeyRefs, setConfiguredKeyRefs] = useState<readonly string[]>([]);
  const [actions, setActions] = useState<readonly CustomAction[]>([]);
  const [history, setHistory] = useState<readonly HistoryEntry[]>([]);
  const [wordLookups, setWordLookups] = useState<readonly WordLookupEntry[]>([]);
  const [isDragOver, setIsDragOver] = useState(false);

  const loadAll = useCallback(async () => {
    try {
      const [provs, keyRefs, acts, hist, lookups] = await Promise.all([
        invoke<ProviderConfig[]>("list_providers"),
        invoke<string[]>("list_api_key_refs"),
        invoke<CustomAction[]>("list_actions"),
        invoke<HistoryEntry[]>("list_history", { limit: 100, offset: 0 }),
        invoke<WordLookupEntry[]>("list_word_lookups", { limit: 0, offset: 0 }),
      ]);
      setProviders(provs);
      setConfiguredKeyRefs(keyRefs);
      setActions(acts);
      setHistory(hist);
      setWordLookups(lookups);
    } catch {}
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  useEffect(() => {
    document.documentElement.setAttribute("data-card-theme", theme);
    const def = getThemeDefinition(theme);
    try {
      const win = getCurrentWindow();
      void win.setTheme(def.nativeTheme).catch(() => {});
      void win.setBackgroundColor(def.windowBackground).catch(() => {});
    } catch {}
  }, [theme]);

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === THEME_STORAGE_KEY && isCardTheme(event.newValue)) {
        setTheme(event.newValue);
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  useEffect(() => {
    let active = true;
    let unlistenDrop: (() => void) | null = null;
    let unlistenRefresh: (() => void) | null = null;

    try {
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          if (!active) {
            return;
          }
          const payload = event.payload;
          if (payload.type === "enter" || payload.type === "over") {
            setIsDragOver(true);
          } else if (payload.type === "leave") {
            setIsDragOver(false);
          } else if (payload.type === "drop") {
            setIsDragOver(false);
            const mdxRelated = payload.paths.filter((p) => /\.(mdx|mdd)$/i.test(p));
            if (mdxRelated.length > 0) {
              void invoke("import_mdx_paths", { paths: mdxRelated }).catch(() => {});
            }
          }
        })
        .then((fn) => {
          if (active) {
            unlistenDrop = fn;
          } else {
            fn();
          }
        })
        .catch(() => {});
    } catch {}

    void listen("settings://data-updated", () => {
      if (active) {
        void loadAll();
      }
    }).then((fn) => {
      if (active) {
        unlistenRefresh = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlistenDrop?.();
      unlistenRefresh?.();
    };
  }, [loadAll]);

  const handleSaveProvider = useCallback(
    async (config: ProviderConfig, apiKey?: string) => {
      await invoke("upsert_provider", { config });
      if (apiKey !== undefined && config.kind !== "ollama" && config.apiKeyRef.trim()) {
        await invoke("set_api_key", { keyRef: config.apiKeyRef, secretValue: apiKey });
      }
      await loadAll();
      await emit("settings://data-updated");
    },
    [loadAll],
  );

  const handleSaveAction = useCallback(
    async (action: CustomAction) => {
      await invoke("upsert_action", { action });
      await loadAll();
      await emit("settings://data-updated");
    },
    [loadAll],
  );

  const handleDeleteWordLookup = useCallback(
    async (id: string) => {
      await invoke("delete_word_lookup", { id });
      await loadAll();
      await emit("settings://data-updated");
    },
    [loadAll],
  );

  const handleSelectHistory = useCallback((entry: HistoryEntry) => {
    void emit("settings://select-history", entry);
    void invoke("focus_main_window").catch(() => {});
  }, []);

  const handleSelectWordLookup = useCallback((entry: WordLookupEntry) => {
    void emit("settings://select-word-lookup", entry);
    void invoke("focus_main_window").catch(() => {});
  }, []);

  return (
    <SettingsDrawer
      isOpen={true}
      standalone={true}
      theme={theme}
      providers={providers}
      configuredKeyRefs={configuredKeyRefs}
      actions={actions}
      history={history}
      wordLookups={wordLookups}
      isDragOver={isDragOver}
      onClose={() => void invoke("close_settings_window").catch(() => {})}
      onSaveProvider={handleSaveProvider}
      onSaveAction={handleSaveAction}
      onSelectHistory={handleSelectHistory}
      onRefreshHistory={loadAll}
      onSelectWordLookup={handleSelectWordLookup}
      onRefreshWordLookups={loadAll}
      onDeleteWordLookup={handleDeleteWordLookup}
    />
  );
}
