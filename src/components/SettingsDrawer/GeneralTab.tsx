import { UI_COPY } from "../../domain/copy.ts";
import {
  GLASS_WINDOW_MATERIALS,
  type GlassWindowMaterial,
  MAIN_WINDOW_SIZE_PRESETS,
  type MainWindowSizePreset,
  type WindowMaterial,
  isWindowMaterial,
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
}: GeneralTabProps) {
  const glassEnabled = windowMaterial !== "solid";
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
          aria-label="Background Selection Assistant"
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
            {glassEnabled
              ? (GLASS_WINDOW_MATERIALS.find((entry) => entry.id === windowMaterial)?.description ??
                "macOS 原生毛玻璃材质")
              : "已关闭毛玻璃，使用纯色背景"}
          </span>
        </div>
        <div className="drawer-appearance-controls">
          {glassEnabled ? (
            <select
              aria-label="Window Material"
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
            aria-label="Frosted Glass Window"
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
          aria-label="Main window size preset"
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
    </div>
  );
}
