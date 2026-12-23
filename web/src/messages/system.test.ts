import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { systemText, type LineNames } from "./system.ts";

const author = { id: "u-ben", name: "Ben", avatar_url: null };
const line = (
  kind: string,
  params: Record<string, unknown>,
  nameOf?: LineNames,
) =>
  systemText(
    { system: { kind, params }, content: "from the server", author },
    nameOf,
  );
const ended = (winners: unknown, question: unknown = "Pizza?") =>
  line("poll_ended", { question, winners });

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
    expect(line("later", {})).toBe("from the server");
    expect(ended("Ja")).toBe("from the server");
    expect(ended([], 1)).toBe("from the server");
  });
});

// GEL-311: who renamed a group, whom someone added, who left.
describe("the lines of a group", () => {
  afterEach(() => setLocale("de"));
  const anna = { id: "u-anna", name: "Anna" };
  const ben = { id: "u-ben", name: "Ben" };
  const cem = { id: "u-cem", name: "Cem" };

  it("says them in German and English", () => {
    expect(line("group_renamed", { by: anna, name: "Wanderfreunde" })).toBe(
      "Anna hat die Gruppe in „Wanderfreunde“ umbenannt.",
    );
    expect(line("group_renamed", { by: anna, name: null })).toBe(
      "Anna hat den Gruppennamen entfernt.",
    );
    expect(line("group_added", { by: anna, users: [ben, cem] })).toBe(
      "Anna hat Ben und Cem hinzugefügt.",
    );
    expect(line("group_left", { user: ben })).toBe(
      "Ben hat die Gruppe verlassen.",
    );
    setLocale("en");
    expect(line("group_renamed", { by: anna, name: "Hikers" })).toBe(
      "Anna renamed the group to “Hikers”.",
    );
    expect(line("group_renamed", { by: anna, name: null })).toBe(
      "Anna removed the group name.",
    );
    expect(line("group_added", { by: anna, users: [ben] })).toBe(
      "Anna added Ben.",
    );
    expect(line("group_left", { user: ben })).toBe("Ben left the group.");
  });

  it("names someone the reader knows by their current name", () => {
    const current = (person: { id: string; name: string }) =>
      person.id === "u-ben" ? "Benjamin" : person.name;
    expect(line("group_added", { by: anna, users: [ben] }, current)).toBe(
      "Anna hat Benjamin hinzugefügt.",
    );
  });

  it("shows the server's text for what it cannot read", () => {
    expect(line("group_renamed", { name: "x" })).toBe("from the server");
    expect(line("group_added", { by: anna, users: [] })).toBe(
      "from the server",
    );
    expect(line("group_left", { user: { id: 1 } })).toBe("from the server");
  });
});

// GEL-138: who joined is the line's author, by the name they have now.
describe("the line that someone joined", () => {
  afterEach(() => setLocale("de"));

  it("names its author in German and English", () => {
    expect(line("member_joined", {})).toBe("Ben ist dem Server beigetreten.");
    expect(line("member_joined", {}, () => "Benni")).toBe(
      "Benni ist dem Server beigetreten.",
    );
    setLocale("en");
    expect(line("member_joined", {})).toBe("Ben joined the server.");
  });
});

// GEL-322: the line a call leaves in its conversation.
describe("the line of a call", () => {
  afterEach(() => setLocale("de"));
  const anna = { id: "u-anna", name: "Anna" };
  const call = (seconds: number | null, viewer?: string) =>
    systemText(
      {
        system: { kind: "call", params: { by: anna, seconds, missed: [] } },
        content: "from the server",
        author,
      },
      undefined,
      viewer,
    );

  it("says who called and for how long, or that nobody took it", () => {
    expect(call(12 * 60 + 5, "u-ben")).toBe("Anruf von Anna · 12 Min.");
    expect(call(3600 + 5 * 60, "u-ben")).toBe("Anruf von Anna · 1 Std. 5 Min.");
    expect(call(7200, "u-ben")).toBe("Anruf von Anna · 2 Std.");
    expect(call(45, "u-ben")).toBe("Anruf von Anna · 45 Sek.");
    expect(call(null, "u-ben")).toBe("Verpasster Anruf von Anna");
    setLocale("en");
    expect(call(12 * 60, "u-ben")).toBe("Call from Anna · 12 min");
    expect(call(null)).toBe("Missed call from Anna");
  });

  it("tells the caller about their own call", () => {
    expect(call(12 * 60, "u-anna")).toBe("Du hast angerufen · 12 Min.");
    expect(call(null, "u-anna")).toBe("Du hast angerufen · keine Antwort");
    setLocale("en");
    expect(call(12 * 60, "u-anna")).toBe("You called · 12 min");
    expect(call(null, "u-anna")).toBe("You called · no answer");
  });
});
