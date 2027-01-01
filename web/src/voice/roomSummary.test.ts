import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { useLocale } from "../i18n/locale.ts";

import { liveSentence, nameList } from "./roomSummary.ts";

describe("a list of names", () => {
  it("shortens from the fourth on", () => {
    expect(nameList(["Mia", "Lena"])).toBe("Mia und Lena");
    expect(nameList(["Jonas", "Mira", ...Array<string>(22).fill("X")])).toBe(
      "Jonas, Mira und 22 weitere",
    );
  });

  it("lists three by name", () => {
    expect(nameList(["Mia", "Lena", "Kim"])).toBe("Mia, Lena und Kim");
  });

  it("says who is live, the viewer first", () => {
    expect(liveSentence(["Mia"], false)).toBe("Mia ist live");
    expect(liveSentence(["Mia", "Lena"], false)).toBe("Mia und Lena sind live");
    expect(liveSentence(["Du"], true)).toBe("Du bist live");
    expect(liveSentence(["Du", "Mia"], true)).toBe("Du und Mia seid live");
  });
});

describe("in English", () => {
  beforeEach(() => useLocale.setState({ locale: "en" }));
  afterEach(() => useLocale.setState({ locale: "de" }));

  it("lists names and says who is live", () => {
    expect(nameList(["Mia", "Lena", "Kim", "Jo"])).toBe("Mia, Lena and 2 more");
    expect(liveSentence(["You", "Mia"], true)).toBe("You and Mia are live");
    expect(liveSentence(["Mia"], false)).toBe("Mia is live");
  });
});
