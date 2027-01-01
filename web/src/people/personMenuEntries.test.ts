// The person menu as data (GEL-313): which entries, in which order, for
// each relation, place, the own person, a blocked and a deleted account.
// The native app's `person_menu_entries` lists the same.
import { describe, expect, it, vi } from "vitest";

import type { MenuEntry } from "../components/rowMenuEntries.ts";
import {
  personMenuEntries,
  type PersonMenuActions,
  type PersonMenuContext,
} from "./personMenuEntries.ts";

const actions = (): PersonMenuActions => ({
  profile: vi.fn(),
  message: vi.fn(),
  mention: vi.fn(),
  addFriend: vi.fn(),
  acceptFriend: vi.fn(),
  withdrawRequest: vi.fn(),
  removeFriend: vi.fn(),
  setNickname: vi.fn(),
  removeNickname: vi.fn(),
  block: vi.fn(),
  unblock: vi.fn(),
  report: vi.fn(),
  liftTimeout: vi.fn(),
  resetNickname: vi.fn(),
  transfer: vi.fn(),
  timeout: vi.fn(),
  kick: vi.fn(),
  ban: vi.fn(),
});

const context = (
  change: Partial<PersonMenuContext> = {},
): PersonMenuContext => ({
  person: { id: "bea", name: "Bea", deleted: false, bot: false },
  self: false,
  relation: "none",
  blocked: false,
  nickname: false,
  surface: "dm",
  canWrite: false,
  moderation: null,
  ...change,
});

const labels = (entries: MenuEntry[]) =>
  entries.map((entry) => (entry.kind === "separator" ? "—" : entry.label));

const entriesFor = (change: Partial<PersonMenuContext> = {}) =>
  labels(personMenuEntries(context(change), actions()));

describe("personMenuEntries", () => {
  it("offers the friendship step the relation allows", () => {
    expect(entriesFor({ relation: "none" })).toEqual([
      "Profil",
      "Nachricht",
      "Freund hinzufügen",
      "Blockieren",
      "Melden",
    ]);
    expect(entriesFor({ relation: "incoming" })).toContain("Anfrage annehmen");
    expect(entriesFor({ relation: "outgoing" })).toContain(
      "Anfrage zurückziehen",
    );
    expect(entriesFor({ relation: "friend" })).toEqual([
      "Profil",
      "Nachricht",
      "Freund entfernen",
      "Spitzname festlegen",
      "Blockieren",
      "Melden",
    ]);
  });

  it("leaves the friendship out until the friend list is known", () => {
    expect(entriesFor({ relation: undefined })).toEqual([
      "Profil",
      "Nachricht",
      "Blockieren",
      "Melden",
    ]);
  });

  it("offers to remove a nickname that outlived the friendship", () => {
    expect(entriesFor({ relation: "none", nickname: true })).toEqual([
      "Profil",
      "Nachricht",
      "Freund hinzufügen",
      "Spitzname entfernen",
      "Blockieren",
      "Melden",
    ]);
    expect(entriesFor({ relation: "friend", nickname: true })).toEqual([
      "Profil",
      "Nachricht",
      "Freund entfernen",
      "Spitzname festlegen",
      "Spitzname entfernen",
      "Blockieren",
      "Melden",
    ]);
  });

  it("offers only the profile for the own person", () => {
    expect(
      entriesFor({
        self: true,
        surface: "server-channel",
        canWrite: true,
        moderation: { timedOut: false },
      }),
    ).toEqual(["Profil"]);
  });

  it("has no menu for a deleted account", () => {
    expect(
      entriesFor({ person: { id: "x", name: "", deleted: true, bot: false } }),
    ).toEqual([]);
  });

  it("offers for a bot what one can do with it (GEL-292)", () => {
    expect(
      entriesFor({
        person: { id: "x", name: "Wetter", deleted: false, bot: true },
        surface: "server-channel",
        canWrite: true,
        moderation: { timedOut: false },
      }),
    ).toEqual(["Profil", "Erwähnen", "Blockieren", "—", "Auszeit …"]);
  });

  it("drops messaging and friendship for someone blocked", () => {
    expect(entriesFor({ blocked: true, relation: "none" })).toEqual([
      "Profil",
      "Blockierung aufheben",
      "Melden",
    ]);
    expect(entriesFor({ blocked: true, nickname: true })).toEqual([
      "Profil",
      "Spitzname entfernen",
      "Blockierung aufheben",
      "Melden",
    ]);
  });

  it("offers to mention only in a server channel the viewer may write in", () => {
    expect(entriesFor({ surface: "server-channel", canWrite: true })).toEqual([
      "Profil",
      "Nachricht",
      "Erwähnen",
      "Freund hinzufügen",
      "Blockieren",
      "Melden",
    ]);
    expect(entriesFor({ surface: "server-channel" })).not.toContain("Erwähnen");
    for (const surface of [
      "dm",
      "member-list",
      "dm-row",
      "voice",
      "conversation",
    ] as const)
      expect(entriesFor({ surface, canWrite: true }), surface).not.toContain(
        "Erwähnen",
      );
  });

  it("puts moderation last, after a separator, in a server only", () => {
    expect(
      entriesFor({ surface: "member-list", moderation: { timedOut: true } }),
    ).toEqual([
      "Profil",
      "Nachricht",
      "Freund hinzufügen",
      "Blockieren",
      "Melden",
      "—",
      "Auszeit aufheben",
      "Auszeit …",
      "Vom Server entfernen",
      "Sperren",
    ]);
    expect(
      entriesFor({ surface: "dm", moderation: { timedOut: false } }),
    ).not.toContain("Sperren");
  });

  it("runs the action of the entry chosen", () => {
    const run = actions();
    const entries = personMenuEntries(context({ relation: "friend" }), run);
    for (const entry of entries)
      if (entry.kind === "item" && entry.label === "Freund entfernen")
        entry.onSelect();
    expect(run.removeFriend).toHaveBeenCalledOnce();
    expect(run.block).not.toHaveBeenCalled();
  });
});
