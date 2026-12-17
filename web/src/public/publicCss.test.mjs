// What the public pages without script rely on in public.css.
/* global URL */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

describe("public.css", () => {
  it("moves the feedback form's honeypot off-screen, not out of the page", () => {
    // Some bots skip fields that are display:none (#542).
    const rule = css().match(/\.feedback-hp \{([^}]*)\}/)?.[1] ?? "";
    expect(rule).toContain("position: absolute;");
    expect(rule).toContain("left: -10000px;");
    expect(rule).not.toMatch(/display|visibility/);
  });

  it("has no transition or animation", () => {
    expect(css()).not.toMatch(/\b(transition|animation)\s*:/);
  });
});

function css() {
  return readFileSync(new URL("public.css", import.meta.url), "utf8");
}
