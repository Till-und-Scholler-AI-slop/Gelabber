// Reduced motion in the app's stylesheets (GEL-252). `data-reduced-motion`
// on <html> carries the person's choice, else the system's; a media query
// would stop animations for someone who chose "Nicht reduzieren". The public
// pages have no settings and keep their media queries.
/* global URL */
import { readFileSync, readdirSync } from "node:fs";
import { expect, it } from "vitest";

const src = new URL("./", import.meta.url);

it("the app's stylesheets ask the attribute, not the system", () => {
  const sheets = readdirSync(src, { recursive: true }).filter(
    (name) => name.endsWith(".css") && !name.startsWith("public/"),
  );
  expect(sheets).toContain("index.css");
  const offenders = [...sheets, "../index.html"].filter((name) =>
    /@media[^{;]*prefers-reduced-motion/.test(
      readFileSync(new URL(name, src), "utf8"),
    ),
  );
  expect(
    offenders,
    'Use `html[data-reduced-motion="true"]`; index.css already stops every ' +
      "animation and transition under it.",
  ).toEqual([]);
});
