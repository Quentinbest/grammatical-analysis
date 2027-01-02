import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import {
  DEFAULT_FLASHCARD_SETTINGS,
  type FlashcardRatingMode,
  type FlashcardSettings,
} from "../../domain/flashcard.ts";
import { isTauriRuntime } from "../../domain/windowAppearance.ts";

export interface FlashcardSettingsPanelProps {
  readonly onError?: (message: string) => void;
}

function isValidFlashcardSettings(value: unknown): value is FlashcardSettings {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const obj = value as Record<string, unknown>;
  return (
    (obj.ratingMode === "4-key" || obj.ratingMode === "2-key") &&
    typeof obj.learningStepsEnabled === "boolean" &&
    typeof obj.dailyNewLimit === "number" &&
    Number.isFinite(obj.dailyNewLimit) &&
    typeof obj.desiredRetention === "number" &&
    Number.isFinite(obj.desiredRetention)
  );
}

export function FlashcardSettingsPanel({ onError }: FlashcardSettingsPanelProps) {
  const [settings, setSettings] = useState<FlashcardSettings>(DEFAULT_FLASHCARD_SETTINGS);
  const [dailyLimitDraft, setDailyLimitDraft] = useState<string>(
    String(DEFAULT_FLASHCARD_SETTINGS.dailyNewLimit),
  );

  useEffect(() => {
    setDailyLimitDraft(String(settings.dailyNewLimit));
  }, [settings.dailyNewLimit]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    let unlisten: (() => void) | null = null;
    const loadSettings = () => {
      void invoke<unknown>("get_flashcard_settings")
        .then((loaded) => {
          if (active && isValidFlashcardSettings(loaded)) {
            setSettings(loaded);
          }
        })
        .catch(() => {});
    };
    loadSettings();
    void listen("flashcards://updated", () => {
      if (active) loadSettings();
    })
      .then((fn) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      })
      .catch(() => {});
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  const persistSettings = async (patch: Partial<FlashcardSettings>) => {
    setSettings((prev) => ({ ...prev, ...patch }));
    if (!isTauriRuntime()) return;
    try {
      let base = settings;
      try {
        const latest = await invoke<unknown>("get_flashcard_settings");
        if (isValidFlashcardSettings(latest)) {
          base = latest;
        }
      } catch {
        // Fall back to local state if refresh fails
      }
      const next: FlashcardSettings = { ...base, ...patch };
      const saved = await invoke<unknown>("set_flashcard_settings", {
        settings: next,
      });
      if (isValidFlashcardSettings(saved)) {
        setSettings(saved);
      } else {
        setSettings(next);
      }
    } catch (err) {
      onError?.(err instanceof Error ? err.message : String(err));
    }
  };

  const handleRatingModeChange = (ratingMode: FlashcardRatingMode) => {
    void persistSettings({ ratingMode });
  };

  const handleLearningStepsToggle = () => {
    void persistSettings({
      learningStepsEnabled: !settings.learningStepsEnabled,
    });
  };

  const handleDailyNewLimitChange = (raw: string) => {
    setDailyLimitDraft(raw);
    const trimmed = raw.trim();
    if (!/^\d+$/.test(trimmed)) return;
    const parsed = Number.parseInt(trimmed, 10);
    if (parsed >= 1 && parsed <= 200 && parsed !== settings.dailyNewLimit) {
      void persistSettings({ dailyNewLimit: parsed });
    }
  };

  const commitDailyNewLimitDraft = () => {
    const trimmed = dailyLimitDraft.trim();
    if (!trimmed) {
      setDailyLimitDraft(String(settings.dailyNewLimit));
      return;
    }
    const parsed = Number.parseInt(trimmed, 10);
    if (!Number.isFinite(parsed)) {
      setDailyLimitDraft(String(settings.dailyNewLimit));
      return;
    }
    const clamped = Math.min(200, Math.max(1, parsed));
    setDailyLimitDraft(String(clamped));
    if (clamped !== settings.dailyNewLimit) {
      void persistSettings({ dailyNewLimit: clamped });
    }
  };

  const handleRetentionChange = (raw: string) => {
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) return;
    const clamped = Math.min(0.95, Math.max(0.8, Number(parsed.toFixed(2))));
    void persistSettings({ desiredRetention: clamped });
  };

  return (
    <section
      className="vocab-story-panel fc-settings-panel"
      aria-label={UI_COPY.a11y.flashcardSettingsPanel}
    >
      <div className="fc-settings-row">
        <span className="fc-settings-label">闪卡评分模式</span>
        <div
          className="fc-settings-seg"
          role="group"
          aria-label={UI_COPY.a11y.flashcardRatingModeSelect}
        >
          <button
            type="button"
            className={`vocab-filter-pill${settings.ratingMode === "4-key" ? " active" : ""}`}
            aria-pressed={settings.ratingMode === "4-key"}
            onClick={() => handleRatingModeChange("4-key")}
          >
            4 键 Anki
          </button>
          <button
            type="button"
            className={`vocab-filter-pill${settings.ratingMode === "2-key" ? " active" : ""}`}
            aria-pressed={settings.ratingMode === "2-key"}
            onClick={() => handleRatingModeChange("2-key")}
          >
            2 键 Mochi
          </button>
        </div>
      </div>

      <div className="fc-settings-row">
        <span className="fc-settings-label">学习步 (1m / 10m)</span>
        <button
          type="button"
          className={`vocab-filter-pill${settings.learningStepsEnabled ? " active" : ""}`}
          aria-pressed={settings.learningStepsEnabled}
          aria-label={UI_COPY.a11y.flashcardLearningStepsToggle}
          onClick={handleLearningStepsToggle}
        >
          {settings.learningStepsEnabled ? "已开启" : "已关闭"}
        </button>
      </div>

      <div className="fc-settings-row">
        <label className="fc-settings-label" htmlFor="fc-daily-new-limit">
          每日新卡上限 (1–200)
        </label>
        <input
          id="fc-daily-new-limit"
          type="number"
          className="fc-settings-number"
          min={1}
          max={200}
          value={dailyLimitDraft}
          aria-label={UI_COPY.a11y.flashcardDailyNewLimitInput}
          onChange={(e) => handleDailyNewLimitChange(e.target.value)}
          onBlur={commitDailyNewLimitDraft}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              commitDailyNewLimitDraft();
              e.currentTarget.blur();
            }
          }}
        />
      </div>

      <div className="fc-settings-row">
        <label className="fc-settings-label" htmlFor="fc-desired-retention">
          闪卡目标保留率：{Math.round(settings.desiredRetention * 100)}% (
          {settings.desiredRetention.toFixed(2)})
        </label>
        <input
          id="fc-desired-retention"
          type="range"
          min={0.8}
          max={0.95}
          step={0.01}
          value={settings.desiredRetention}
          aria-label={UI_COPY.a11y.flashcardDesiredRetentionInput}
          onChange={(e) => handleRetentionChange(e.target.value)}
        />
      </div>
    </section>
  );
}
