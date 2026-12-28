import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { type FormEvent, type ReactNode, useEffect, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import {
  type ActionId,
  type CardId,
  type CardTheme,
  type CustomAction,
  type ProviderConfig,
  type ProviderId,
  isActionId,
} from "../../domain/types.ts";
import type { WordLookupEntry } from "../../domain/wordLookup.ts";
import { GeneralTab } from "./GeneralTab.tsx";
import { ProvidersTab } from "./ProvidersTab.tsx";
import { VocabTab } from "./VocabTab.tsx";
import { WordSettingsTab } from "./WordSettingsTab.tsx";
import {
  DEFAULT_WINDOW_MATERIAL,
  type GlassWindowMaterial,
  MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY,
  type MainWindowSizePreset,
  type WindowMaterial,
  isMainWindowSizePreset,
  isTauriRuntime,
  persistStoredMainWindowSizePreset,
  readStoredMainWindowSizePreset,
} from "../../domain/windowAppearance.ts";
import "./SettingsDrawer.css";

export interface HistoryEntry {
  readonly id: CardId;
  readonly sourceText: string;
  readonly providerId: ProviderId;
  readonly actionId: ActionId;
  readonly rawJson: string;
  readonly latencyMs: number;
  readonly createdAt: number;
}

export interface SettingsDrawerProps {
  readonly isOpen: boolean;
  readonly standalone?: boolean;
  readonly theme: CardTheme;
  readonly windowMaterial?: WindowMaterial;
  readonly onChangeWindowMaterial?: (material: WindowMaterial) => void;
  readonly providers: readonly ProviderConfig[];
  readonly selectedProviderId?: ProviderId | null;
  readonly configuredKeyRefs: readonly string[];
  readonly actions: readonly CustomAction[];
  readonly history: readonly HistoryEntry[];
  readonly wordLookups?: readonly WordLookupEntry[];
  readonly isDragOver?: boolean;
  readonly topBanner?: ReactNode;
  readonly lastFailingSentence?: string | null;
  readonly onClose: () => void;
  readonly onSaveProvider: (config: ProviderConfig, apiKey?: string) => Promise<void>;
  readonly onSaveAction: (action: CustomAction) => Promise<void>;
  readonly onSelectHistory: (entry: HistoryEntry) => void;
  readonly onRefreshHistory: () => Promise<void>;
  readonly onSelectWordLookup?: (entry: WordLookupEntry) => void;
  readonly onRefreshWordLookups?: () => Promise<void>;
  readonly onDeleteWordLookup?: (id: string) => Promise<void>;
}

export type SettingsTab = "general" | "providers" | "actions" | "history" | "vocab" | "word-settings";
type RenderMode = CustomAction["renderMode"];

interface ActionDraft {
  readonly id: string;
  readonly name: string;
  readonly systemPrompt: string;
  readonly isBuiltIn: boolean;
  readonly renderMode: RenderMode;
  readonly htmlTemplate: string;
  readonly cssTemplate: string;
}

function parsePreferenceUpdate(raw: unknown): { key: string; value: string } | null {
  if (typeof raw !== "object" || raw === null) {
    return null;
  }
  if ("key" in raw && "value" in raw && typeof raw.key === "string" && typeof raw.value === "string") {
    return { key: raw.key, value: raw.value };
  }
  return null;
}

interface ParsedSelectionAssistantStatus {
  readonly popupEnabled: boolean;
  readonly accessibilityTrusted: boolean | null;
  readonly eventTapActive: boolean | null;
}

function parseSelectionAssistantStatus(raw: unknown): ParsedSelectionAssistantStatus | null {
  if (typeof raw === "boolean") {
    return { popupEnabled: raw, accessibilityTrusted: null, eventTapActive: null };
  }
  if (typeof raw === "object" && raw !== null) {
    const popupEnabled =
      "popupEnabled" in raw && typeof raw.popupEnabled === "boolean"
        ? raw.popupEnabled
        : "enabled" in raw && typeof raw.enabled === "boolean"
          ? raw.enabled
          : null;
    if (popupEnabled === null) {
      return null;
    }
    const accessibilityTrusted =
      "accessibilityTrusted" in raw && typeof raw.accessibilityTrusted === "boolean"
        ? raw.accessibilityTrusted
        : null;
    const eventTapActive =
      "eventTapActive" in raw && typeof raw.eventTapActive === "boolean"
        ? raw.eventTapActive
        : null;
    return { popupEnabled, accessibilityTrusted, eventTapActive };
  }
  return null;
}

function actionToDraft(action: CustomAction): ActionDraft {
  return {
    id: action.id,
    name: action.name,
    systemPrompt: action.systemPrompt,
    isBuiltIn: action.isBuiltIn,
    renderMode: action.renderMode,
    htmlTemplate: action.htmlTemplate ?? "",
    cssTemplate: action.cssTemplate ?? "",
  };
}

function newActionDraft(): ActionDraft {
  return {
    id: `act-custom-${Date.now()}`,
    name: "",
    systemPrompt: "Provide a concise grammatical explanation in Simplified Chinese.",
    isBuiltIn: false,
    renderMode: "custom-html",
    htmlTemplate:
      '<div class="custom-card"><h4>{{sourceText}}</h4><div>{{content}}</div></div>',
    cssTemplate:
      ".custom-card { padding: 14px; border-radius: 10px; line-height: 1.6; }\n.custom-card h4 { margin: 0 0 8px; font-size: 14px; }",
  };
}

function formatTimestamp(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "";
  }
  return new Date(ms).toLocaleString();
}

export function SettingsDrawer({
  isOpen,
  standalone = false,
  theme,
  windowMaterial = DEFAULT_WINDOW_MATERIAL,
  onChangeWindowMaterial,
  providers,
  selectedProviderId = null,
  configuredKeyRefs,
  actions,
  history,
  wordLookups = [],
  isDragOver = false,
  topBanner,
  lastFailingSentence,
  onClose,
  onSaveProvider,
  onSaveAction,
  onSelectHistory,
  onRefreshHistory,
  onSelectWordLookup,
  onRefreshWordLookups,
  onDeleteWordLookup,
}: SettingsDrawerProps) {
  const [tab, setTab] = useState<SettingsTab>("providers");
  const [actionDraft, setActionDraft] = useState<ActionDraft>(() =>
    actions[0] ? actionToDraft(actions[0]) : newActionDraft(),
  );
  const [actionDirty, setActionDirty] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [selectionPopupEnabled, setSelectionPopupEnabled] = useState(true);
  const [accessibilityTrusted, setAccessibilityTrusted] = useState<boolean | null>(null);
  const [eventTapActive, setEventTapActive] = useState<boolean | null>(null);
  const [mainWindowSizePreset, setMainWindowSizePreset] = useState<MainWindowSizePreset>(
    readStoredMainWindowSizePreset,
  );
  const [lastGlassMaterial, setLastGlassMaterial] = useState<GlassWindowMaterial>(
    windowMaterial === "solid" ? "popover" : windowMaterial,
  );

  useEffect(() => {
    if (windowMaterial !== "solid") {
      setLastGlassMaterial(windowMaterial);
    }
  }, [windowMaterial]);

  useEffect(() => {
    if (actionDirty) {
      return;
    }
    setActionDraft((prev) => {
      const matched = actions.find((a) => a.id === prev.id) ?? actions[0];
      return matched ? actionToDraft(matched) : prev;
    });
  }, [actions, actionDirty]);

  useEffect(() => {
    if (!isOpen) {
      setActionDirty(false);
      return undefined;
    }
    setStatusMessage(null);
    setErrorMessage(null);
    if (!isTauriRuntime()) {
      setMainWindowSizePreset(readStoredMainWindowSizePreset());
      const onStorage = (event: StorageEvent) => {
        if (
          event.key === MAIN_WINDOW_SIZE_PRESET_STORAGE_KEY &&
          isMainWindowSizePreset(event.newValue)
        ) {
          setMainWindowSizePreset(event.newValue);
        }
      };
      window.addEventListener("storage", onStorage);
      return () => window.removeEventListener("storage", onStorage);
    }
    let active = true;
    let unlistenStatus: (() => void) | null = null;
    let unlistenPreferences: (() => void) | null = null;
    const applyAssistantStatus = (raw: unknown) => {
      const parsed = parseSelectionAssistantStatus(raw);
      if (parsed === null) {
        return;
      }
      setSelectionPopupEnabled(parsed.popupEnabled);
      if (parsed.accessibilityTrusted !== null) {
        setAccessibilityTrusted(parsed.accessibilityTrusted);
      }
      if (parsed.eventTapActive !== null) {
        setEventTapActive(parsed.eventTapActive);
      }
    };
    const refreshAssistantStatus = () => {
      void invoke<unknown>("get_selection_assistant_status")
        .then((raw) => {
          if (active) {
            applyAssistantStatus(raw);
          }
        })
        .catch(() => {});
    };
    refreshAssistantStatus();
    const onWindowFocus = () => {
      refreshAssistantStatus();
    };
    window.addEventListener("focus", onWindowFocus);
    void invoke<unknown>("get_main_window_size_preset")
      .then((raw) => {
        if (!active) {
          return;
        }
        if (isMainWindowSizePreset(raw)) {
          setMainWindowSizePreset(raw);
          persistStoredMainWindowSizePreset(raw);
        }
      })
      .catch(() => {});
    void listen<unknown>("assistant://status", (event) => {
      applyAssistantStatus(event.payload);
    })
      .then((fn) => {
        if (active) {
          unlistenStatus = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});
    void listen<unknown>("preferences://updated", (event) => {
      const parsed = parsePreferenceUpdate(event.payload);
      if (
        parsed &&
        parsed.key === "main_window_size_preset" &&
        isMainWindowSizePreset(parsed.value)
      ) {
        setMainWindowSizePreset(parsed.value);
        persistStoredMainWindowSizePreset(parsed.value);
        return;
      }
      if (!parsed) {
        void invoke<unknown>("get_main_window_size_preset")
          .then((raw) => {
            if (active && isMainWindowSizePreset(raw)) {
              setMainWindowSizePreset(raw);
              persistStoredMainWindowSizePreset(raw);
            }
          })
          .catch(() => {});
      }
    })
      .then((fn) => {
        if (active) {
          unlistenPreferences = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});
    return () => {
      active = false;
      window.removeEventListener("focus", onWindowFocus);
      unlistenStatus?.();
      unlistenPreferences?.();
    };
  }, [isOpen, tab]);

  if (!isOpen) {
    return null;
  }

  const handleToggleSelectionPopup = async () => {
    const next = !selectionPopupEnabled;
    setSelectionPopupEnabled(next);
    if (isTauriRuntime()) {
      try {
        const raw = await invoke<unknown>("set_selection_popup_enabled", { enabled: next });
        const parsed = parseSelectionAssistantStatus(raw);
        if (parsed !== null) {
          setSelectionPopupEnabled(parsed.popupEnabled);
          if (parsed.accessibilityTrusted !== null) {
            setAccessibilityTrusted(parsed.accessibilityTrusted);
          }
          if (parsed.eventTapActive !== null) {
            setEventTapActive(parsed.eventTapActive);
          }
        }
      } catch {
        setSelectionPopupEnabled(!next);
      }
    }
  };

  const handleOpenPrivacySettings = async () => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      await invoke("open_macos_privacy_settings");
    } catch {
      // ignore on unsupported platforms
    }
  };

  const handleRefreshAssistantStatus = async () => {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const raw = await invoke<unknown>("get_selection_assistant_status");
      const parsed = parseSelectionAssistantStatus(raw);
      if (parsed !== null) {
        setSelectionPopupEnabled(parsed.popupEnabled);
        if (parsed.accessibilityTrusted !== null) {
          setAccessibilityTrusted(parsed.accessibilityTrusted);
        }
        if (parsed.eventTapActive !== null) {
          setEventTapActive(parsed.eventTapActive);
        }
      }
    } catch {
      // ignore transient status read failures
    }
  };

  const handleSelectMainWindowSizePreset = async (preset: MainWindowSizePreset) => {
    const prev = mainWindowSizePreset;
    setMainWindowSizePreset(preset);
    persistStoredMainWindowSizePreset(preset);
    if (isTauriRuntime()) {
      try {
        const saved = await invoke<unknown>("set_main_window_size_preset", { preset });
        if (isMainWindowSizePreset(saved)) {
          setMainWindowSizePreset(saved);
          persistStoredMainWindowSizePreset(saved);
        }
      } catch {
        setMainWindowSizePreset(prev);
        persistStoredMainWindowSizePreset(prev);
      }
    }
  };

  const handleActionSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setErrorMessage(null);
    setStatusMessage(null);

    const id = actionDraft.id.trim();
    if (!isActionId(id)) {
      setErrorMessage(UI_COPY.actionIdRequired);
      return;
    }

    const name = actionDraft.name.trim();
    if (!name) {
      setErrorMessage(UI_COPY.actionNameRequired);
      return;
    }

    const action: CustomAction = {
      id,
      name,
      systemPrompt: actionDraft.systemPrompt,
      isBuiltIn: actionDraft.isBuiltIn,
      renderMode: actionDraft.renderMode,
      htmlTemplate:
        actionDraft.renderMode === "custom-html" && actionDraft.htmlTemplate.trim().length > 0
          ? actionDraft.htmlTemplate
          : null,
      cssTemplate:
        actionDraft.renderMode === "custom-html" && actionDraft.cssTemplate.trim().length > 0
          ? actionDraft.cssTemplate
          : null,
    };

    setSaving(true);
    try {
      await onSaveAction(action);
      setActionDirty(false);
      setStatusMessage(`${UI_COPY.actionSavedPrefix}“${name}”。`);
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const panel = (
    <aside className={`drawer-panel${standalone ? " is-standalone" : ""}`}>
      <header className="drawer-header" data-tauri-drag-region={standalone ? "" : undefined}>
        <h2 data-tauri-drag-region={standalone ? "" : undefined}>{UI_COPY.settingsTitle}</h2>
        {standalone ? null : (
          <button type="button" className="app-btn" onClick={onClose}>
            {UI_COPY.close}
          </button>
        )}
      </header>

        <nav className="drawer-tabs" aria-label={UI_COPY.a11y.settingsSections}>
          <button
            type="button"
            className={`app-btn${tab === "general" ? " primary" : ""}`}
            onClick={() => setTab("general")}
          >
            {UI_COPY.tabGeneral}
          </button>
          <button
            type="button"
            className={`app-btn${tab === "providers" ? " primary" : ""}`}
            onClick={() => setTab("providers")}
          >
            {UI_COPY.tabProviders} ({providers.length})
          </button>
          <button
            type="button"
            className={`app-btn${tab === "actions" ? " primary" : ""}`}
            onClick={() => setTab("actions")}
          >
            {UI_COPY.tabActions} ({actions.length})
          </button>
          <button
            type="button"
            className={`app-btn${tab === "history" ? " primary" : ""}`}
            onClick={() => {
              setTab("history");
              void onRefreshHistory();
            }}
          >
            {UI_COPY.tabHistory} ({history.length})
          </button>
          <button
            type="button"
            className={`app-btn${tab === "vocab" ? " primary" : ""}`}
            onClick={() => {
              setTab("vocab");
              void onRefreshWordLookups?.();
            }}
          >
            {UI_COPY.tabVocab} ({wordLookups.length})
          </button>
          <button
            type="button"
            className={`app-btn${tab === "word-settings" ? " primary" : ""}`}
            onClick={() => setTab("word-settings")}
          >
            {UI_COPY.tabWordSettings}
          </button>
        </nav>

        <div className="drawer-body">
          {topBanner ? <div style={{ marginBottom: "10px", flexShrink: 0 }}>{topBanner}</div> : null}
          {tab === "general" ? (
            <GeneralTab
              selectionPopupEnabled={selectionPopupEnabled}
              accessibilityTrusted={accessibilityTrusted}
              eventTapActive={eventTapActive}
              onToggleSelectionPopup={handleToggleSelectionPopup}
              onOpenPrivacySettings={handleOpenPrivacySettings}
              onRefreshAssistantStatus={handleRefreshAssistantStatus}
              windowMaterial={windowMaterial}
              lastGlassMaterial={lastGlassMaterial}
              onChangeWindowMaterial={onChangeWindowMaterial}
              mainWindowSizePreset={mainWindowSizePreset}
              onSelectMainWindowSizePreset={handleSelectMainWindowSizePreset}
              lastFailingSentence={lastFailingSentence}
            />
          ) : null}

          <div hidden={tab !== "providers"} style={tab === "providers" ? { display: "contents" } : undefined}>
            <ProvidersTab
              providers={providers}
              configuredKeyRefs={configuredKeyRefs}
              onSaveProvider={onSaveProvider}
            />
          </div>

          {tab === "actions" ? (
            <>
              <div className="drawer-list">
                {actions.map((action) => (
                  <button
                    key={action.id}
                    type="button"
                    className={`drawer-item${actionDraft.id === action.id ? " active" : ""}`}
                    onClick={() => {
                      setActionDraft(actionToDraft(action));
                      setActionDirty(false);
                      setStatusMessage(null);
                      setErrorMessage(null);
                    }}
                  >
                    <span className="drawer-item-title">
                      <span>{action.name}</span>
                      <span>{action.renderMode}</span>
                    </span>
                    <span className="drawer-item-meta">{action.systemPrompt}</span>
                  </button>
                ))}
                <button
                  type="button"
                  className="app-btn"
                  onClick={() => {
                    setActionDraft(newActionDraft());
                    setActionDirty(true);
                  }}
                >
                  {UI_COPY.addCustomAction}
                </button>
              </div>

              <form className="drawer-form" onSubmit={(e) => void handleActionSubmit(e)}>
                <label className="drawer-field">
                  {UI_COPY.actionName}
                  <input
                    type="text"
                    value={actionDraft.name}
                    onChange={(e) => {
                      setActionDirty(true);
                      setActionDraft((prev) => ({ ...prev, name: e.target.value }));
                    }}
                    placeholder={UI_COPY.actionNamePlaceholder}
                  />
                </label>

                <label className="drawer-field">
                  {UI_COPY.renderMode}
                  <select
                    value={actionDraft.renderMode}
                    onChange={(e) => {
                      const nextMode = e.target.value;
                      if (nextMode === "unified-3layer" || nextMode === "custom-html") {
                        setActionDirty(true);
                        setActionDraft((prev) => ({ ...prev, renderMode: nextMode }));
                      }
                    }}
                  >
                    <option value="unified-3layer">{UI_COPY.renderModeUnified}</option>
                    <option value="custom-html">{UI_COPY.renderModeCustomHtml}</option>
                  </select>
                </label>

                <label className="drawer-field">
                  {UI_COPY.systemPrompt}
                  <textarea
                    value={actionDraft.systemPrompt}
                    onChange={(e) => {
                      setActionDirty(true);
                      setActionDraft((prev) => ({ ...prev, systemPrompt: e.target.value }));
                    }}
                  />
                </label>

                {actionDraft.renderMode === "custom-html" ? (
                  <>
                    <label className="drawer-field">
                      {UI_COPY.htmlTemplateLabel}
                      <textarea
                        value={actionDraft.htmlTemplate}
                        onChange={(e) => {
                          setActionDirty(true);
                          setActionDraft((prev) => ({ ...prev, htmlTemplate: e.target.value }));
                        }}
                      />
                    </label>
                    <label className="drawer-field">
                      {UI_COPY.cssTemplateLabel}
                      <textarea
                        value={actionDraft.cssTemplate}
                        onChange={(e) => {
                          setActionDirty(true);
                          setActionDraft((prev) => ({ ...prev, cssTemplate: e.target.value }));
                        }}
                      />
                    </label>
                  </>
                ) : null}

                {statusMessage ? <div className="drawer-status">{statusMessage}</div> : null}
                {errorMessage ? <div className="drawer-error">{errorMessage}</div> : null}

                <button type="submit" className="app-btn primary" disabled={saving}>
                  {saving ? UI_COPY.saving : UI_COPY.saveAction}
                </button>
              </form>
            </>
          ) : null}

          {tab === "history" ? (
            <div className="drawer-list">
              {history.length === 0 ? (
                <div className="empty-state">{UI_COPY.noSavedAnalyses}</div>
              ) : (
                history.map((entry) => (
                  <button
                    key={entry.id}
                    type="button"
                    className="drawer-item"
                    onClick={() => {
                      onSelectHistory(entry);
                      onClose();
                    }}
                  >
                    <span className="drawer-item-title">
                      <span>{entry.sourceText}</span>
                    </span>
                    <span className="drawer-item-meta">
                      {entry.latencyMs}ms · {formatTimestamp(entry.createdAt)}
                    </span>
                  </button>
                ))
              )}
            </div>
          ) : null}

          {tab === "vocab" ? (
            <VocabTab
              wordLookups={wordLookups}
              providers={providers}
              selectedProviderId={selectedProviderId}
              formatTimestamp={formatTimestamp}
              onSelectWordLookup={onSelectWordLookup}
              onDeleteWordLookup={onDeleteWordLookup}
              onClose={onClose}
            />
          ) : null}

          {tab === "word-settings" ? (
            <WordSettingsTab providers={providers} isDragOver={isDragOver} />
          ) : null}
        </div>
      </aside>
  );

  if (standalone) {
    return (
      <div className="settings-standalone-root" data-card-theme={theme} aria-label={UI_COPY.a11y.settingsDialog}>
        {panel}
      </div>
    );
  }

  return (
    <div
      className="drawer-backdrop"
      data-card-theme={theme}
      role="dialog"
      aria-modal="true"
      aria-label={UI_COPY.a11y.settingsDialog}
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      {panel}
    </div>
  );
}
