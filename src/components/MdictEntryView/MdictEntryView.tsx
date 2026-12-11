import { useEffect, useRef } from "react";
import type { CardTheme } from "../../domain/themes.ts";
import type { DictSurface } from "../../domain/wordLookupViewModel.ts";
import {
  buildMdictAssetUrl,
  buildMdictThemeOverrideCss,
  sanitizeMdictHtml,
} from "./sanitizeMdictHtml.ts";

export interface MdictEntryViewProps {
  readonly dictId: string;
  readonly html: string;
  readonly theme: CardTheme;
  readonly surface?: DictSurface;
  readonly onNavigateEntry?: (headword: string) => void;
}

export function MdictEntryView({
  dictId,
  html,
  theme,
  surface = "card",
  onNavigateEntry,
}: MdictEntryViewProps) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const shadowRef = useRef<ShadowRoot | null>(null);
  const navRef = useRef(onNavigateEntry);
  navRef.current = onNavigateEntry;

  useEffect(() => {
    const host = hostRef.current;
    if (!host) {
      return;
    }
    if (!shadowRef.current) {
      shadowRef.current = host.attachShadow({ mode: "open" });
    }
    const shadow = shadowRef.current;
    const safeHtml = sanitizeMdictHtml(html, dictId, surface);
    const themeCss = buildMdictThemeOverrideCss(theme, surface);
    shadow.innerHTML = `${safeHtml}<style>${themeCss}</style>`;

    const handleClick = (event: Event) => {
      const target = event.target;
      if (!(target instanceof Element)) {
        return;
      }
      const anchor = target.closest("a");
      if (!anchor) {
        return;
      }
      const href = anchor.getAttribute("href") ?? "";
      if (href.startsWith("entry://")) {
        event.preventDefault();
        const rawTarget = href.slice("entry://".length);
        if (rawTarget.startsWith("#")) {
          const anchorId = rawTarget.slice(1);
          if (anchorId) {
            shadow.getElementById(anchorId)?.scrollIntoView({ behavior: "smooth", block: "nearest" });
          }
          return;
        }
        let word = rawTarget;
        try {
          word = decodeURIComponent(rawTarget);
        } catch {
          word = rawTarget;
        }
        const [headwordPart] = word.split("#");
        const trimmed = (headwordPart ?? "").trim();
        if (trimmed) {
          navRef.current?.(trimmed);
        }
      } else if (href.startsWith("sound://")) {
        event.preventDefault();
        const audioPath = href.slice("sound://".length).trim();
        if (audioPath && typeof Audio !== "undefined") {
          const audio = new Audio(buildMdictAssetUrl(dictId, audioPath));
          void audio.play().catch(() => {});
        }
      }
    };

    shadow.addEventListener("click", handleClick);
    return () => {
      shadow.removeEventListener("click", handleClick);
    };
  }, [dictId, html, surface, theme]);

  return <div ref={hostRef} className="mdict-shadow-host" />;
}
