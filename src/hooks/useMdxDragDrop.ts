import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useState } from "react";
import type { MdxImportProgress } from "../components/SettingsDrawer/WordSettingsTab.tsx";
import { isTauriRuntime } from "../domain/windowAppearance.ts";

export interface MdxDragDropState {
  readonly isDragOver: boolean;
  readonly globalImportProgress: MdxImportProgress | null;
}

export function useMdxDragDrop(): MdxDragDropState {
  const [isDragOver, setIsDragOver] = useState(false);
  const [globalImportProgress, setGlobalImportProgress] = useState<MdxImportProgress | null>(null);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    let unlistenDrop: (() => void) | null = null;
    let unlistenProgress: (() => void) | null = null;
    let hideTimer: number | null = null;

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
            if (mdxRelated.length === 0) {
              return;
            }
            setGlobalImportProgress({
              stage: "parsing-mdx",
              message: "正在准备安装拖入的 MDict 词典…",
              percent: 2,
              current: 0,
              total: 0,
            });
            void invoke("import_mdx_paths", { paths: mdxRelated }).catch((err) => {
              if (!active) {
                return;
              }
              setGlobalImportProgress({
                stage: "error",
                message: err instanceof Error ? err.message : String(err),
                percent: 0,
                current: 0,
                total: 0,
              });
            });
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

    void listen<MdxImportProgress>("dict://mdx-import-progress", (event) => {
      if (!active || !event.payload) {
        return;
      }
      setGlobalImportProgress(event.payload);
      if (hideTimer !== null) {
        window.clearTimeout(hideTimer);
        hideTimer = null;
      }
      if (event.payload.stage === "done" || event.payload.stage === "error") {
        hideTimer = window.setTimeout(() => {
          if (active) {
            setGlobalImportProgress(null);
          }
        }, 3500);
      }
    }).then((fn) => {
      if (active) {
        unlistenProgress = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      unlistenDrop?.();
      unlistenProgress?.();
      if (hideTimer !== null) {
        window.clearTimeout(hideTimer);
      }
    };
  }, []);

  return { isDragOver, globalImportProgress };
}
