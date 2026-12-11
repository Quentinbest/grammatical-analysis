import DOMPurify from "dompurify";
import type { CardTheme } from "../../domain/themes.ts";
import type { DictSurface } from "../../domain/wordLookupViewModel.ts";

const EXTERNAL_OR_SPECIAL_URI_RE =
  /^(?:https?:|data:|blob:|mdict:|entry:|sound:|#|mailto:)/i;

const ALLOWED_MDICT_URI_RE =
  /^(?:(?:https?|mdict|entry|sound|data|blob|mailto):|#|(?![a-z][a-z0-9+.-]*:))/i;

const MONOCHROME_NAMED_COLORS = new Set([
  "black",
  "white",
  "windowtext",
  "canvastext",
  "gray",
  "grey",
  "darkgray",
  "darkgrey",
  "dimgray",
  "dimgrey",
  "lightgray",
  "lightgrey",
  "silver",
  "whitesmoke",
  "snow",
  "ivory",
  "ghostwhite",
  "gainsboro",
]);

function parseRgbChannels(rawColor: string): readonly [number, number, number] | null {
  const normalized = rawColor.trim().toLowerCase();
  const rgbMatch = /^rgba?\(\s*(\d+(?:\.\d+)?)\s*[,\s]\s*(\d+(?:\.\d+)?)\s*[,\s]\s*(\d+(?:\.\d+)?)/.exec(
    normalized,
  );
  if (rgbMatch?.[1] && rgbMatch[2] && rgbMatch[3]) {
    return [Number(rgbMatch[1]), Number(rgbMatch[2]), Number(rgbMatch[3])];
  }

  const hexMatch = /^#([0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(normalized);
  if (!hexMatch?.[1]) {
    return null;
  }
  const hex = hexMatch[1];
  if (hex.length === 3 || hex.length === 4) {
    const r = Number.parseInt(hex[0]! + hex[0]!, 16);
    const g = Number.parseInt(hex[1]! + hex[1]!, 16);
    const b = Number.parseInt(hex[2]! + hex[2]!, 16);
    return [r, g, b];
  }
  const r = Number.parseInt(hex.slice(0, 2), 16);
  const g = Number.parseInt(hex.slice(2, 4), 16);
  const b = Number.parseInt(hex.slice(4, 6), 16);
  return [r, g, b];
}

function isNearBlackOrWhiteMonochrome(rawColor: string): boolean {
  const trimmed = rawColor.trim().toLowerCase();
  if (!trimmed) {
    return false;
  }
  if (MONOCHROME_NAMED_COLORS.has(trimmed)) {
    return true;
  }
  const channels = parseRgbChannels(trimmed);
  if (!channels) {
    return false;
  }
  const [r, g, b] = channels;
  const maxChannel = Math.max(r, g, b);
  const minChannel = Math.min(r, g, b);
  if (maxChannel - minChannel > 24) {
    return false;
  }
  const luminance = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  return luminance <= 0.35 || luminance >= 0.78;
}

export function buildMdictAssetUrl(dictId: string, assetPath: string): string {
  const clean = assetPath.replaceAll("\\", "/").replace(/^(?:\.\/|\/)+/, "");
  return `mdict://localhost/${encodeURIComponent(dictId)}/${clean}`;
}

export function sanitizeMdictHtml(
  rawHtml: string,
  dictId: string,
  surface: DictSurface = "card",
): string {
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

  if (surface === "glass") {
    const styledElements = tpl.content.querySelectorAll("[style]");
    for (const el of styledElements) {
      if (!(el instanceof HTMLElement)) {
        continue;
      }
      el.style.removeProperty("background");
      el.style.removeProperty("background-color");
      const inlineColor = el.style.getPropertyValue("color");
      if (inlineColor && isNearBlackOrWhiteMonochrome(inlineColor)) {
        el.style.removeProperty("color");
      }
      if ((el.getAttribute("style") ?? "").trim().length === 0) {
        el.removeAttribute("style");
      }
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
      :host { display: block; background: transparent !important; color: rgba(255, 255, 255, 0.92) !important; color-scheme: dark; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "PingFang SC", sans-serif; font-size: 13px; line-height: 1.55; padding: 4px 0; }
      body, html { background: transparent !important; color: inherit !important; margin: 0; padding: 0; }
      div, section, article, table, tr, td, p, ul, ol, li { background-color: transparent !important; }
      a { color: #60a5fa !important; }
      img { max-width: 100%; height: auto; background: rgba(248, 250, 252, 0.90); border-radius: 4px; padding: 2px 4px; }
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
