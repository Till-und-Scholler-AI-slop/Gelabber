// Headings and labels stand as they are written, not in capitals (GEL-919):
// only the mark of a Live shouts.
/* global URL */
import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";

const src = new URL("./", import.meta.url);
/** The landing page has its own look; GEL-981 redraws the other two. */
const OTHERS = /^public\/|^components\/chat\.css$|^voice\/room\.css$/;

describe("capitals", () => {
  it("are left to the LIVE marks", () => {
    const loud = readdirSync(src, { recursive: true })
      .filter((name) => name.endsWith(".css") && !OTHERS.test(name))
      .flatMap((name) =>
        [
          ...readFileSync(new URL(name, src), "utf8")
            .replace(/\/\*[\s\S]*?\*\//g, "")
            .matchAll(/([^{};]+)\{([^{}]*)\}/g),
        ]
          .filter(
            ([, selector, rule]) =>
              /text-transform:\s*uppercase/.test(rule) &&
              !/live/.test(selector),
          )
          .map(([, selector]) => `${name}: ${selector.trim()}`),
      );
    expect(loud).toEqual([]);
  });
});
