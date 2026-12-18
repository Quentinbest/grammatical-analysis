import { invoke } from "@tauri-apps/api/core";
import { presentError } from "../domain/errorMessages.ts";
import "./ErrorBanner.css";

export function openSettingsWindow(): void {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    void invoke("open_settings_window").catch(() => {});
  }
}

export interface ErrorBannerProps {
  readonly code?: string | null;
  readonly message: string;
  readonly prefix?: string;
  readonly compact?: boolean;
  readonly onRetry?: () => void;
  readonly onOpenSettings?: () => void;
}

export function ErrorBanner({
  code,
  message,
  prefix,
  compact = false,
  onRetry,
  onOpenSettings,
}: ErrorBannerProps) {
  const presented = presentError(code, message);
  const heading = prefix ? `${prefix}：${presented.title}` : presented.title;
  const showOpenSettings = presented.recovery === "open-settings" && onOpenSettings !== undefined;
  const showRetry = presented.recovery !== "none" && onRetry !== undefined;
  const rawDetail =
    presented.rawCode !== null
      ? `[${presented.rawCode}] ${presented.rawMessage}`
      : presented.rawMessage;

  return (
    <div className={`err-banner${compact ? " is-compact" : ""}`} role="alert">
      <div className="err-banner-top">
        <div className="err-banner-body">
          <strong className="err-banner-title">{heading}</strong>
          <span className="err-banner-guidance">{presented.guidance}</span>
        </div>
        {showOpenSettings || showRetry ? (
          <div className="err-banner-actions">
            {showOpenSettings ? (
              <button
                type="button"
                className="err-banner-btn is-primary"
                onClick={onOpenSettings}
              >
                前往配置 API Key
              </button>
            ) : null}
            {showRetry ? (
              <button
                type="button"
                className={`err-banner-btn${showOpenSettings ? "" : " is-primary"}`}
                onClick={onRetry}
              >
                重试
              </button>
            ) : null}
          </div>
        ) : null}
      </div>
      {rawDetail.trim().length > 0 ? (
        <details className="err-banner-details">
          <summary className="err-banner-summary">技术详情</summary>
          <pre className="err-banner-raw">{rawDetail}</pre>
        </details>
      ) : null}
    </div>
  );
}
