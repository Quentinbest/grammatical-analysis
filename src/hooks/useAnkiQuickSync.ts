import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { isTauriRuntime } from "../domain/windowAppearance.ts";

export type AnkiSyncScope =
  | { readonly kind: "all" }
  | { readonly kind: "blindspot"; readonly minCount: number }
  | { readonly kind: "due" }
  | { readonly kind: "words"; readonly words: readonly string[] };

export interface AnkiSyncSummary {
  readonly added: number;
  readonly updated: number;
  readonly skipped: number;
  readonly failed?: number;
  readonly errors?: readonly string[];
}

export type AnkiQuickSyncState =
  | { readonly kind: "idle"; readonly message: null }
  | { readonly kind: "syncing"; readonly message: null }
  | { readonly kind: "synced"; readonly message: string }
  | { readonly kind: "error"; readonly message: string };

export interface UseAnkiQuickSyncOptions {
  readonly scopeKey?: string;
  readonly disabled?: boolean;
}

export interface UseAnkiQuickSyncResult {
  readonly state: AnkiQuickSyncState;
  readonly sync: () => Promise<void>;
}

const IDLE_STATE: AnkiQuickSyncState = { kind: "idle", message: null };

export function useAnkiQuickSync(
  word: string,
  options: UseAnkiQuickSyncOptions = {},
): UseAnkiQuickSyncResult {
  const { scopeKey, disabled = false } = options;
  const wordLower = word.trim().toLowerCase();
  const [state, setState] = useState<AnkiQuickSyncState>(IDLE_STATE);

  useEffect(() => {
    setState(IDLE_STATE);
  }, [wordLower, scopeKey]);

  const sync = useCallback(async () => {
    if (disabled || !wordLower || !isTauriRuntime()) {
      return;
    }
    setState({ kind: "syncing", message: null });
    try {
      const summary = await invoke<AnkiSyncSummary>("sync_words_to_ankiconnect", {
        scope: { kind: "words", words: [wordLower] } satisfies AnkiSyncScope,
      });
      const failedCount = summary.failed ?? 0;
      if (failedCount > 0) {
        setState({
          kind: "error",
          message: summary.errors?.[0] ?? `同步失败（${failedCount} 条被拒绝）`,
        });
        return;
      }
      const message =
        summary.added > 0
          ? "已添加到 Anki"
          : summary.updated > 0
            ? "已更新 Anki 笔记"
            : "已同步到 Anki";
      setState({ kind: "synced", message });
    } catch (err) {
      setState({
        kind: "error",
        message: err instanceof Error ? err.message : String(err),
      });
    }
  }, [disabled, wordLower]);

  return { state, sync };
}
