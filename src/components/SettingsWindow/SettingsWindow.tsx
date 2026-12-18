import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useCallback, useEffect, useState } from "react";
import { buildDefaultProviders } from "../../domain/modelCatalog.ts";
import {
  type CardTheme,
  type CustomAction,
  type ProviderConfig,
  type ProviderId,
  isCardTheme,
  isProviderId,
} from "../../domain/types.ts";
import {
  THEME_STORAGE_KEY,
  WINDOW_MATERIAL_STORAGE_KEY,
  type WindowMaterial,
  applyDocumentTheme,
  applyDocumentWindowMaterial,
  isWindowMaterial,
  readStoredTheme,
  readStoredWindowMaterial,
  syncNativeWindowMaterial,
  syncNativeWindowTheme,
} from "../../domain/windowAppearance.ts";
import type { WordLookupEntry } from "../../domain/wordLookup.ts";
import { ErrorBanner } from "../ErrorBanner.tsx";
import { type HistoryEntry, SettingsDrawer } from "../SettingsDrawer/index.ts";
import "../../styles/tokens.css";

export function SettingsWindow() {
  const [theme, setTheme] = useState<CardTheme>(readStoredTheme);
  const [windowMaterial, setWindowMaterial] = useState<WindowMaterial>(readStoredWindowMaterial);
  const [providers, setProviders] = useState<readonly ProviderConfig[]>(buildDefaultProviders);
  const [selectedProviderId, setSelectedProviderId] = useState<ProviderId | null>(null);
  const [configuredKeyRefs, setConfiguredKeyRefs] = useState<readonly string[]>([]);
  const [actions, setActions] = useState<readonly CustomAction[]>([]);
  const [history, setHistory] = useState<readonly HistoryEntry[]>([]);
  const [wordLookups, setWordLookups] = useState<readonly WordLookupEntry[]>([]);
  const [isDragOver, setIsDragOver] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  const loadInitialData = useCallback(async () => {
    setLoadError(null);
    try {
      const [provs, keyRefs, acts, hist, lookups, savedProviderId] = await Promise.all([
        invoke<ProviderConfig[]>("list_providers"),
        invoke<string[]>("list_api_key_refs"),
        invoke<CustomAction[]>("list_actions"),
        invoke<HistoryEntry[]>("list_history", { limit: 100, offset: 0 }),
        invoke<WordLookupEntry[]>("list_word_lookups", { limit: 0, offset: 0 }),
        invoke<string | null>("get_selected_provider_id").catch(() => null),
      ]);
      setProviders(provs);
      setConfiguredKeyRefs(keyRefs);
      setActions(acts);
      setHistory(hist);
      setWordLookups(lookups);
      const matched =
        savedProviderId && isProviderId(savedProviderId)
          ? provs.find((p) => p.id === savedProviderId)
          : undefined;
      setSelectedProviderId(matched ? matched.id : (provs[0]?.id ?? null));
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void loadInitialData();
  }, [loadInitialData]);

  useEffect(() => {
    applyDocumentTheme(theme);
    syncNativeWindowTheme(theme);
  }, [theme]);

  useEffect(() => {
    applyDocumentWindowMaterial(windowMaterial, { persist: true });
    syncNativeWindowMaterial(windowMaterial);
  }, [windowMaterial]);

  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === THEME_STORAGE_KEY && isCardTheme(event.newValue)) {
        setTheme(event.newValue);
      } else if (event.key === WINDOW_MATERIAL_STORAGE_KEY && isWindowMaterial(event.newValue)) {
        setWindowMaterial(event.newValue);
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  useEffect(() => {
    let active = true;
    let unlistenDrop: (() => void) | null = null;
    let unlistenRefresh: (() => void) | null = null;
    let unlistenPreferences: (() => void) | null = null;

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
        void loadInitialData();
      }
    }).then((fn) => {
      if (active) {
        unlistenRefresh = fn;
      } else {
        fn();
      }
    });

    void listen("preferences://updated", () => {
      if (!active) {
        return;
      }
      void invoke<string | null>("get_selected_provider_id")
        .then((savedId) => {
          if (!active) {
            return;
          }
          setSelectedProviderId(savedId && isProviderId(savedId) ? savedId : null);
        })
        .catch(() => {});
    }).then((fn) => {
      if (active) {
        unlistenPreferences = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlistenDrop?.();
      unlistenRefresh?.();
      unlistenPreferences?.();
    };
  }, [loadInitialData]);

  const handleSaveProvider = useCallback(
    async (config: ProviderConfig, apiKey?: string) => {
      await invoke("upsert_provider", { config });
      if (apiKey !== undefined && config.kind !== "ollama" && config.apiKeyRef.trim()) {
        await invoke("set_api_key", { keyRef: config.apiKeyRef, secretValue: apiKey });
      }
      await loadInitialData();
      await emit("settings://data-updated");
    },
    [loadInitialData],
  );

  const handleSaveAction = useCallback(
    async (action: CustomAction) => {
      await invoke("upsert_action", { action });
      await loadInitialData();
      await emit("settings://data-updated");
    },
    [loadInitialData],
  );

  const handleDeleteWordLookup = useCallback(
    async (id: string) => {
      await invoke("delete_word_lookup", { id });
      await loadInitialData();
      await emit("settings://data-updated");
    },
    [loadInitialData],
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
    <>
      {loadError ? (
        <div
          data-card-theme={theme}
          style={{ position: "fixed", top: "36px", left: "16px", right: "16px", zIndex: 50 }}
        >
          <ErrorBanner
            code="storage"
            message={loadError}
            prefix="加载设置失败"
            compact
            onRetry={() => void loadInitialData()}
          />
        </div>
      ) : null}
      <SettingsDrawer
        isOpen={true}
        standalone={true}
        theme={theme}
        windowMaterial={windowMaterial}
        onChangeWindowMaterial={setWindowMaterial}
        providers={providers}
        selectedProviderId={selectedProviderId ?? providers[0]?.id ?? null}
        configuredKeyRefs={configuredKeyRefs}
        actions={actions}
        history={history}
        wordLookups={wordLookups}
        isDragOver={isDragOver}
        onClose={() => void invoke("close_settings_window").catch(() => {})}
        onSaveProvider={handleSaveProvider}
        onSaveAction={handleSaveAction}
        onSelectHistory={handleSelectHistory}
        onRefreshHistory={loadInitialData}
        onSelectWordLookup={handleSelectWordLookup}
        onRefreshWordLookups={loadInitialData}
        onDeleteWordLookup={handleDeleteWordLookup}
      />
    </>
  );
}
