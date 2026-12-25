import { UI_COPY } from "../domain/copy.ts";
import {
  type ActionId,
  type CardTheme,
  type CustomAction,
  type ProviderConfig,
  type ProviderId,
  isActionId,
} from "../domain/types.ts";
import type { DictStatus, SelectionMode } from "../domain/wordLookup.ts";
import { ModelPicker } from "./ModelPicker/index.ts";
import { ThemePicker } from "./ThemePicker/index.ts";

export interface AppFooterBarProps {
  readonly activeView: SelectionMode;
  readonly providers: readonly ProviderConfig[];
  readonly selectedProviderId: ProviderId | null;
  readonly configuredKeyRefs: readonly string[];
  readonly onSelectProvider: (id: ProviderId) => void;
  readonly actions: readonly CustomAction[];
  readonly selectedActionId: ActionId | null;
  readonly onSelectAction: (id: ActionId) => void;
  readonly dictStatus: DictStatus;
  readonly onDownloadDict: () => void;
  readonly theme: CardTheme;
  readonly onSelectTheme: (theme: CardTheme) => void;
  readonly onOpenSettings: () => void;
}

export function AppFooterBar({
  activeView,
  providers,
  selectedProviderId,
  configuredKeyRefs,
  onSelectProvider,
  actions,
  selectedActionId,
  onSelectAction,
  dictStatus,
  onDownloadDict,
  theme,
  onSelectTheme,
  onOpenSettings,
}: AppFooterBarProps) {
  return (
    <footer className="app-footer-bar">
      <ModelPicker
        providers={providers}
        selectedProviderId={selectedProviderId}
        configuredKeyRefs={configuredKeyRefs}
        onSelectProvider={onSelectProvider}
      />

      {activeView === "grammar" ? (
        <select
          className="topbar-select"
          aria-label={UI_COPY.a11y.actionSelect}
          value={selectedActionId ?? ""}
          onChange={(e) => {
            if (isActionId(e.target.value)) {
              onSelectAction(e.target.value);
            }
          }}
        >
          {actions.map((action) => (
            <option key={action.id} value={action.id}>
              {action.name}
            </option>
          ))}
        </select>
      ) : dictStatus.kind === "ready" ? (
        <span className="dict-status-chip ready">离线词典就绪</span>
      ) : dictStatus.kind === "downloading" ? (
        <span className="dict-status-chip">词典下载中…</span>
      ) : (
        <button type="button" className="dict-status-chip" onClick={onDownloadDict}>
          下载离线词典
        </button>
      )}

      <span className="footer-spacer" />

      <ThemePicker theme={theme} onSelectTheme={onSelectTheme} />

      <button
        type="button"
        className="app-btn"
        title={UI_COPY.settingsButtonTitle}
        onClick={onOpenSettings}
      >
        {UI_COPY.settings}
      </button>
    </footer>
  );
}
