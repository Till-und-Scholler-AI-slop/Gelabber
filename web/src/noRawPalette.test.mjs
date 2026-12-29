// Components take their colours from the Living Room tokens (--lr-*, or the
// lr-* Tailwind colours that map to them), so account themes reach every
// surface. Raw Tailwind palette classes ignore the theme.
/* global URL */
import { readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const src = fileURLToPath(new URL(".", import.meta.url));
const RAW = /\b(?:bg-white|(?:neutral|red|emerald|amber)-\d{2,3})\b/g;

/** Component files by path under src, with the raw palette classes in each. */
function rawPaletteUse() {
  return readdirSync(src, { recursive: true, withFileTypes: true })
    .filter(
      (entry) =>
        entry.isFile() &&
        entry.name.endsWith(".tsx") &&
        !entry.name.includes(".test."),
    )
    .map((entry) => {
      const path = join(entry.parentPath, entry.name);
      return {
        file: relative(src, path).split(sep).join("/"),
        classes: [...new Set(readFileSync(path, "utf8").match(RAW) ?? [])],
      };
    });
}

describe("raw Tailwind palette classes", () => {
  const files = rawPaletteUse();

  it("finds the component files", () => {
    expect(files.map((f) => f.file)).toContain("components/Modal.tsx");
  });

  it("appear in no component", () => {
    const offenders = files
      .filter((f) => f.classes.length > 0)
      .map((f) => `${f.file}: ${f.classes.join(", ")}`);
    expect(offenders).toEqual([]);
  });
});
