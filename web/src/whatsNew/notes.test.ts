// notes.json is written by hand at each release (the release skill); the
// app and the desktop release read it as this test describes it.
import { describe, expect, it } from "vitest";

import notes from "./notes.json";

const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;

function sentences(text: string): number {
  return text.split(/(?<=[.!?])\s+/).filter((s) => s.trim() !== "").length;
}

function compare(a: string, b: string): number {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  return x![0]! - y![0]! || x![1]! - y![1]! || x![2]! - y![2]!;
}

describe("the members' notes", () => {
  it("have one entry per version, newest first", () => {
    expect(notes.length).toBeGreaterThan(0);
    for (const entry of notes) expect(entry.version).toMatch(SEMVER);
    for (let i = 1; i < notes.length; i++)
      expect(compare(notes[i - 1]!.version, notes[i]!.version)).toBeGreaterThan(
        0,
      );
  });

  it("say it in German and English, in two to five sentences each", () => {
    for (const entry of notes as unknown[]) {
      expect(Object.keys(entry as object).sort()).toEqual([
        "de",
        "en",
        "version",
      ]);
      const { de, en } = entry as { de: unknown; en: unknown };
      for (const text of [de, en]) {
        expect(typeof text).toBe("string");
        expect(sentences(text as string)).toBeGreaterThanOrEqual(2);
        expect(sentences(text as string)).toBeLessThanOrEqual(5);
      }
    }
  });
});
