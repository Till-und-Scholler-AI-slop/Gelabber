// The subjects of `:has()` rules in the stylesheets (GEL-783). Chromium
// merges what all `:has()` rules may restyle into one set. One rule whose
// subject could be any element (`:has(…) > *`, `> span`, `> :not(.a)`) makes
// it restyle most of the page for each inserted element and each typed key.
/* global URL */
import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "vitest";

const src = new URL("./", import.meta.url);
const sheets = readdirSync(src, { recursive: true })
  .filter((name) => name.endsWith(".css"))
  .map((name) => ({ name, css: readFileSync(new URL(name, src), "utf8") }));

/** Splits where `separator` matches, but not inside brackets. */
function splitOutside(text, separator) {
  const parts = [""];
  let depth = 0;
  for (const char of text) {
    if (/[([]/.test(char)) depth += 1;
    if (/[)\]]/.test(char)) depth -= 1;
    if (depth === 0 && separator.test(char)) parts.push("");
    else parts[parts.length - 1] += char;
  }
  return parts.map((part) => part.trim()).filter(Boolean);
}
const compounds = (selector) => splitOutside(selector, /[\s>+~]/);

/** Whether a compound names what it matches: a class, an id, an attribute or
 *  a tag few pages have many of. Other tags are all over the page, and
 *  `:not()` only says what it is not. In `:is()` each choice must name
 *  something. */
function isNamed(compound) {
  if (/^(?:th|td|input)\b/.test(compound)) return true;
  const outside = compound.replace(
    /\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)/g,
    "",
  );
  if (/[.#[]/.test(outside)) return true;
  const choices = /:(?:is|where)\((.*)\)/s.exec(compound)?.[1];
  return (
    choices !== undefined &&
    splitOutside(choices, /,/).every((choice) =>
      isNamed(compounds(choice).at(-1)),
    )
  );
}

/** Selectors that restyle an unnamed element because of another's `:has()`. */
function broadHasSelectors(css) {
  return [...css.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{};]+)\{/g)]
    .filter(([, prelude]) => !prelude.trim().startsWith("@"))
    .flatMap(([, prelude]) => splitOutside(prelude, /,/))
    .filter((selector) => {
      const parts = compounds(selector);
      const subject = parts.pop();
      return parts.some((part) => part.includes(":has(")) && !isNamed(subject);
    })
    .map((selector) => selector.replace(/\s+/g, " "));
}

describe("the subjects of :has() rules", () => {
  it("name the elements they style", () => {
    expect(sheets.map(({ name }) => name)).toContain("components/chat.css");
    const offenders = sheets.flatMap(({ name, css }) =>
      broadHasSelectors(css).map((selector) => `${name}: ${selector}`),
    );
    expect(
      offenders,
      "Each makes Chromium restyle the page for every inserted element. End " +
        "the selector in a class: `:has(…) > :is(.a, .b)`, not `> *`, " +
        "`> span` or `> :not(.c)`. Where the elements have no class in " +
        "common, give them one, or set an attribute on the parent instead " +
        "of asking `:has()`.",
    ).toEqual([]);
  });

  it("are recognised when they are broad", () => {
    const broad = [
      ".a:has(.b) > *",
      ".a:has(.b) .c > span",
      ".a:has(> .b) > :not(.b, .c)",
      ".a:has(.b) > :not(dialog, :has(.b))",
      ".a:not(:has(.b)) :is(.c, svg)",
      ".a:has(~ .b):hover",
    ];
    const named = [
      ".a:has(.b)",
      "label:has(:checked)",
      ".a:has(.b) :is(\n.c,\n.d\n)",
      ".a:has(.b) .c:not(.d)::after",
      ".a:has(.b) > :is(.c, .d:not(.e))",
      '.a:has(.b) > [data-x="y"]',
      ".a:has(.b) > :where(th, td)",
      ".a .b > *",
    ];
    const css = [...broad, ...named].map((s) => `${s} { color: red; }`);
    expect(
      broadHasSelectors(`@media (hover: hover) { ${css.join("\n")} }`),
    ).toEqual(broad.slice(0, 5));
  });
});
