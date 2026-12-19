import { describe, expect, it } from "vitest";

import languages from "./codeLanguages.json";
import cases from "./codeTokens.cases.json";
import { codeTokens } from "./codeTokens.ts";

describe("code tokens", () => {
  // The desktop app is held to the same cases
  // (desktop/ui/src/screens/chat/code_tokens.rs).
  it.each(cases)("$what", ({ lang, source, tokens }) => {
    expect(
      codeTokens(lang, source).map(({ kind, text }) => [kind, text]),
    ).toEqual(tokens);
  });

  it("never changes a character, wherever the code breaks off", () => {
    const changed: string[] = [];
    for (const { names } of languages)
      for (const { source } of cases)
        for (let end = 0; end <= source.length; end++) {
          const part = source.slice(0, end);
          const joined = codeTokens(names[0], part)
            .map(({ text }) => text)
            .join("");
          if (joined !== part) changed.push(`${names[0]}: ${part}`);
        }
    expect(changed).toEqual([]);
  });

  it("knows each name once", () => {
    const names = languages.flatMap((language) => language.names);
    expect(new Set(names).size).toBe(names.length);
  });
});
