import DOMPurify from "dompurify";
import type { CardTheme } from "../../domain/themes.ts";
import type { DictSurface } from "../../domain/wordLookupViewModel.ts";

const EXTERNAL_OR_SPECIAL_URI_RE =
  /^(?:https?:|data:|blob:|mdict:|entry:|sound:|#|mailto:)/i;

const ALLOWED_MDICT_URI_RE =
  /^(?:(?:https?|mdict|entry|sound|data|blob|mailto):|#|(?![a-z][a-z0-9+.-]*:))/i;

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

export function buildMdictThemeOverrideCss(
  theme: CardTheme,
  surface: DictSurface = "card",
): string {
  if (surface === "glass") {
    return `
      :host { display: block; background: rgba(247, 245, 240, 0.96) !important; color: #1f2328 !important; color-scheme: light; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", sans-serif; font-size: 13px; line-height: 1.58; padding: 12px 14px; border-radius: 10px; box-shadow: 0 2px 10px rgba(0, 0, 0, 0.22), inset 0 0 0 1px rgba(255, 255, 255, 0.65); }
      body, html { background: transparent !important; color: inherit !important; margin: 0; padding: 0; }
      a { color: #1d5a8a; }
      img { max-width: 100%; height: auto; }
    `;
  }
  if (theme === "oxford-navy") {
    return `
      :host { display: block; background: #111b2d !important; color: #e8eef7 !important; color-scheme: dark; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", sans-serif; font-size: 13px; line-height: 1.55; padding: 10px 12px; border-radius: 9px; }
      body, html { background: transparent !important; color: inherit !important; margin: 0; padding: 0; }
      a { color: #7cc4ff !important; }
      img { max-width: 100%; height: auto; filter: brightness(0.92) contrast(1.05); }
    `;
  }
  const palette: Readonly<
    Record<Exclude<CardTheme, "oxford-navy">, { bg: string; fg: string; accent: string }>
  > = {
    "warm-paper": { bg: "#f3ede3", fg: "#241f1a", accent: "#1d5a8a" },
    "sage-study": { bg: "#ecf4ef", fg: "#1a2a22", accent: "#195e8c" },
    "editorial-slate": { bg: "#f4f7fa", fg: "#182230", accent: "#1361a8" },
  };
  const colors = palette[theme];
  return `
    :host { display: block; background: ${colors.bg} !important; color: ${colors.fg} !important; color-scheme: light; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", sans-serif; font-size: 13px; line-height: 1.55; padding: 10px 12px; border-radius: 9px; }
    body, html { background: transparent !important; color: inherit !important; margin: 0; padding: 0; }
    a { color: ${colors.accent} !important; }
    img { max-width: 100%; height: auto; }
  `;
}
