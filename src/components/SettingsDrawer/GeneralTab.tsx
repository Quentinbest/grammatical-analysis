import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { UI_COPY } from "../../domain/copy.ts";
import {
  type TtsAccent,
  readStoredTtsAccent,
  speakOffline,
  storeTtsAccent,
} from "../../domain/tts.ts";
import {
  GLASS_WINDOW_MATERIALS,
  type GlassWindowMaterial,
  MAIN_WINDOW_SIZE_PRESETS,
  type MainWindowSizePreset,
  type WindowMaterial,
  isWindowMaterial,
  probeNativeGlassSupport,
} from "../../domain/windowAppearance.ts";
import { DataMaintenanceSection } from "./DataMaintenanceSection.tsx";

export interface GeneralTabProps {
  readonly selectionPopupEnabled: boolean;
  readonly accessibilityTrusted?: boolean | null;
  readonly eventTapActive?: boolean | null;
  readonly onToggleSelectionPopup: () => void | Promise<void>;
  readonly onOpenPrivacySettings?: () => void | Promise<void>;
  readonly onRefreshAssistantStatus?: () => void | Promise<void>;
  readonly windowMaterial: WindowMaterial;
  readonly lastGlassMaterial: GlassWindowMaterial;
  readonly onChangeWindowMaterial?: (material: WindowMaterial) => void;
  readonly mainWindowSizePreset: MainWindowSizePreset;
  readonly onSelectMainWindowSizePreset: (preset: MainWindowSizePreset) => void | Promise<void>;
  readonly lastFailingSentence?: string | null;
}

interface ReleaseCheckResult {
  readonly currentVersion: string;
  readonly latestVersion: string;
  readonly hasUpdate: boolean;
  readonly releaseUrl: string;
  readonly publishedAt: string | null;
  readonly brewUpgradeCommand: string;
  readonly quarantineFixCommand: string;
}

type OcrCaptureOutcome =
  | { readonly kind: "recognized"; readonly text: string; readonly latencyMs: number }
  | { readonly kind: "cancelled" }
  | { readonly kind: "permission-required"; readonly message: string };

export function GeneralTab({
  selectionPopupEnabled,
  accessibilityTrusted = null,
  eventTapActive = null,
  onToggleSelectionPopup,
  onOpenPrivacySettings,
  onRefreshAssistantStatus,
  windowMaterial,
  lastGlassMaterial,
  onChangeWindowMaterial,
  mainWindowSizePreset,
  onSelectMainWindowSizePreset,
  lastFailingSentence,
}: GeneralTabProps) {
  const [nativeGlassSupported, setNativeGlassSupported] = useState(true);
  const glassEnabled = nativeGlassSupported && windowMaterial !== "solid";
  const [ttsAccent, setTtsAccent] = useState<TtsAccent>(readStoredTtsAccent);
  const [ocrHotkey, setOcrHotkey] = useState("Alt+S");

  useEffect(() => {
    void probeNativeGlassSupport().then((supported) => {
      setNativeGlassSupported(supported);
    });
  }, []);

  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
      return;
    }
    let active = true;
    const refreshOcrHotkey = () => {
      void invoke<Record<string, string>>("get_app_preferences")
        .then((prefs) => {
          const saved = prefs.ocr_hotkey?.trim();
          if (active && saved) {
            setOcrHotkey(saved);
          }
        })
        .catch(() => {});
    };
    refreshOcrHotkey();
    let unlistenPrefs: (() => void) | null = null;
    let unlistenData: (() => void) | null = null;
    void listen("preferences://updated", () => refreshOcrHotkey())
      .then((fn) => {
        if (active) {
          unlistenPrefs = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});
    void listen("settings://data-updated", () => refreshOcrHotkey())
      .then((fn) => {
        if (active) {
          unlistenData = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});
    return () => {
      active = false;
      unlistenPrefs?.();
      unlistenData?.();
    };
  }, []);
  const [maintenanceStatus, setMaintenanceStatus] = useState<string | null>(null);
  const [maintenanceBusy, setMaintenanceBusy] = useState(false);
  const [releaseBusy, setReleaseBusy] = useState(false);
  const [releaseInfo, setReleaseInfo] = useState<ReleaseCheckResult | null>(null);
  const [releaseStatus, setReleaseStatus] = useState<string | null>(null);

  const handleCheckLatestRelease = async () => {
    setReleaseBusy(true);
    setReleaseStatus(null);
    try {
      const result = await invoke<ReleaseCheckResult>("check_latest_release");
      setReleaseInfo(result);
      setReleaseStatus(
        result.hasUpdate
          ? `发现新版本 v${result.latestVersion}（当前 v${result.currentVersion}），升级未公证版本后请在系统设置中重新勾选辅助功能权限。`
          : `当前已是最新版本（v${result.currentVersion}）。`,
      );
    } catch (err) {
      setReleaseStatus(`检查更新失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setReleaseBusy(false);
    }
  };

  const handleCopyCommand = async (command: string, label: string) => {
    try {
      await navigator.clipboard.writeText(command);
      setReleaseStatus(`已复制${label}：${command}`);
    } catch {
      setReleaseStatus(`请手动复制：${command}`);
    }
  };
  const permissionWarning =
    selectionPopupEnabled && accessibilityTrusted === false
      ? UI_COPY.selectionPermissionMissing
      : selectionPopupEnabled && accessibilityTrusted === true && eventTapActive === false
        ? UI_COPY.selectionTapInactive
        : null;

  return (
    <div className="general-tab-body">
      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">{UI_COPY.selectionAssistantTitle}</span>
          <span className="drawer-assistant-desc">{UI_COPY.selectionAssistantDesc}</span>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={selectionPopupEnabled}
          aria-label={UI_COPY.a11y.backgroundSelectionAssistant}
          className={`app-btn${selectionPopupEnabled ? " primary" : ""}`}
          onClick={() => void onToggleSelectionPopup()}
        >
          {selectionPopupEnabled ? UI_COPY.enabled : UI_COPY.disabled}
        </button>
      </div>

      {permissionWarning ? (
        <div className="drawer-permission-banner" role="alert">
          <span className="drawer-permission-text">{permissionWarning}</span>
          <div className="drawer-permission-actions">
            {onOpenPrivacySettings ? (
              <button
                type="button"
                className="app-btn"
                onClick={() => void onOpenPrivacySettings()}
              >
                {UI_COPY.openPrivacySettings}
              </button>
            ) : null}
            {onRefreshAssistantStatus ? (
              <button
                type="button"
                className="app-btn"
                onClick={() => void onRefreshAssistantStatus()}
              >
                {UI_COPY.recheckPermission}
              </button>
            ) : null}
          </div>
        </div>
      ) : null}

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">{UI_COPY.frostedGlassTitle}</span>
          <span className="drawer-assistant-desc">
            {!nativeGlassSupported
              ? "当前为不透明兼容构建（已关闭 macOS 私有透明 API）"
              : glassEnabled
                ? (GLASS_WINDOW_MATERIALS.find((entry) => entry.id === windowMaterial)?.description ??
                  "macOS 原生毛玻璃材质")
                : "已关闭毛玻璃，使用纯色背景"}
          </span>
        </div>
        <div className="drawer-appearance-controls">
          {glassEnabled ? (
            <select
              aria-label={UI_COPY.a11y.windowMaterial}
              className="topbar-select"
              value={windowMaterial}
              onChange={(event) => {
                if (isWindowMaterial(event.target.value)) {
                  onChangeWindowMaterial?.(event.target.value);
                }
              }}
            >
              {GLASS_WINDOW_MATERIALS.map((entry) => (
                <option key={entry.id} value={entry.id}>
                  {entry.label}
                </option>
              ))}
            </select>
          ) : null}
          <button
            type="button"
            role="switch"
            aria-checked={glassEnabled}
            aria-label={UI_COPY.a11y.frostedGlassWindow}
            disabled={!nativeGlassSupported}
            className={`app-btn${glassEnabled ? " primary" : ""}`}
            onClick={() => onChangeWindowMaterial?.(glassEnabled ? "solid" : lastGlassMaterial)}
          >
            {glassEnabled ? UI_COPY.on : UI_COPY.off}
          </button>
        </div>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">主窗口默认尺寸</span>
          <span className="drawer-assistant-desc">
            {MAIN_WINDOW_SIZE_PRESETS.find((entry) => entry.id === mainWindowSizePreset)
              ?.description ?? "每次打开主窗口时恢复此默认尺寸"}
          </span>
        </div>
        <div
          className="drawer-size-presets"
          role="group"
          aria-label={UI_COPY.a11y.mainWindowSizePreset}
        >
          {MAIN_WINDOW_SIZE_PRESETS.map((preset) => {
            const active = mainWindowSizePreset === preset.id;
            return (
              <button
                key={preset.id}
                type="button"
                aria-pressed={active}
                className={`drawer-size-preset-btn${active ? " active" : ""}`}
                onClick={() => void onSelectMainWindowSizePreset(preset.id)}
              >
                {preset.label}
              </button>
            );
          })}
        </div>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">离线发音口音（AVSpeechSynthesizer）</span>
          <span className="drawer-assistant-desc">
            默认美式英语（en-US），可一键切换英式英语（en-GB）离线朗读
          </span>
        </div>
        <div className="drawer-size-presets" role="group" aria-label={UI_COPY.a11y.ttsAccent}>
          {(["us", "uk"] as const).map((accent) => {
            const active = ttsAccent === accent;
            return (
              <button
                key={accent}
                type="button"
                aria-pressed={active}
                className={`drawer-size-preset-btn${active ? " active" : ""}`}
                onClick={() => {
                  setTtsAccent(accent);
                  storeTtsAccent(accent);
                  speakOffline("pronunciation", accent);
                }}
              >
                {accent === "us" ? "美式 US" : "英式 UK"}
              </button>
            );
          })}
        </div>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">截图 OCR 全局快捷键</span>
          <input
            type="text"
            aria-label={UI_COPY.a11y.ocrGlobalShortcut}
            className="topbar-select"
            value={ocrHotkey}
            onChange={(event) => setOcrHotkey(event.target.value)}
          />
        </div>
        <div className="drawer-appearance-controls">
          <button
            type="button"
            className="app-btn"
            disabled={maintenanceBusy}
            onClick={() => {
              setMaintenanceBusy(true);
              setMaintenanceStatus(null);
              void invoke<string>("set_ocr_hotkey", { shortcut: ocrHotkey })
                .then((saved) => setMaintenanceStatus(`OCR 快捷键已更新为：${saved}`))
                .catch((err) =>
                  setMaintenanceStatus(
                    `快捷键更新失败：${err instanceof Error ? err.message : String(err)}`,
                  ),
                )
                .finally(() => setMaintenanceBusy(false));
            }}
          >
            应用
          </button>
          <button
            type="button"
            className="app-btn"
            disabled={maintenanceBusy}
            onClick={() => {
              setMaintenanceBusy(true);
              setMaintenanceStatus(null);
              void invoke<OcrCaptureOutcome>("trigger_ocr_capture")
                .then((outcome) => {
                  if (outcome?.kind === "permission-required") {
                    setMaintenanceStatus(outcome.message);
                  } else if (outcome?.kind === "cancelled") {
                    setMaintenanceStatus("已取消截图识别");
                  } else if (outcome?.kind === "recognized") {
                    setMaintenanceStatus(`截图识别完成（${outcome.latencyMs}ms）`);
                  }
                })
                .catch((err) =>
                  setMaintenanceStatus(
                    `OCR 触发失败：${err instanceof Error ? err.message : String(err)}`,
                  ),
                )
                .finally(() => setMaintenanceBusy(false));
            }}
          >
            截图识别
          </button>
        </div>
      </div>

      <DataMaintenanceSection
        busy={maintenanceBusy}
        onBusyChange={setMaintenanceBusy}
        onStatusChange={setMaintenanceStatus}
        lastFailingSentence={lastFailingSentence}
      />

      {maintenanceStatus ? (
        <div className="drawer-assistant-desc" role="status">
          {maintenanceStatus}
        </div>
      ) : null}

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">版本与更新</span>
          <span className="drawer-assistant-desc">
            检测 GitHub Releases 最新版本并提供 Homebrew 或 DMG 更新指引（不静默覆盖安装）
          </span>
        </div>
        <button
          type="button"
          className="app-btn"
          aria-label={UI_COPY.a11y.checkLatestRelease}
          disabled={releaseBusy}
          onClick={() => void handleCheckLatestRelease()}
        >
          {releaseBusy ? "检查中…" : "检查更新"}
        </button>
      </div>

      {releaseStatus ? (
        <div className="drawer-assistant-desc" role="status">
          {releaseStatus}
        </div>
      ) : null}

      {releaseInfo?.hasUpdate ? (
        <div className="drawer-assistant-row">
          <div className="drawer-assistant-info">
            <span className="drawer-assistant-desc">
              下载地址：{releaseInfo.releaseUrl}
            </span>
          </div>
          <div className="drawer-appearance-controls">
            <button
              type="button"
              className="app-btn"
              aria-label={UI_COPY.a11y.copyUpdateCommand}
              onClick={() =>
                void handleCopyCommand(releaseInfo.brewUpgradeCommand, "Homebrew 更新命令")
              }
            >
              复制 brew 更新命令
            </button>
            <button
              type="button"
              className="app-btn"
              aria-label={UI_COPY.a11y.copyUpdateCommand}
              onClick={() =>
                void handleCopyCommand(releaseInfo.quarantineFixCommand, "解除隔离命令")
              }
            >
              复制解除隔离命令
            </button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
