// public.css carries the website's own light and dark visual language
// (GEL-535), honours reduced motion, avoids `transition: all`, and keeps the
// feedback honeypot off-screen rather than display:none.
/* global URL */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

describe("public.css", () => {
  it("defines its own Tokyo Night dark & light colour tokens without old app tokens", () => {
    const text = css();
    expect(text).toContain("color-scheme: dark light;");
    expect(text).toContain("@media (prefers-color-scheme: light)");
    expect(text).toContain(':root[data-theme="light"]');
    expect(text).toContain(':root[data-theme="dark"]');
    expect(text).toContain(":root:has(#site-theme-dark:checked)");
    expect(text).toContain(":root:has(#site-theme-light:checked)");
    expect(text).toContain("--tn-bg:");
    expect(text).toContain("--tn-blue:");
    expect(text).toContain("--tn-coral:");
    expect(text).toContain("--tn-green:");
    expect(text).not.toMatch(/--lr-/);
  });

  it("moves the feedback form's honeypot off-screen, not out of the page", () => {
    // Some bots skip fields that are display:none (#542).
    const rule = css().match(/\.feedback-hp \{([^}]*)\}/)?.[1] ?? "";
    expect(rule).toContain("position: absolute;");
    expect(rule).toContain("left: -10000px;");
    expect(rule).not.toMatch(/display|visibility/);
  });

  it("honours reduced motion and never uses transition: all", () => {
    const text = css();
    expect(text).toContain("@media (prefers-reduced-motion: reduce)");
    expect(text).not.toMatch(/\btransition\s*:\s*all\b/i);
  });
});

function css() {
  return readFileSync(new URL("public.css", import.meta.url), "utf8");
}
