import DOMPurify from "dompurify";
import type { CardTheme } from "../../domain/themes.ts";

const EXTERNAL_OR_SPECIAL_URI_RE =
  /^(?:https?:|data:|blob:|mdict:|entry:|sound:|#|mailto:)/i;

const ALLOWED_MDICT_URI_RE =
  /^(?:(?:https?|mdict|entry|sound|data|blob|mailto):|#|(?![a-z][a-z0-9+.-]*:))/i;

const PREFERS_DARK_MEDIA_RE = /\(\s*prefers-color-scheme\s*:\s*dark\s*\)/gi;

export function buildMdictAssetUrl(dictId: string, assetPath: string): string {
  const clean = assetPath.replaceAll("\\", "/").replace(/^(?:\.\/|\/)+/, "");
  return `mdict://localhost/${encodeURIComponent(dictId)}/${clean}`;
}

export function sanitizeMdictHtml(rawHtml: string, dictId: string): string {
  const purified = DOMPurify.sanitize(rawHtml, {
    FORCE_BODY: true,
    ADD_TAGS: ["link"],
    ADD_ATTR: ["rel", "href", "src", "target"],
    FORBID_TAGS: ["script", "iframe", "object", "embed", "applet", "base", "meta"],
    ALLOWED_URI_REGEXP: ALLOWED_MDICT_URI_RE,
  });
  if (typeof document === "undefined") {
    return purified;
  }
  const tpl = document.createElement("template");
  tpl.innerHTML = purified;
  const styles = tpl.content.querySelectorAll("style");
  for (const styleEl of styles) {
    if (styleEl.textContent && PREFERS_DARK_MEDIA_RE.test(styleEl.textContent)) {
      PREFERS_DARK_MEDIA_RE.lastIndex = 0;
      styleEl.textContent = styleEl.textContent.replace(PREFERS_DARK_MEDIA_RE, "(max-width: 0px)");
    }
  }
  const elements = tpl.content.querySelectorAll("[src], [href]");
  for (const el of elements) {
    for (const attr of ["src", "href"] as const) {
      const value = el.getAttribute(attr);
      if (!value) {
        continue;
      }
      const trimmed = value.trim();
      if (trimmed.length === 0 || EXTERNAL_OR_SPECIAL_URI_RE.test(trimmed)) {
        continue;
      }
      el.setAttribute(attr, buildMdictAssetUrl(dictId, trimmed));
    }
  }
  return tpl.innerHTML;
}

export function buildMdictThemeOverrideCss(theme: CardTheme): string {
  const shadow =
    theme === "oxford-navy"
      ? "0 2px 10px rgba(0, 0, 0, 0.22), inset 0 0 0 1px rgba(255, 255, 255, 0.65)"
      : "0 1px 4px rgba(15, 23, 42, 0.08), inset 0 0 0 1px rgba(15, 23, 42, 0.08)";
  return `
    :host { display: block; background: rgba(247, 245, 240, 0.96) !important; color: #1f2328 !important; color-scheme: light; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", sans-serif; font-size: 13px; line-height: 1.58; padding: 12px 14px; border-radius: 10px; box-shadow: ${shadow}; }
    body, html { background: transparent !important; color: inherit !important; margin: 0; padding: 0; }
    a { color: #1d5a8a; }
    img { max-width: 100%; height: auto; }
  `;
}
