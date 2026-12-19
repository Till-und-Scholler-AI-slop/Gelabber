import { describe, expect, it } from "vitest";

import { codeTokens } from "./codeTokens.ts";
import cases from "./textPreview.cases.json";
import {
  fileLanguage,
  previewText,
  textLines,
  tokenLines,
} from "./textPreview.ts";

describe("preview of a text file", () => {
  it.each(cases)("$name", ({ text, lines, shown, more }) => {
    expect(previewText(text, lines)).toEqual({ shown, more });
  });

  it("colours by the extension, in any case", () => {
    expect(fileLanguage("main.rs")).toBe("rs");
    expect(fileLanguage("INDEX.TS")).toBe("ts");
    expect(fileLanguage("Makefile")).toBe("");
    expect(fileLanguage(".gitignore")).toBe("");
  });

  it("keeps every line and its colours when the colours span lines", () => {
    const source = 'a = 1 /* eins\n\nzwei */ + "x"\r\n';
    const lines = textLines(source);
    const coloured = tokenLines(codeTokens("ts", lines.join("\n")));
    expect(
      coloured.map((line) => line.map(({ text }) => text).join("")),
    ).toEqual(lines);
    expect(coloured[0]!.at(-1)).toEqual({ kind: "comment", text: "/* eins" });
    expect(coloured[1]).toEqual([]);
    expect(coloured[2]![0]).toEqual({ kind: "comment", text: "zwei */ " });
  });
});
