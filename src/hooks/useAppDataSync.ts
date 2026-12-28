import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { HistoryEntry } from "../components/SettingsDrawer/index.ts";
import { buildDefaultProviders } from "../domain/modelCatalog.ts";
import {
  type ActionId,
  type CustomAction,
  type ProviderConfig,
  type ProviderId,
  isActionId,
  isProviderId,
} from "../domain/types.ts";
import { isTauriRuntime } from "../domain/windowAppearance.ts";
import type { WordLookupEntry } from "../domain/wordLookup.ts";
import type { CompletedAnalysisPayload } from "./useAnalysisStream.ts";
import type { SelectionErrorEvent } from "./useSelectionEvents.ts";

function buildFallbackActions(): readonly CustomAction[] {
  const structureId = "act-english-structure";
  if (!isActionId(structureId)) {
    return [];
  }
  return [
    {
      id: structureId,
      name: "English Structure Analysis",
      systemPrompt: "Analyze English sentence syntax and return StructuredGrammarCard JSON.",
      isBuiltIn: true,
      renderMode: "unified-3layer",
      htmlTemplate: null,
      cssTemplate: null,
    },
  ];
}

export interface UseAppDataSyncOptions {
  readonly onHistoryLoadError: (error: SelectionErrorEvent) => void;
}

export function useAppDataSync({ onHistoryLoadError }: UseAppDataSyncOptions) {
  const [providers, setProviders] = useState<readonly ProviderConfig[]>(buildDefaultProviders);
  const [configuredKeyRefs, setConfiguredKeyRefs] = useState<readonly string[]>([]);
  const [actions, setActions] = useState<readonly CustomAction[]>(buildFallbackActions);
  const [history, setHistory] = useState<readonly HistoryEntry[]>([]);
  const [wordLookups, setWordLookups] = useState<readonly WordLookupEntry[]>([]);
  const [selectedProviderId, setSelectedProviderIdState] = useState<ProviderId | null>(
    () => buildDefaultProviders()[0]?.id ?? null,
  );
  const [selectedActionId, setSelectedActionId] = useState<ActionId | null>(
    () => buildFallbackActions()[0]?.id ?? null,
  );

  const setSelectedProviderId = useCallback((next: ProviderId | null) => {
    setSelectedProviderIdState(next);
    if (isTauriRuntime()) {
      void invoke("set_selected_provider_id", { providerId: next }).catch(() => {});
    }
  }, []);

  const wordLookupRefreshSeqRef = useRef(0);

  const refreshWordLookups = useCallback(async () => {
    if (!isTauriRuntime()) {
      return;
    }
    const seq = ++wordLookupRefreshSeqRef.current;
    try {
      const entries = await invoke<WordLookupEntry[]>("list_word_lookups", {
        limit: 0,
        offset: 0,
      });
      if (seq === wordLookupRefreshSeqRef.current) {
        setWordLookups(entries);
      }
    } catch {}
  }, []);

  const refreshHistory = useCallback(async () => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const entries = await invoke<HistoryEntry[]>("list_history", { limit: 50, offset: 0 });
      setHistory(entries);
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      onHistoryLoadError({
        code: "history-load-failed",
        message: `无法加载历史记录（Failed to load history: ${detail}）`,
        hotkey: "",
      });
    }
  }, [onHistoryLoadError]);

  const handleAnalysisCompleted = useCallback(
    (payload: CompletedAnalysisPayload) => {
      if (!isTauriRuntime()) {
        return;
      }
      void invoke("save_history", { entry: payload })
        .then(() => refreshHistory())
        .catch(() => {});
    },
    [refreshHistory],
  );

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let cancelled = false;
    void Promise.all([
      invoke<ProviderConfig[]>("list_providers"),
      invoke<CustomAction[]>("list_actions"),
      invoke<HistoryEntry[]>("list_history", { limit: 50, offset: 0 }),
      invoke<string[]>("list_api_key_refs"),
      invoke<WordLookupEntry[]>("list_word_lookups", { limit: 0, offset: 0 }),
      invoke<string | null>("get_selected_provider_id").catch(() => null),
    ])
      .then(
        ([
          loadedProviders,
          loadedActions,
          loadedHistory,
          loadedRefs,
          loadedWordLookups,
          savedProviderId,
        ]) => {
          if (cancelled) {
            return;
          }
          setProviders(loadedProviders);
          setActions(loadedActions);
          setHistory(loadedHistory);
          setConfiguredKeyRefs(loadedRefs);
          setWordLookups(loadedWordLookups);
          const persistedProvider =
            savedProviderId && isProviderId(savedProviderId)
              ? loadedProviders.find((p) => p.id === savedProviderId)
              : undefined;
          const firstProvider = loadedProviders[0];
          if (persistedProvider) {
            setSelectedProviderIdState(persistedProvider.id);
          } else if (firstProvider) {
            setSelectedProviderIdState((prev) =>
              prev && loadedProviders.some((p) => p.id === prev) ? prev : firstProvider.id,
            );
          } else {
            setSelectedProviderIdState(null);
          }
          const firstAction = loadedActions[0];
          if (firstAction) {
            setSelectedActionId((prev) =>
              prev && loadedActions.some((a) => a.id === prev) ? prev : firstAction.id,
            );
          }
        },
      )
      .catch(() => {});

    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    let unlistenDataUpdated: (() => void) | null = null;

    void listen("settings://data-updated", () => {
      if (!active) {
        return;
      }
      void Promise.all([
        invoke<ProviderConfig[]>("list_providers"),
        invoke<string[]>("list_api_key_refs"),
        invoke<CustomAction[]>("list_actions"),
        invoke<HistoryEntry[]>("list_history", { limit: 100, offset: 0 }),
        invoke<WordLookupEntry[]>("list_word_lookups", { limit: 0, offset: 0 }),
        invoke<string | null>("get_selected_provider_id").catch(() => null),
      ])
        .then(([provs, keyRefs, acts, hist, lookups, savedProviderId]) => {
          if (!active) {
            return;
          }
          setProviders(provs);
          setConfiguredKeyRefs(keyRefs);
          setActions(acts);
          setHistory(hist);
          setWordLookups(lookups);
          const matchedSaved =
            savedProviderId && isProviderId(savedProviderId)
              ? provs.find((p) => p.id === savedProviderId)
              : undefined;
          setSelectedProviderIdState((prev) => {
            if (matchedSaved) {
              return matchedSaved.id;
            }
            if (prev && provs.some((p) => p.id === prev)) {
              return prev;
            }
            return provs[0]?.id ?? null;
          });
        })
        .catch(() => {});
    }).then((fn) => {
      if (active) {
        unlistenDataUpdated = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlistenDataUpdated?.();
    };
  }, []);

  const activeAction = useMemo(
    () => actions.find((a) => a.id === selectedActionId) ?? actions[0] ?? null,
    [actions, selectedActionId],
  );

  const handleSaveProvider = useCallback(
    async (config: ProviderConfig, apiKey?: string) => {
      if (isTauriRuntime()) {
        await invoke("upsert_provider", { config });
        if (apiKey !== undefined && config.kind !== "ollama" && config.apiKeyRef.trim().length > 0) {
          await invoke("set_api_key", {
            keyRef: config.apiKeyRef.trim(),
            secretValue: apiKey,
          });
        }
        const [loadedProviders, loadedRefs] = await Promise.all([
          invoke<ProviderConfig[]>("list_providers"),
          invoke<string[]>("list_api_key_refs"),
        ]);
        setProviders(loadedProviders);
        setConfiguredKeyRefs(loadedRefs);
      } else {
        setProviders((prev) => {
          const exists = prev.some((p) => p.id === config.id);
          return exists ? prev.map((p) => (p.id === config.id ? config : p)) : [...prev, config];
        });
      }
      setSelectedProviderId(config.id);
    },
    [setSelectedProviderId],
  );

  const handleSaveAction = useCallback(async (action: CustomAction) => {
    if (isTauriRuntime()) {
      await invoke("upsert_action", { action });
      const loadedActions = await invoke<CustomAction[]>("list_actions");
      setActions(loadedActions);
    } else {
      setActions((prev) => {
        const exists = prev.some((a) => a.id === action.id);
        return exists ? prev.map((a) => (a.id === action.id ? action : a)) : [...prev, action];
      });
    }
    setSelectedActionId(action.id);
  }, []);

  const handleDeleteWordLookup = useCallback(
    async (id: string) => {
      if (!isTauriRuntime()) {
        setWordLookups((prev) => prev.filter((item) => item.id !== id));
        return;
      }
      await invoke("delete_word_lookup", { id });
      await refreshWordLookups();
    },
    [refreshWordLookups],
  );

  return {
    providers,
    configuredKeyRefs,
    actions,
    history,
    wordLookups,
    selectedProviderId,
    setSelectedProviderId,
    selectedActionId,
    setSelectedActionId,
    activeAction,
    refreshHistory,
    refreshWordLookups,
    handleAnalysisCompleted,
    handleSaveProvider,
    handleSaveAction,
    handleDeleteWordLookup,
  };
}
