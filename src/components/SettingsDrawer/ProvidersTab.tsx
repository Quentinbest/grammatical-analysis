import { type FormEvent, useEffect, useMemo, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import {
  MODEL_PRESETS,
  type ModelPreset,
  VENDOR_META,
  type VendorId,
  getModelsForVendor,
  resolveVendorId,
} from "../../domain/modelCatalog.ts";
import { isInsecureRemoteHttpUrl } from "../../domain/providerUrl.ts";
import { type ProviderConfig, isProviderId } from "../../domain/types.ts";
import { VendorIcon } from "../VendorIcon/index.ts";

export interface ProvidersTabProps {
  readonly providers: readonly ProviderConfig[];
  readonly configuredKeyRefs: readonly string[];
  readonly onSaveProvider: (config: ProviderConfig, apiKey?: string) => Promise<void>;
}

type ProviderKind = ProviderConfig["kind"];

interface ProviderDraft {
  readonly id: string;
  readonly kind: ProviderKind;
  readonly name: string;
  readonly baseUrl: string;
  readonly model: string;
  readonly apiKeyRef: string;
  readonly apiKeySecret: string;
}

interface ProviderGroup {
  readonly label: string;
  readonly items: readonly { readonly provider: ProviderConfig; readonly vendor: VendorId }[];
}

interface QuickPreset extends ModelPreset {
  readonly label: string;
}

const GROUP_DEFINITIONS: readonly {
  readonly label: string;
  readonly match: (vendor: VendorId) => boolean;
}[] = [
  { label: "OpenAI", match: (v) => v === "openai" },
  { label: "Anthropic", match: (v) => v === "anthropic" },
  { label: "DeepSeek", match: (v) => v === "deepseek" },
  { label: "Google Gemini", match: (v) => v === "gemini" },
  { label: "OpenRouter", match: (v) => v === "openrouter" },
  { label: "Local", match: (v) => v === "ollama" || v === "lmstudio" },
  { label: "Custom", match: (v) => v === "custom" },
];

const QUICK_PRESET_IDS = [
  "prov-openai",
  "prov-anthropic",
  "provider-deepseek",
  "provider-gemini",
  "provider-openrouter",
  "prov-ollama",
] as const;

const QUICK_PRESETS: readonly QuickPreset[] = QUICK_PRESET_IDS.map((id) => {
  const preset = MODEL_PRESETS.find((entry) => entry.id === id);
  if (!preset) {
    throw new Error(`Quick preset id "${id}" is missing from src/domain/default-providers.json.`);
  }
  return {
    ...preset,
    label: VENDOR_META[preset.vendor].label,
  };
});

function providerToDraft(provider: ProviderConfig): ProviderDraft {
  switch (provider.kind) {
    case "ollama":
      return {
        id: provider.id,
        kind: "ollama",
        name: provider.name,
        baseUrl: provider.baseUrl,
        model: provider.model,
        apiKeyRef: "",
        apiKeySecret: "",
      };
    case "openai-compatible":
      return {
        id: provider.id,
        kind: "openai-compatible",
        name: provider.name,
        baseUrl: provider.baseUrl,
        model: provider.model,
        apiKeyRef: provider.apiKeyRef,
        apiKeySecret: "",
      };
    case "anthropic":
      return {
        id: provider.id,
        kind: "anthropic",
        name: provider.name,
        baseUrl: provider.baseUrl,
        model: provider.model,
        apiKeyRef: provider.apiKeyRef,
        apiKeySecret: "",
      };
    default: {
      const _exhaustive: never = provider;
      return _exhaustive;
    }
  }
}

function carryDraftSecret(
  prevApiKeyRef: string,
  nextApiKeyRef: string,
  prevSecret: string,
): string {
  const prevRef = prevApiKeyRef.trim();
  const nextRef = nextApiKeyRef.trim();
  return prevRef.length > 0 && prevRef === nextRef ? prevSecret : "";
}

function newProviderDraft(): ProviderDraft {
  return {
    id: `prov-custom-${Date.now()}`,
    kind: "openai-compatible",
    name: "",
    baseUrl: "https://api.openai.com/v1",
    model: "",
    apiKeyRef: `key:custom-${Date.now()}`,
    apiKeySecret: "",
  };
}

export function ProvidersTab({
  providers,
  configuredKeyRefs,
  onSaveProvider,
}: ProvidersTabProps) {
  const [providerDraft, setProviderDraft] = useState<ProviderDraft>(() =>
    providers[0] ? providerToDraft(providers[0]) : newProviderDraft(),
  );
  const [providerDirty, setProviderDirty] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (providerDirty) {
      return;
    }
    setProviderDraft((prev) => {
      const matched = providers.find((p) => p.id === prev.id) ?? providers[0];
      return matched ? providerToDraft(matched) : prev;
    });
  }, [providers, providerDirty]);

  const groups = useMemo((): readonly ProviderGroup[] => {
    const tagged = providers.map((provider) => ({
      provider,
      vendor: resolveVendorId(provider),
    }));
    const result: ProviderGroup[] = [];
    for (const def of GROUP_DEFINITIONS) {
      const items = tagged.filter((entry) => def.match(entry.vendor));
      if (items.length > 0) {
        result.push({ label: def.label, items });
      }
    }
    return result;
  }, [providers]);

  const hasSavedKey =
    providerDraft.apiKeyRef.trim().length > 0 &&
    configuredKeyRefs.includes(providerDraft.apiKeyRef.trim());

  const activeDraftVendor = resolveVendorId({
    id: providerDraft.id,
    baseUrl: providerDraft.baseUrl,
    model: providerDraft.model,
    kind: providerDraft.kind,
  });
  const vendorModelPresets = getModelsForVendor(activeDraftVendor);

  const applyPreset = (preset: ModelPreset) => {
    const existing = providers.find((p) => p.id === preset.id);
    setProviderDraft((prev) => {
      const nextDraft = existing
        ? providerToDraft(existing)
        : {
            id: preset.id,
            kind: preset.kind,
            name: preset.name,
            baseUrl: preset.baseUrl,
            model: preset.model,
            apiKeyRef: preset.apiKeyRef,
            apiKeySecret: "",
          };
      return {
        ...nextDraft,
        apiKeySecret: carryDraftSecret(prev.apiKeyRef, nextDraft.apiKeyRef, prev.apiKeySecret),
      };
    });
    setProviderDirty(true);
    setStatusMessage(null);
    setErrorMessage(null);
  };

  const handleProviderSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setErrorMessage(null);
    setStatusMessage(null);

    const id = providerDraft.id.trim();
    if (!isProviderId(id)) {
      setErrorMessage(UI_COPY.providerIdRequired);
      return;
    }

    const name = providerDraft.name.trim();
    const baseUrl = providerDraft.baseUrl.trim();
    const model = providerDraft.model.trim();
    if (!name || !baseUrl || !model) {
      setErrorMessage(UI_COPY.providerFieldsRequired);
      return;
    }

    const secret = providerDraft.apiKeySecret.trim();
    const effectiveApiKeyRef =
      providerDraft.kind === "ollama"
        ? ""
        : providerDraft.apiKeyRef.trim() || (secret.length > 0 ? `key:${id}` : "");

    let config: ProviderConfig;
    switch (providerDraft.kind) {
      case "ollama":
        config = { kind: "ollama", id, name, baseUrl, model };
        break;
      case "openai-compatible":
        config = {
          kind: "openai-compatible",
          id,
          name,
          baseUrl,
          apiKeyRef: effectiveApiKeyRef,
          model,
        };
        break;
      case "anthropic":
        config = {
          kind: "anthropic",
          id,
          name,
          baseUrl,
          apiKeyRef: effectiveApiKeyRef,
          model,
        };
        break;
      default: {
        const _exhaustive: never = providerDraft.kind;
        return _exhaustive;
      }
    }

    setSaving(true);
    try {
      await onSaveProvider(config, secret.length > 0 ? secret : undefined);
      setProviderDraft((prev) => ({
        ...prev,
        apiKeyRef: effectiveApiKeyRef,
        apiKeySecret: "",
      }));
      setProviderDirty(false);
      setStatusMessage(`${UI_COPY.providerSavedPrefix}“${name}”。`);
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="providers-master-detail">
      <div className="providers-list-pane">
        <div className="providers-list-scroll" role="list" aria-label={UI_COPY.a11y.configuredProviders}>
          {groups.map((group) => (
            <div key={group.label} className="providers-group" role="group" aria-label={group.label}>
              <div className="providers-group-label">{group.label}</div>
              {group.items.map(({ provider, vendor }) => (
                <button
                  key={provider.id}
                  type="button"
                  data-provider-id={provider.id}
                  className={`drawer-item providers-list-item${providerDraft.id === provider.id ? " active" : ""}`}
                  onClick={() => {
                    setProviderDraft(providerToDraft(provider));
                    setProviderDirty(false);
                    setStatusMessage(null);
                    setErrorMessage(null);
                  }}
                >
                  <span className="drawer-item-title">
                    <span className="drawer-item-brand">
                      <VendorIcon vendor={vendor} size={15} />
                      <span className="providers-list-name">{provider.name}</span>
                    </span>
                  </span>
                  <span className="drawer-item-meta">{provider.model}</span>
                </button>
              ))}
            </div>
          ))}
        </div>
        <button
          type="button"
          className="app-btn providers-add-btn"
          onClick={() => {
            setProviderDraft(newProviderDraft());
            setProviderDirty(true);
            setStatusMessage(null);
            setErrorMessage(null);
          }}
        >
          {UI_COPY.addProvider}
        </button>
      </div>

      <div className="providers-editor-pane">
        <form className="drawer-form" onSubmit={(e) => void handleProviderSubmit(e)}>
          <div className="providers-editor-header">
            <VendorIcon vendor={activeDraftVendor} size={18} />
            <div className="providers-editor-heading">
              <span className="providers-editor-title">
                {providerDraft.name.trim() || UI_COPY.newProvider}
              </span>
              <span className="providers-editor-subtitle">
                {VENDOR_META[activeDraftVendor].label}
              </span>
            </div>
          </div>

          <div className="drawer-presets providers-presets-compact">
            <span className="drawer-presets-label">{UI_COPY.quickPresets}</span>
            {QUICK_PRESETS.map((preset) => (
              <button
                key={preset.label}
                type="button"
                className="app-btn"
                onClick={() => applyPreset(preset)}
              >
                <VendorIcon vendor={preset.vendor} size={14} />
                {preset.label}
              </button>
            ))}
          </div>

          {vendorModelPresets.length > 0 ? (
            <div className="drawer-model-chips providers-presets-compact" aria-label={UI_COPY.a11y.vendorModels}>
              <span className="drawer-presets-label">{UI_COPY.vendorModels}</span>
              {vendorModelPresets.map((modelPreset) => (
                <button
                  key={modelPreset.id}
                  type="button"
                  className={`app-btn${providerDraft.model === modelPreset.model ? " primary" : ""}`}
                  data-model-preset={modelPreset.id}
                  onClick={() => applyPreset(modelPreset)}
                >
                  {modelPreset.shortLabel}
                </button>
              ))}
            </div>
          ) : null}

          <label className="drawer-field">
            {UI_COPY.displayName}
            <input
              type="text"
              value={providerDraft.name}
              onChange={(e) => {
                setProviderDirty(true);
                setProviderDraft((prev) => ({ ...prev, name: e.target.value }));
              }}
              placeholder={UI_COPY.displayNamePlaceholder}
            />
          </label>

          <label className="drawer-field">
            {UI_COPY.modelId}
            <input
              type="text"
              value={providerDraft.model}
              onChange={(e) => {
                setProviderDirty(true);
                setProviderDraft((prev) => ({ ...prev, model: e.target.value }));
              }}
              placeholder="qwen2.5:14b"
            />
          </label>

          <label className="drawer-field">
            {UI_COPY.baseUrl}
            <input
              type="text"
              value={providerDraft.baseUrl}
              onChange={(e) => {
                setProviderDirty(true);
                setProviderDraft((prev) => ({ ...prev, baseUrl: e.target.value }));
              }}
              placeholder="http://localhost:11434"
            />
          </label>

          {isInsecureRemoteHttpUrl(providerDraft.baseUrl) ? (
            <div
              role="status"
              className="drawer-url-warning"
              style={{
                padding: "8px 10px",
                borderRadius: "8px",
                background: "var(--warn-bg)",
                border: "1px solid var(--warn-bd)",
                color: "var(--warn-fg)",
                fontSize: "12px",
                lineHeight: 1.45,
              }}
            >
              当前使用非本机明文 HTTP 地址，API Key 与文本内容将以明文传输；建议改用 HTTPS。
            </div>
          ) : null}

          {providerDraft.kind !== "ollama" ? (
            <label className="drawer-field">
              {UI_COPY.apiKey}{" "}
              {hasSavedKey ? UI_COPY.apiKeySavedHint : UI_COPY.apiKeyOptionalHint}
              <input
                type="password"
                value={providerDraft.apiKeySecret}
                onChange={(e) => {
                  setProviderDirty(true);
                  setProviderDraft((prev) => ({ ...prev, apiKeySecret: e.target.value }));
                }}
                placeholder="sk-..."
              />
            </label>
          ) : null}

          <details className="provider-advanced">
            <summary>{UI_COPY.advanced}</summary>
            <div className="provider-advanced-fields">
              <label className="drawer-field">
                {UI_COPY.providerKind}
                <select
                  value={providerDraft.kind}
                  onChange={(e) => {
                    const nextKind = e.target.value;
                    if (
                      nextKind === "ollama" ||
                      nextKind === "openai-compatible" ||
                      nextKind === "anthropic"
                    ) {
                      setProviderDirty(true);
                      setProviderDraft((prev) => ({ ...prev, kind: nextKind }));
                    }
                  }}
                >
                  <option value="ollama">{UI_COPY.providerKindOllama}</option>
                  <option value="openai-compatible">{UI_COPY.providerKindOpenAiCompatible}</option>
                  <option value="anthropic">{UI_COPY.providerKindAnthropic}</option>
                </select>
              </label>

              {providerDraft.kind !== "ollama" ? (
                <label className="drawer-field">
                  {UI_COPY.apiKeyRef}
                  <input
                    type="text"
                    value={providerDraft.apiKeyRef}
                    onChange={(e) => {
                      setProviderDirty(true);
                      setProviderDraft((prev) => ({ ...prev, apiKeyRef: e.target.value }));
                    }}
                    placeholder={UI_COPY.apiKeyRefPlaceholder}
                  />
                </label>
              ) : null}
            </div>
          </details>

          {statusMessage ? <div className="drawer-status">{statusMessage}</div> : null}
          {errorMessage ? <div className="drawer-error">{errorMessage}</div> : null}

          <button type="submit" className="app-btn primary" disabled={saving}>
            {saving ? UI_COPY.saving : UI_COPY.saveProvider}
          </button>
        </form>
      </div>
    </div>
  );
}
