// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it } from "vitest";
import { formatShortDictLabel } from "../../../hooks/useExtraDictTabs.tsx";
import { MdictEntryView } from "../MdictEntryView.tsx";
import {
  buildMdictAssetUrl,
  buildMdictThemeOverrideCss,
  sanitizeMdictHtml,
} from "../sanitizeMdictHtml.ts";

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

describe("sanitizeMdictHtml", () => {
  it("strips scripts, slash-separated handlers, and javascript URLs while preserving mdict/entry/sound", () => {
    const raw = `
      <link rel="stylesheet" href="oald.css">
      <script>alert(1)</script>
      <div onclick="evil()">
        <img/onerror="bad()" src="img/chart.png">
        <a href="entry://embargo">embargo</a>
        <a href="sound://audio/sanction.wav">play</a>
        <a href="&#106;avascript:alert(1)">noop</a>
      </div>
    `;
    const safe = sanitizeMdictHtml(raw, "mdx-oald-1");
    expect(safe).not.toContain("<script");
    expect(safe).not.toContain("onclick");
    expect(safe).not.toContain("onerror");
    expect(safe).not.toContain("javascript:");
    expect(safe).toContain('href="mdict://localhost/mdx-oald-1/oald.css"');
    expect(safe).toContain('src="mdict://localhost/mdx-oald-1/img/chart.png"');
    expect(safe).toContain('href="entry://embargo"');
    expect(safe).toContain('href="sound://audio/sanction.wav"');
  });

  it("normalizes leading slashes, backslashes, and ./ prefixes in mdict asset URLs", () => {
    expect(buildMdictAssetUrl("mdx-1", "\\audio\\go.wav")).toBe(
      "mdict://localhost/mdx-1/audio/go.wav",
    );
    expect(buildMdictAssetUrl("mdx-1", "./oald.css")).toBe(
      "mdict://localhost/mdx-1/oald.css",
    );
  });

  it("preserves literal src= and href= text inside text nodes", () => {
    const safe = sanitizeMdictHtml('<p>Example src="foo.png" href="bar.css"</p>', "mdx-1");
    expect(safe).toContain('Example src="foo.png" href="bar.css"');
    expect(safe).not.toContain("mdict://");
  });

  it("strips #anchor fragments when navigating entry://word#anchor links", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);
    const navigated: string[] = [];

    act(() => {
      root.render(
        createElement(MdictEntryView, {
          dictId: "mdx-1",
          html: '<a href="entry://sanction#pos_verb">sanction</a>',
          theme: "warm-paper",
          onNavigateEntry: (word) => navigated.push(word),
        }),
      );
    });

    const host = container.querySelector(".mdict-shadow-host") as HTMLElement | null;
    const link = host?.shadowRoot?.querySelector("a") as HTMLAnchorElement | null;
    expect(link).not.toBeNull();
    act(() => {
      link!.click();
    });
    expect(navigated).toEqual(["sanction"]);

    act(() => {
      root.unmount();
    });
    container.remove();
  });

  it("strips .mdx suffix even when dictionary title is Dictionary.mdx", () => {
    expect(formatShortDictLabel("Dictionary.mdx", "/tmp/Dictionary.mdx")).toBe("Dictionary");
  });

  it("strips inline backgrounds and near-black/near-white colors on glass surface while keeping layout and accent colors", () => {
    const raw = `
      <div style="background: #fff; background-color: rgb(255, 255, 255); margin: 8px; padding: 4px; color: #222222;">
        <span style="color: #1d5a8a; font-weight: 600;">accent</span>
        <span style="color: black;">dark</span>
        <span style="color: #f8f8f8;">light</span>
      </div>
    `;
    const safe = sanitizeMdictHtml(raw, "mdx-1", "glass");
    expect(safe).not.toContain("background");
    expect(safe).toContain("margin: 8px");
    expect(safe).toContain("padding: 4px");
    expect(safe).toContain("font-weight: 600");
    expect(safe).toMatch(/color:\s*(?:#1d5a8a|rgb\(29,\s*90,\s*138\))/i);
    expect(safe).not.toContain("color: black");
    expect(safe).not.toContain("#222222");
    expect(safe).not.toContain("#f8f8f8");
    expect(safe).not.toContain("rgb(34, 34, 34)");
    expect(safe).not.toContain("rgb(248, 248, 248)");
  });

  it("emits transparent dark glass override CSS and places override style after MDX HTML", () => {
    const css = buildMdictThemeOverrideCss("warm-paper", "glass");
    expect(css).toContain("background: transparent !important");
    expect(css).toContain("color: rgba(255, 255, 255, 0.92) !important");
    expect(css).toContain("color-scheme: dark");
    expect(css).toContain("div, section, article, table, tr, td, p, ul, ol, li { background-color: transparent !important; }");
    expect(css).toContain("color: #60a5fa !important");
    expect(css).toContain("background: rgba(248, 250, 252, 0.90)");

    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);
    act(() => {
      root.render(
        createElement(MdictEntryView, {
          dictId: "mdx-1",
          html: "<style>div { background: white; }</style><div>Entry</div>",
          theme: "warm-paper",
          surface: "glass",
        }),
      );
    });
    const host = container.querySelector(".mdict-shadow-host") as HTMLElement | null;
    const styles = host?.shadowRoot?.querySelectorAll("style") ?? [];
    expect(styles.length).toBe(2);
    expect(styles[1]?.textContent).toContain("background: transparent !important");

    act(() => {
      root.unmount();
    });
    container.remove();
  });
});
