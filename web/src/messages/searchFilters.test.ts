import { describe, expect, it } from "vitest";

import {
  askedAt,
  dayStart,
  dropFilters,
  filtersIn,
  looksFor,
  peopleFor,
  personValue,
  pickAt,
  putFilter,
  readSearch,
  type FilterKey,
} from "./searchFilters.ts";
import cases from "./searchFilters.cases.json";

const { people } = cases;

describe("the filters typed into a search", () => {
  it.each(cases.reads)("reads $text", ({ text, ...wanted }) => {
    expect(readSearch(text, people)).toEqual({ has: [], ...wanted });
  });

  it.each(cases.tokens)("names $person as $value", ({ person, value }) => {
    const of = people.find(({ id }) => id === person)!;
    expect(personValue(of, people)).toBe(value);
    expect(readSearch(`from:${value}`, people).author).toBe(person);
  });

  it.each(cases.puts)("puts $key:$value into $text", (entry) => {
    expect(putFilter(entry.text, entry.key as FilterKey, entry.value)).toBe(
      entry.then,
    );
  });

  it("asks the server only for something", () => {
    expect(looksFor(readSearch("from:an", people))).toBe(false);
    expect(looksFor(readSearch("has:link", people))).toBe(true);
    expect(looksFor(readSearch("Snacks", people))).toBe(true);
  });

  it("drops a filter and keeps the words", () => {
    expect(
      dropFilters("gute has:link Snacks before:2026-01-01 has:image", ["has"]),
    ).toBe("gute Snacks before:2026-01-01");
    expect(filtersIn("a has:link from:ben", people)).toEqual([
      { key: "has", has: "link" },
      { key: "from", person: people[1] },
    ]);
  });

  it("suggests for what is typed at the caret", () => {
    const asked = (text: string, caret = text.length) =>
      askedAt(text, caret, people);
    expect(asked("")).toEqual({ for: "key", word: "" });
    expect(asked("Snacks Fr")).toEqual({ for: "key", word: "fr" });
    expect(asked("a")).toBeNull();
    expect(asked("Snacks ")).toBeNull();
    expect(asked("from:a Snacks", 6)).toEqual({
      for: "value",
      key: "from",
      value: "a",
      done: false,
    });
    expect(asked("has:link")).toMatchObject({ value: "link", done: true });
    expect(pickAt("Snacks fr", 9, "from", "")).toBe("Snacks from:");
    expect(pickAt("from:a Snacks", 6, "from", "ben")).toBe("Snacks from:ben ");
    expect(peopleFor("be", people).map((one) => one.name)).toEqual([
      "Ben",
      "ben",
      "Anna Berg",
    ]);
    expect(peopleFor("@anna.", people).map((one) => one.name)).toEqual([
      "Anna Berg",
    ]);
  });

  it("begins a day at the reader's midnight", () => {
    const start = dayStart("2026-03-01");
    expect([start.getDate(), start.getHours(), start.getMinutes()]).toEqual([
      1, 0, 0,
    ]);
    expect(dayStart("2026-02-28", 1)).toEqual(start);
  });
});
