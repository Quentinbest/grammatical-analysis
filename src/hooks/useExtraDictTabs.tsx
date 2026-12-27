import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { MdictEntryView } from "../components/MdictEntryView/index.ts";
import type { WordDictTabItem } from "../components/WordLookupCard/index.ts";
import type { CardTheme } from "../domain/themes.ts";
import type { DictStatus } from "../domain/wordLookup.ts";

export interface ImportedDictRecord {
  readonly id: string;
  readonly kind: string;
  readonly title: string;
  readonly mdxPath: string;
  readonly mddPath: string | null;
  readonly idxPath: string;
  readonly entryCount: number;
  readonly enabled: boolean;
  readonly sortOrder: number;
  readonly createdAt: number;
}

export interface MdictEntryPayload {
  readonly dictId: string;
  readonly headword: string;
  readonly html: string;
}

export interface KaikkiSense {
  readonly pos: string;
  readonly gloss: string;
  readonly examples: readonly string[];
  readonly synonyms: readonly string[];
}

export interface KaikkiDictEntry {
  readonly word: string;
  readonly ipa: string;
  readonly etymology: string;
  readonly senses: readonly KaikkiSense[];
}

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function formatShortDictLabel(title: string, mdxPath?: string): string {
  const trimmedTitle = title.trim();
  const isPlaceholder =
    trimmedTitle.length === 0 ||
    trimmedTitle.toLowerCase() === "title (no html code allowed)";
  const baseName =
    mdxPath
      ?.split(/[/\\]/)
      .pop()
      ?.replace(/\.mdx$/i, "")
      .trim() ?? "";
  const raw = isPlaceholder && baseName ? baseName : trimmedTitle || baseName || "词典";

  if (/vocabulary\.com/i.test(raw)) {
    return "Vocabulary";
  }
  const oxZh = /牛津高阶.*?(?:第(\d+)版|(\d+))/.exec(raw);
  if (oxZh) {
    return `牛津高阶${oxZh[1] ?? oxZh[2] ?? ""}`;
  }
  const oald = /oxford\s+advanced.*?(\d+)/i.exec(raw);
  if (oald) {
    return `OALD ${oald[1]}`;
  }
  if (/longman|朗文/i.test(raw)) {
    return /朗文/.test(raw) ? "朗文" : "LDOCE";
  }
  if (/collins|柯林斯/i.test(raw)) {
    return /柯林斯/.test(raw) ? "柯林斯" : "Collins";
  }
  if (/merriam[- ]webster|韦氏/i.test(raw)) {
    return /韦氏/.test(raw) ? "韦氏" : "Merriam-Webster";
  }
  if (/cambridge|剑桥/i.test(raw)) {
    return /剑桥/.test(raw) ? "剑桥" : "Cambridge";
  }

  const withoutExt = raw.replace(/\.mdx$/i, "").trim();
  const cleaned = withoutExt
    .replace(/\.com\b/gi, "")
    .replace(/\bdictionary\b/gi, "")
    .replace(/英汉双解词典|英汉词典|词典/g, "")
    .replace(/[()（）]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  const label = cleaned || withoutExt || raw;
  return label.length > 12 ? `${label.slice(0, 12)}…` : label;
}

export interface UseExtraDictTabsArgs {
  readonly word: string | null;
  readonly theme: CardTheme;
  readonly onNavigateWord: (nextWord: string) => void;
}

type MdxCacheEntry =
  | { readonly kind: "hit"; readonly entry: MdictEntryPayload }
  | { readonly kind: "miss" }
  | { readonly kind: "error"; readonly message: string };

export function useExtraDictTabs({
  word,
  theme,
  onNavigateWord,
}: UseExtraDictTabsArgs) {
  const [importedDicts, setImportedDicts] = useState<readonly ImportedDictRecord[]>([]);
  const [kaikkiStatus, setKaikkiStatus] = useState<DictStatus>({ kind: "missing" });
  const [activeTabId, setActiveTabId] = useState("ecdict");
  const [mdxCache, setMdxCache] = useState<Readonly<Record<string, MdxCacheEntry>>>({});
  const [kaikkiCache, setKaikkiCache] = useState<Readonly<Record<string, KaikkiDictEntry | null>>>(
    {},
  );
  const [loadingTabKey, setLoadingTabKey] = useState<string | null>(null);
  const catalogEpochRef = useRef(0);
  const inFlightMdxKeysRef = useRef<Set<string>>(new Set());

  const refreshDictionaries = useCallback(async () => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const [dicts, kStatus] = await Promise.all([
        invoke<ImportedDictRecord[]>("list_imported_dictionaries"),
        invoke<DictStatus>("get_kaikki_status"),
      ]);
      const enabledDicts = dicts.filter((d) => d.enabled);
      setImportedDicts(enabledDicts);
      setKaikkiStatus(kStatus);
      setActiveTabId((cur) => {
        if (cur.startsWith("mdx:")) {
          const dictId = cur.slice("mdx:".length);
          if (!enabledDicts.some((d) => d.id === dictId)) {
            return "ecdict";
          }
        }
        return cur;
      });
    } catch {}
  }, []);

  useEffect(() => {
    void refreshDictionaries();
    if (!isTauriRuntime()) {
      return;
    }
    let active = true;
    let unlisten: (() => void) | null = null;
    void listen("dict://catalog-updated", () => {
      if (!active) {
        return;
      }
      catalogEpochRef.current += 1;
      inFlightMdxKeysRef.current.clear();
      void refreshDictionaries().finally(() => {
        if (active) {
          setMdxCache({});
        }
      });
    }).then((fn) => {
      if (active) {
        unlisten = fn;
      } else {
        fn();
      }
    });
    return () => {
      active = false;
      unlisten?.();
    };
  }, [refreshDictionaries]);

  const loadTabContent = useCallback(
    async (tabId: string, targetWord: string, forceRetry = false) => {
      if (!isTauriRuntime() || !targetWord.trim()) {
        return;
      }
      const cacheKey = `${tabId}::${targetWord.toLowerCase()}`;
      if (tabId === "kaikki") {
        if (cacheKey in kaikkiCache) {
          return;
        }
        setLoadingTabKey(cacheKey);
        try {
          const hit = await invoke<KaikkiDictEntry | null>("lookup_kaikki_word", {
            word: targetWord,
          });
          setKaikkiCache((prev) => ({ ...prev, [cacheKey]: hit }));
        } catch {
          setKaikkiCache((prev) => ({ ...prev, [cacheKey]: null }));
        } finally {
          setLoadingTabKey((cur) => (cur === cacheKey ? null : cur));
        }
        return;
      }

      if (tabId.startsWith("mdx:")) {
        const existing = mdxCache[cacheKey];
        if (existing && (existing.kind !== "error" || !forceRetry)) {
          return;
        }
        if (inFlightMdxKeysRef.current.has(cacheKey)) {
          return;
        }
        const dictId = tabId.slice("mdx:".length);
        const epoch = catalogEpochRef.current;
        inFlightMdxKeysRef.current.add(cacheKey);
        setLoadingTabKey(cacheKey);
        try {
          const hit = await invoke<MdictEntryPayload | null>("lookup_mdx_entry", {
            dictId,
            word: targetWord,
          });
          if (catalogEpochRef.current !== epoch) {
            return;
          }
          setMdxCache((prev) => ({
            ...prev,
            [cacheKey]: hit ? { kind: "hit", entry: hit } : { kind: "miss" },
          }));
        } catch (err) {
          if (catalogEpochRef.current !== epoch) {
            return;
          }
          const message =
            typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
          setMdxCache((prev) => ({ ...prev, [cacheKey]: { kind: "error", message } }));
        } finally {
          inFlightMdxKeysRef.current.delete(cacheKey);
          setLoadingTabKey((cur) => (cur === cacheKey ? null : cur));
        }
      }
    },
    [kaikkiCache, mdxCache],
  );

  useEffect(() => {
    if (word && activeTabId !== "ecdict") {
      void loadTabContent(activeTabId, word);
    }
  }, [activeTabId, loadTabContent, word]);

  const extraDictTabs: WordDictTabItem[] = [
    ...(kaikkiStatus.kind === "ready" ? [{ id: "kaikki", label: "Wiktionary" }] : []),
    ...importedDicts.map((d) => ({
      id: `mdx:${d.id}`,
      label: formatShortDictLabel(d.title, d.mdxPath),
    })),
  ];

  const handleSelectTab = useCallback(
    (tabId: string) => {
      setActiveTabId(tabId);
      if (word && tabId !== "ecdict") {
        void loadTabContent(tabId, word, true);
      }
    },
    [loadTabContent, word],
  );

  const renderExtraDictTab = useCallback(
    (tabId: string): ReactNode => {
      if (!word) {
        return null;
      }
      const cacheKey = `${tabId}::${word.toLowerCase()}`;
      if (loadingTabKey === cacheKey) {
        return <p className="word-offline-empty">正在读取词条…</p>;
      }
      if (tabId === "kaikki") {
        const entry = kaikkiCache[cacheKey];
        if (!entry) {
          return <p className="word-offline-empty">Wiktionary 词库未收录该词条。</p>;
        }
        return (
          <div className="word-ecdict-body">
            {entry.ipa ? <div className="word-phonetic">{entry.ipa}</div> : null}
            {entry.etymology ? <p className="word-offline-empty">{entry.etymology}</p> : null}
            <div className="word-pos-table">
              {entry.senses.map((sense, idx) => (
                <div key={idx} className="word-pos-row">
                  <span className="word-pos-col">{sense.pos || "·"}</span>{" "}
                  <div className="word-pos-content">
                    <div className="word-pos-senses">{sense.gloss}</div>
                    {sense.examples.length > 0 ? (
                      <ul className="word-en-def-list">
                        {sense.examples.map((ex, i) => (
                          <li key={i}>{ex}</li>
                        ))}
                      </ul>
                    ) : null}
                  </div>
                </div>
              ))}
            </div>
          </div>
        );
      }
      if (tabId.startsWith("mdx:")) {
        const cached = mdxCache[cacheKey];
        if (!cached || cached.kind === "miss") {
          return <p className="word-offline-empty">该 .mdx 词典未收录此词条。</p>;
        }
        if (cached.kind === "error") {
          return (
            <p className="word-offline-empty" role="alert">
              词典加载失败：{cached.message}（若文件已移动或删除，请在设置 → 词典与隐私中移除后重新导入。）
            </p>
          );
        }
        return (
          <MdictEntryView
            dictId={cached.entry.dictId}
            html={cached.entry.html}
            theme={theme}
            onNavigateEntry={onNavigateWord}
          />
        );
      }
      return null;
    },
    [kaikkiCache, loadingTabKey, mdxCache, onNavigateWord, theme, word],
  );

  return {
    extraDictTabs,
    activeTabId,
    handleSelectTab,
    renderExtraDictTab,
    refreshDictionaries,
  };
}
