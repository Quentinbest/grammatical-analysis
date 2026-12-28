import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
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

interface DiagnosticsExportResult {
  readonly zipPath: string;
  readonly includedLogFiles: number;
  readonly includedFailingSentence: boolean;
  readonly sizeBytes: number;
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

const LAST_FAILING_SENTENCE_STORAGE_KEY = "ga_last_failing_sentence";

function readStoredLastFailingSentence(): string | null {
  try {
    if (typeof window !== "undefined" && "localStorage" in window) {
      const saved = window.localStorage.getItem(LAST_FAILING_SENTENCE_STORAGE_KEY)?.trim();
      return saved ? saved : null;
    }
  } catch {
    // Ignore restricted storage.
  }
  return null;
}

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
  const [includeFailingSentence, setIncludeFailingSentence] = useState(false);

  useEffect(() => {
    void probeNativeGlassSupport().then((supported) => {
      setNativeGlassSupported(supported);
    });
  }, []);

  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
      return;
    }
    void invoke<Record<string, string>>("get_app_preferences")
      .then((prefs) => {
        const saved = prefs.ocr_hotkey?.trim();
        if (saved) {
          setOcrHotkey(saved);
        }
      })
      .catch(() => {});
  }, []);
  const [restorePath, setRestorePath] = useState("");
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

  const handleBackupDatabase = async () => {
    setMaintenanceBusy(true);
    setMaintenanceStatus(null);
    try {
      const savedPath = await invoke<string>("backup_database", { destPath: null });
      setMaintenanceStatus(`已备份至：${savedPath}`);
    } catch (err) {
      setMaintenanceStatus(`备份失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setMaintenanceBusy(false);
    }
  };

  const handleRestoreDatabase = async () => {
    const trimmed = restorePath.trim();
    if (!trimmed) {
      setMaintenanceStatus("请先输入备份文件路径 (.db)");
      return;
    }
    setMaintenanceBusy(true);
    setMaintenanceStatus(null);
    try {
      await invoke("restore_database", { sourcePath: trimmed });
      setMaintenanceStatus("数据库已恢复，重启或刷新视图后生效。");
    } catch (err) {
      setMaintenanceStatus(`恢复失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setMaintenanceBusy(false);
    }
  };

  const handleExportDiagnostics = async () => {
    setMaintenanceBusy(true);
    setMaintenanceStatus(null);
    const resolvedFailingSentence = includeFailingSentence
      ? (lastFailingSentence?.trim() || readStoredLastFailingSentence())
      : null;
    try {
      const result = await invoke<DiagnosticsExportResult>("export_diagnostics_bundle", {
        request: {
          includeLastFailingSentence: includeFailingSentence,
          lastFailingSentence: resolvedFailingSentence,
        },
      });
      setMaintenanceStatus(
        `已导出诊断包：${result.zipPath}（含 ${result.includedLogFiles} 个日志，已脱敏）`,
      );
    } catch (err) {
      setMaintenanceStatus(`导出失败：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setMaintenanceBusy(false);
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

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">数据备份与恢复</span>
          <span className="drawer-assistant-desc">
            使用 SQLite 在线备份 API 生成独立快照，支持从历史快照恢复生词与记录
          </span>
        </div>
        <div className="drawer-appearance-controls">
          <button
            type="button"
            className="app-btn"
            disabled={maintenanceBusy}
            onClick={() => void handleBackupDatabase()}
          >
            立即备份
          </button>
        </div>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">从快照恢复</span>
          <input
            type="text"
            aria-label={UI_COPY.a11y.backupFilePath}
            className="topbar-select"
            placeholder="输入 .db 备份文件路径"
            value={restorePath}
            onChange={(event) => setRestorePath(event.target.value)}
          />
        </div>
        <button
          type="button"
          className="app-btn"
          disabled={maintenanceBusy}
          onClick={() => void handleRestoreDatabase()}
        >
          恢复数据库
        </button>
      </div>

      <div className="drawer-assistant-row">
        <div className="drawer-assistant-info">
          <span className="drawer-assistant-title">导出脱敏诊断包</span>
          <span className="drawer-assistant-desc">
            默认不含 API 密钥与用户句子，包含轮转日志与数据库健康摘要
          </span>
          <label className="drawer-assistant-desc" style={{ display: "flex", gap: 6, marginTop: 4 }}>
            <input
              type="checkbox"
              checked={includeFailingSentence}
              onChange={(event) => setIncludeFailingSentence(event.target.checked)}
            />
            附带最近一次失败的句子（可选）
          </label>
        </div>
        <button
          type="button"
          className="app-btn"
          disabled={maintenanceBusy}
          onClick={() => void handleExportDiagnostics()}
        >
          导出诊断
        </button>
      </div>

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
