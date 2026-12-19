import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { systemText } from "./system.ts";

const ended = (winners: unknown, question: unknown = "Pizza?") =>
  systemText(
    { kind: "poll_ended", params: { question, winners } },
    "from the server",
  );

describe("the line at the end of a poll", () => {
  afterEach(() => setLocale("de"));

  it("names the winner, all of a tie, or that nobody voted", () => {
    expect(ended(["Ja"])).toBe(
      "Die Umfrage „Pizza?“ ist beendet. Gewonnen hat „Ja“.",
    );
    expect(ended(["Ja", "Nein", "Egal"])).toBe(
      "Die Umfrage „Pizza?“ ist beendet. Gleichstand zwischen „Ja“, „Nein“ und „Egal“.",
    );
    expect(ended([])).toBe(
      "Die Umfrage „Pizza?“ ist beendet. Niemand hat abgestimmt.",
    );
    setLocale("en");
    expect(ended(["Yes", "No"])).toBe(
      "The poll “Pizza?” has ended. It is a tie between “Yes” and “No”.",
    );
  });

  it("shows the server's text for what it cannot read", () => {
    expect(systemText({ kind: "later", params: {} }, "from the server")).toBe(
      "from the server",
    );
    expect(ended("Ja")).toBe("from the server");
    expect(ended([], 1)).toBe("from the server");
  });
});
