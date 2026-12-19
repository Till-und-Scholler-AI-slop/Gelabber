import { describe, expect, it } from "vitest";

import cases from "./formatting.cases.json";
import {
  hasFormat,
  toggleFormat,
  type Draft,
  type Format,
} from "./formatting.ts";

/** `‹` and `›` stand for the ends of the selection. */
function read(marked: string): Draft {
  const start = marked.indexOf("‹");
  const end = marked.indexOf("›") - 1;
  return { text: marked.replace(/[‹›]/g, ""), start, end };
}
const show = ({ text, start, end }: Draft) =>
  `${text.slice(0, start)}‹${text.slice(start, end)}›${text.slice(end)}`;

// The desktop app is held to the same cases
// (desktop/ui/src/screens/chat/formatting.rs).
describe.each(cases)("$what", ({ format, before, after, again }) => {
  it("sets or takes the marks, and back", () => {
    const set = toggleFormat(read(before), format as Format);
    expect(show(set)).toBe(after);
    expect(show(toggleFormat(set, format as Format))).toBe(again ?? before);
  });
});

it("says whether the selected text has a format", () => {
  expect(hasFormat(read("ein **‹Wort›**"), "bold")).toBe(true);
  expect(hasFormat(read("ein **‹Wort›**"), "italic")).toBe(false);
  expect(hasFormat(read("> ‹a\nb›"), "quote")).toBe(false);
});
