import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { type FormEvent, useCallback, useEffect, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import type { ProviderConfig } from "../../domain/types.ts";
import type { DictStatus } from "../../domain/wordLookup.ts";
import { formatShortDictLabel, type ImportedDictRecord } from "../../hooks/useExtraDictTabs.tsx";
import { useHeuristicGlossMode } from "../../hooks/useHeuristicGlossMode.ts";
import { ErrorBanner } from "../ErrorBanner.tsx";

const PREF_WORD_LOOKUP_PROVIDER_ID = "word_lookup_provider_id";
const PREF_WORD_ESCALATION_PROVIDER_ID = "word_escalation_provider_id";
const OFFLINE_ONLY_SENTINEL = "__offline_only__";
const ESCALATION_DISABLED_SENTINEL = "__disabled__";

export interface MdxImportProgress {
  readonly stage: string;
  readonly message: string;
  readonly percent: number;
  readonly current: number;
  readonly total: number;
}

export interface WordSettingsTabProps {
  readonly providers: readonly ProviderConfig[];
  readonly isDragOver?: boolean;
  readonly onDictionariesChanged?: () => void;
}

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function WordSettingsTab({
  providers,
  isDragOver = false,
  onDictionariesChanged,
}: WordSettingsTabProps) {
  const [wordProviderId, setWordProviderId] = useState("");
  const [escalationProviderId, setEscalationProviderId] = useState("");
  const { enabled: heuristicGlossMode, setEnabled: setHeuristicGlossMode } =
    useHeuristicGlossMode();
  const [blacklistText, setBlacklistText] = useState("");
  const [dicts, setDicts] = useState<readonly ImportedDictRecord[]>([]);
  const [kaikkiStatus, setKaikkiStatus] = useState<DictStatus>({ kind: "missing" });
  const [importing, setImporting] = useState(false);
  const [progress, setProgress] = useState<MdxImportProgress | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [confirmingDictId, setConfirmingDictId] = useState<string | null>(null);

  const loadAll = useCallback(async () => {
    if (!isTauriRuntime()) {
      return;
    }
    setLoadError(null);
    try {
      const [prefs, bl, imported, kStatus] = await Promise.all([
        invoke<Record<string, string>>("get_app_preferences"),
        invoke<string[]>("get_privacy_blacklist"),
        invoke<ImportedDictRecord[]>("list_imported_dictionaries"),
        invoke<DictStatus>("get_kaikki_status"),
      ]);
      setWordProviderId(prefs[PREF_WORD_LOOKUP_PROVIDER_ID] ?? "");
      setEscalationProviderId(prefs[PREF_WORD_ESCALATION_PROVIDER_ID] ?? "");
      setBlacklistText(bl.join("\n"));
      setDicts(imported);
      setKaikkiStatus(kStatus);
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : String(err));
    }
  }, []);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    const unlisteners: Array<() => void> = [];

    void listen<MdxImportProgress>("dict://mdx-import-progress", (event) => {
      if (!active || !event.payload) {
        return;
      }
      const next = event.payload;
      setProgress(next);
      if (next.stage === "done") {
        setImporting(false);
        setError(null);
        setStatus(next.message);
        void loadAll();
        onDictionariesChanged?.();
      } else if (next.stage === "error") {
        setImporting(false);
        setStatus(null);
        setError(next.message);
      } else {
        setImporting(true);
        setError(null);
      }
    }).then((fn) => {
      if (active) {
        unlisteners.push(fn);
      } else {
        fn();
      }
    });

    void listen("dict://catalog-updated", () => {
      if (active) {
        void loadAll();
      }
    }).then((fn) => {
      if (active) {
        unlisteners.push(fn);
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      for (const fn of unlisteners) {
        fn();
      }
    };
  }, [loadAll, onDictionariesChanged]);

  const handleSaveWordProvider = async (nextId: string) => {
    setWordProviderId(nextId);
    setStatus(null);
    setError(null);
    if (!isTauriRuntime()) {
      return;
    }
    try {
      await invoke("set_app_preference", {
        key: PREF_WORD_LOOKUP_PROVIDER_ID,
        value: nextId,
      });
      setStatus("查词独立快模型已保存");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSaveEscalationProvider = async (nextId: string) => {
    setEscalationProviderId(nextId);
    setStatus(null);
    setError(null);
    if (!isTauriRuntime()) {
      return;
    }
    try {
      await invoke("set_app_preference", {
        key: PREF_WORD_ESCALATION_PROVIDER_ID,
        value: nextId,
      });
      setStatus("深度辨析强模型已保存");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleToggleHeuristicMode = async () => {
    const next = !heuristicGlossMode;
    setStatus(null);
    setError(null);
    try {
      await setHeuristicGlossMode(next);
      setStatus(next ? "已开启启发式释义模式" : "已关闭启发式释义模式");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSaveBlacklist = async (event: FormEvent) => {
    event.preventDefault();
    setStatus(null);
    setError(null);
    const apps = blacklistText
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const saved = await invoke<string[]>("set_privacy_blacklist", { apps });
      setBlacklistText(saved.join("\n"));
      setStatus(`已保存 ${saved.length} 个隐私黑名单应用`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handlePickFromFinder = async () => {
    if (!isTauriRuntime() || importing) {
      return;
    }
    setError(null);
    setStatus(null);
    try {
      const paths = await invoke<string[]>("pick_mdx_files");
      if (paths.length === 0) {
        return;
      }
      setImporting(true);
      setProgress({
        stage: "parsing-mdx",
        message: "正在准备导入词典…",
        percent: 2,
        current: 0,
        total: 0,
      });
      const imported = await invoke<ImportedDictRecord[]>("import_mdx_paths", { paths });
      setImporting(false);
      if (imported.length > 0) {
        const summary = imported.map((d) => `${d.title}（${d.entryCount} 词条）`).join("、");
        setStatus(`已安装 ${summary}`);
        await loadAll();
        onDictionariesChanged?.();
      }
    } catch (err) {
      setImporting(false);
      setProgress(null);
      setStatus(null);
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleToggleDict = async (dictId: string, enabled: boolean) => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      await invoke("set_imported_dictionary_enabled", { dictId, enabled });
      await loadAll();
      onDictionariesChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleRemoveDict = async (dictId: string) => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      await invoke("remove_imported_dictionary", { dictId });
      await loadAll();
      onDictionariesChanged?.();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="drawer-form" style={{ gap: "16px" }}>
      {status ? <div className="drawer-status">{status}</div> : null}
      {loadError ? (
        <ErrorBanner
          code="storage"
          message={loadError}
          prefix="加载词典设置失败"
          compact
          onRetry={() => void loadAll()}
        />
      ) : null}
      {error ? <div className="drawer-error">{error}</div> : null}

      <label className="drawer-field">
        <span>查词独立快模型（与句型分析模型解耦）</span>
        <select
          aria-label={UI_COPY.a11y.wordLookupFastModel}
          value={wordProviderId}
          onChange={(e) => void handleSaveWordProvider(e.target.value)}
        >
          <option value="">跟随句型分析当前模型</option>
          <option value={OFFLINE_ONLY_SENTINEL}>仅使用离线词典（不调用大模型）</option>
          {providers.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name} ({p.model})
            </option>
          ))}
        </select>
      </label>

      <label className="drawer-field">
        <span>深度辨析强模型（遇到习语 / 隐喻 / 复杂句法时手动点击升级）</span>
        <select
          aria-label={UI_COPY.a11y.wordEscalationDeepModel}
          value={escalationProviderId}
          onChange={(e) => void handleSaveEscalationProvider(e.target.value)}
        >
          <option value="">跟随句型分析强模型（默认）</option>
          <option value={ESCALATION_DISABLED_SENTINEL}>关闭深度辨析升级</option>
          {providers.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name} ({p.model})
            </option>
          ))}
        </select>
      </label>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">启发式释义模式（先英文提示，点击揭晓中文）</span>
          <span className="drawer-assistant-desc">
            优先展示语境英文释义提示，点击后再显示中文精讲，强化主动回忆
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={heuristicGlossMode}
          aria-label={UI_COPY.a11y.heuristicGlossMode}
          className={`app-btn${heuristicGlossMode ? " primary" : ""}`}
          onClick={() => void handleToggleHeuristicMode()}
        >
          {heuristicGlossMode ? "已开启" : "已关闭"}
        </button>
      </div>

      <div className="drawer-form" style={{ gap: "8px" }}>
        <span className="drawer-assistant-title">本地 MDict 词典导入 (.mdx / .mdd)</span>
        <div
          className={`mdx-dropzone${isDragOver ? " is-drag-over" : ""}`}
          aria-label={UI_COPY.a11y.mdictDropzone}
        >
          <div className="mdx-dropzone-title">
            {isDragOver ? "松手即可直接安装词典" : "拖入 .mdx / .mdd 文件到窗口即可安装"}
          </div>
          <div className="mdx-dropzone-sub">
            支持多选，自动匹配同目录同名 .mdd 样式与发音资源包
          </div>
          <button
            type="button"
            className="app-btn primary"
            disabled={importing}
            onClick={() => void handlePickFromFinder()}
          >
            {importing ? "正在安装词典…" : "从 Finder 选择词典文件"}
          </button>
        </div>

        {progress && progress.stage !== "error" ? (
          <div
            className="mdx-import-progress"
            role="progressbar"
            aria-label={UI_COPY.a11y.mdictImportProgress}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={progress.percent}
          >
            <div className="mdx-progress-header">
              <span>{progress.message}</span>
              <span className="mdx-progress-meta">
                {progress.total > 0
                  ? `${progress.current.toLocaleString()} / ${progress.total.toLocaleString()} · `
                  : ""}
                {progress.percent}%
              </span>
            </div>
            <div className="mdx-progress-track">
              <div
                className="mdx-progress-fill"
                style={{ width: `${Math.min(100, Math.max(0, progress.percent))}%` }}
              />
            </div>
          </div>
        ) : null}
      </div>

      {dicts.length > 0 ? (
        <div className="drawer-list">
          {dicts.map((d) => (
            <div key={d.id} className="vocab-item-row">
              <div className="drawer-item vocab-item-main">
                <span className="drawer-item-title">
                  <span>{formatShortDictLabel(d.title, d.mdxPath)}</span>
                  <span className="vocab-count-pill">
                    {d.entryCount} 词{d.mddPath ? " · 含资源包" : ""}
                  </span>
                </span>
                <span className="drawer-item-meta">{d.mdxPath}</span>
              </div>
              <button
                type="button"
                className={`app-btn${d.enabled ? " primary" : ""}`}
                aria-label={UI_COPY.a11y.toggleDictionary(d.title)}
                onClick={() => void handleToggleDict(d.id, !d.enabled)}
              >
                {d.enabled ? "已启用" : "已停用"}
              </button>
              {confirmingDictId === d.id ? (
                <div className="dict-confirm-actions">
                  <button
                    type="button"
                    className="dict-confirm-btn"
                    onClick={() => {
                      setConfirmingDictId(null);
                      void handleRemoveDict(d.id);
                    }}
                  >
                    确认移除？
                  </button>
                  <button
                    type="button"
                    className="app-btn"
                    onClick={() => setConfirmingDictId(null)}
                  >
                    取消
                  </button>
                </div>
              ) : (
                <button
                  type="button"
                  className="vocab-delete-btn"
                  aria-label={UI_COPY.a11y.removeDictionary(d.title)}
                  onClick={() => setConfirmingDictId(d.id)}
                >
                  ×
                </button>
              )}
            </div>
          ))}
        </div>
      ) : null}

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">Kaikki / Wiktionary 离线词库</span>
          <span className="drawer-assistant-desc">
            {kaikkiStatus.kind === "ready"
              ? `已安装（${kaikkiStatus.entryCount.toLocaleString()} 词条）`
              : "未安装（可用 scripts/build-kaikki.py 构建并放入应用 dict 目录）"}
          </span>
        </div>
        <span className="vocab-count-pill">
          {kaikkiStatus.kind === "ready" ? "已就绪" : "可选"}
        </span>
      </div>

      <form className="drawer-form" onSubmit={(e) => void handleSaveBlacklist(e)}>
        <label className="drawer-field">
          <span>隐私应用黑名单（每行一个应用名或 Bundle ID，划词自动熔断）</span>
          <textarea
            rows={5}
            value={blacklistText}
            onChange={(e) => setBlacklistText(e.target.value)}
            aria-label={UI_COPY.a11y.privacyBlacklistApps}
          />
        </label>
        <button type="submit" className="app-btn">
          保存隐私黑名单
        </button>
      </form>
    </div>
  );
}
