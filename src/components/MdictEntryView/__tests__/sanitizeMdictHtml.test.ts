// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it } from "vitest";
import { formatShortDictLabel } from "../../../hooks/useExtraDictTabs.tsx";
import { MdictEntryView } from "../MdictEntryView.tsx";
import { buildMdictAssetUrl, sanitizeMdictHtml } from "../sanitizeMdictHtml.ts";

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
});
