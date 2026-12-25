import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { UI_COPY } from "../domain/copy.ts";

export interface OnboardingReadinessStatus {
  readonly accessibilityTrusted: boolean;
  readonly screenRecordingGranted: boolean;
  readonly hasReadyProvider: boolean;
  readonly dictionaryReady: boolean;
  readonly ocrHotkey: string;
  readonly recoveryNotice: string | null;
}

export interface OnboardingBannerProps {
  readonly onOpenSettings: () => void;
}

const POLL_INTERVAL_MS = 3000;

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function OnboardingBanner({ onOpenSettings }: OnboardingBannerProps) {
  const [status, setStatus] = useState<OnboardingReadinessStatus | null>(null);
  const [ocrNotice, setOcrNotice] = useState<string | null>(null);
  const [dismissed, setDismissed] = useState(false);

  useEffect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    let cancelled = false;

    const refresh = () => {
      void invoke<OnboardingReadinessStatus>("get_onboarding_readiness")
        .then((next) => {
          if (!cancelled) {
            setStatus((prev) => {
              // If Accessibility was previously granted and just revoked, un-dismiss immediately.
              if (prev?.accessibilityTrusted && !next.accessibilityTrusted) {
                setDismissed(false);
              }
              return next;
            });
          }
        })
        .catch(() => {});
    };

    refresh();
    const timer = window.setInterval(refresh, POLL_INTERVAL_MS);

    const unlistenPromises = [
      listen<{ accessibilityTrusted?: boolean }>("permissions://accessibility-changed", (event) => {
        if (cancelled) return;
        const trusted = Boolean(event.payload?.accessibilityTrusted);
        if (!trusted) {
          setDismissed(false);
        }
        setStatus((prev) => (prev ? { ...prev, accessibilityTrusted: trusted } : prev));
        refresh();
      }),
      listen<{ message?: string }>("ocr://permission-required", (event) => {
        if (cancelled) return;
        setDismissed(false);
        setOcrNotice(event.payload?.message ?? "需要录屏权限才能使用截图 OCR，授权后请重启应用。");
      }),
    ];

    return () => {
      cancelled = true;
      window.clearInterval(timer);
      for (const promise of unlistenPromises) {
        void promise.then((unlisten) => unlisten());
      }
    };
  }, []);

  if (!status || dismissed) {
    return null;
  }

  const missingAccessibility = !status.accessibilityTrusted;
  const missingProvider = !status.hasReadyProvider;
  const missingDict = !status.dictionaryReady;
  const hasNotice = Boolean(status.recoveryNotice || ocrNotice);

  if (!missingAccessibility && !missingProvider && !missingDict && !hasNotice) {
    return null;
  }

  return (
    <div
      className="onboarding-banner"
      role="status"
      aria-label={UI_COPY.a11y.setupReadinessChecklist}
      style={{
        display: "flex",
        flexDirection: "column",
        gap: "6px",
        padding: "10px 12px",
        marginBottom: "10px",
        borderRadius: "10px",
        border: "1px solid var(--border-subtle)",
        background: "var(--surface-elevated)",
        fontSize: "12px",
      }}
    >
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: "8px" }}>
        <strong>快速就绪检查</strong>
        <div style={{ display: "flex", gap: "6px" }}>
          <button type="button" className="app-btn" onClick={onOpenSettings}>
            打开设置
          </button>
          <button type="button" className="app-btn" onClick={() => setDismissed(true)}>
            稍后
          </button>
        </div>
      </div>

      <div style={{ display: "flex", flexWrap: "wrap", gap: "10px" }}>
        <span>
          {status.accessibilityTrusted ? "✓" : "⚠"} 辅助功能权限
          {status.accessibilityTrusted ? "（已授权）" : "（未授权或更新后失效，请在系统设置中重新勾选）"}
        </span>
        <span>
          {status.hasReadyProvider ? "✓" : "⚠"} 模型服务
          {status.hasReadyProvider ? "（已就绪）" : "（需配置 API Key 或启动 Ollama）"}
        </span>
        <span>
          {status.dictionaryReady ? "✓" : "○"} 离线词典
          {status.dictionaryReady ? "（已安装）" : "（可在设置中一键下载 ECDICT）"}
        </span>
        <span>
          {status.screenRecordingGranted ? "✓" : "○"} 录屏权限（OCR）
          {status.screenRecordingGranted ? "（已授权）" : `（按 ${status.ocrHotkey} 截图识别时授权）`}
        </span>
      </div>

      {ocrNotice ? <div style={{ color: "var(--accent-warn, #d97706)" }}>{ocrNotice}</div> : null}
      {status.recoveryNotice ? <div>{status.recoveryNotice}</div> : null}
    </div>
  );
}
