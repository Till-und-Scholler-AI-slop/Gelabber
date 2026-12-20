// Width queries in the app's stylesheets (GEL-259). The Textgröße zooms
// html, and a media query measures the window, not the zoomed page: at 200 %
// in a 1280 px window it still picks the wide layout for a page 640 px wide.
// `@container app` measures the page (body is the container, index.css).
// Scripts ask through useMediaQuery.ts, which turns the page's widths into
// the window's. The public pages have no Textgröße and keep their media
// queries.
/* global URL */
import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";

const src = new URL("./", import.meta.url);
const sheets = readdirSync(src, { recursive: true })
  .filter((name) => name.endsWith(".css") && !name.startsWith("public/"))
  .map((name) => ({
    name,
    css: readFileSync(new URL(name, src), "utf8").replace(
      /\/\*[\s\S]*?\*\//g,
      "",
    ),
  }));

/** `@media` preludes that test the window's width. */
function widthMediaQueries(css) {
  return [...css.matchAll(/@media([^{;]*)\{/g)]
    .map(([, prelude]) => prelude.trim())
    .filter((prelude) =>
      /\((?:min-|max-)?width\s*[:<>=]|[<>=]\s*width\b/.test(prelude),
    );
}

const scripts = readdirSync(src, { recursive: true })
  .filter(
    (name) =>
      /\.tsx?$/.test(name) &&
      !name.startsWith("public/") &&
      !name.includes(".test.") &&
      name !== "components/useMediaQuery.ts",
  )
  .map((name) => ({ name, code: readFileSync(new URL(name, src), "utf8") }));

describe("width queries", () => {
  it("find the app's stylesheets", () => {
    expect(sheets.map(({ name }) => name)).toContain("components/chat.css");
  });

  it("ask the page, not the window", () => {
    const offenders = sheets.flatMap(({ name, css }) =>
      widthMediaQueries(css).map((prelude) => `${name}: @media ${prelude}`),
    );
    expect(
      offenders,
      "Use `@container app (max-width: …)` for a width; keep @media for the " +
        "pointer, hover or height, nested around it where a rule needs both.",
    ).toEqual([]);
  });

  it("recognise the width queries they forbid", () => {
    expect(
      widthMediaQueries(
        "@media (max-width: 800px) {} @media (pointer: coarse), (min-width: 1px) {}" +
          "@media (width <= 600px) {} @media (max-height: 500px) {} @media (hover: none) {}",
      ),
    ).toEqual([
      "(max-width: 800px)",
      "(pointer: coarse), (min-width: 1px)",
      "(width <= 600px)",
    ]);
  });

  it("in scripts go through useMediaQuery", () => {
    expect(scripts.map(({ name }) => name)).toContain(
      "components/sidebarWidths.ts",
    );
    const offenders = scripts
      .filter(
        ({ code }) =>
          /\bmatchMedia\(/.test(code) && /\((?:min-|max-)?width\s*:/.test(code),
      )
      .map(({ name }) => name);
    expect(
      offenders,
      "Use `useMediaQuery` or `matchesMediaQuery` (components/useMediaQuery.ts) " +
        "for a width, so it follows the text size.",
    ).toEqual([]);
  });
});
