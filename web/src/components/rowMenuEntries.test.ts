import { describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import {
  notificationEntries,
  folderEntries,
  serverEntries,
  type FolderChoices,
  type NotificationMenuActions,
  type ServerMenuActions,
  type ServerMenuFacts,
  type ServerRailActions,
} from "./rowMenuEntries.ts";
import {
  choose,
  menuEntry,
  menuOutline as outline,
} from "./menuOutline.testing.ts";
import { isMenuKey } from "./rowMenuTrigger.ts";

function actions(
  over: Partial<NotificationMenuActions> = {},
): NotificationMenuActions {
  return {
    muted: false,
    unread: true,
    own: { level: null, muted: false, muted_until: null },
    inherited: { level: "mentions", from: "server" },
    markRead: vi.fn(() => Promise.resolve(() => Promise.resolve())),
    mute: vi.fn(() => Promise.resolve()),
    unmute: vi.fn(() => Promise.resolve()),
    setLevel: vi.fn(() => Promise.resolve()),
    restore: vi.fn(() => Promise.resolve()),
    mutedAbove: null,
    unmuteAbove: vi.fn(() => Promise.resolve()),
    restoreAbove: vi.fn(() => Promise.resolve()),
    openSettings: vi.fn(),
    ...over,
  };
}

const channel = {
  scope: "channel" as const,
  id: "c1",
  name: "#spiele",
  serverId: "s1",
};
const noReport = () => () => {};

const LENGTHS = "15 Min. | 1 Std. | 3 Std. | 8 Std. | 1 Tag | 3 Tage | Immer";

describe("row menu entries", () => {
  it("offers a channel: read, and its levels, muting and the dialog in one submenu", () => {
    expect(outline(notificationEntries(channel, actions(), noReport))).toEqual([
      "Als gelesen markieren",
      `Benachrichtigungen ▸ ( ) Alle Nachrichten | (•) Nur @Erwähnungen (Standard) | ( ) Nichts | — | Stumm für ▸ ${LENGTHS} | Mehr`,
    ]);
  });

  it("checks a level of its own, and the default goes on following", () => {
    const own = actions({
      own: { level: "none", muted: false, muted_until: null },
    });
    const entries = notificationEntries(channel, own, noReport);
    expect(outline(entries)[1]).toContain(
      "( ) Nur @Erwähnungen (Standard) | (•) Nichts",
    );
    choose(entries, "Benachrichtigungen", "Nur @Erwähnungen (Standard)");
    expect(own.setLevel).toHaveBeenLastCalledWith(null);
    choose(entries, "Benachrichtigungen", "Alle Nachrichten");
    expect(own.setLevel).toHaveBeenLastCalledWith("all");
    setLocale("en", { persist: false });
    try {
      expect(outline(notificationEntries(channel, own, noReport))[1]).toMatch(
        /^Notifications ▸ .*Only @mentions \(Default\) \| \(•\) Nothing/,
      );
    } finally {
      setLocale("de", { persist: false });
    }
  });

  it("has no level for a conversation, and only mark-read for all of them", () => {
    const dm = { scope: "channel" as const, id: "d1", name: "Jonas", dm: true };
    expect(outline(notificationEntries(dm, actions(), noReport))).toEqual([
      "Als gelesen markieren",
      `Benachrichtigungen ▸ Stumm für ▸ ${LENGTHS} | Mehr`,
    ]);
    const all = { ...dm, id: "dms", name: "Direktnachrichten", allDms: true };
    expect(outline(notificationEntries(all, actions(), noReport))).toEqual([
      "Alle Direktnachrichten als gelesen markieren",
    ]);
  });

  it("marks read only with something unread", () => {
    const [read] = notificationEntries(
      channel,
      actions({ unread: false }),
      noReport,
    );
    expect(read).toMatchObject({
      label: "Als gelesen markieren",
      disabled: true,
    });
    const [unread] = notificationEntries(channel, actions(), noReport);
    expect(unread).toMatchObject({ disabled: false, icon: "check-check" });
  });

  it("ends a running mute in one step and says until when", () => {
    const muted = actions({ muted: true });
    const entries = notificationEntries(channel, muted, noReport);
    expect(entries[1]).toMatchObject({
      hint: "Stumm, bis du es aufhebst",
      icon: "bell-off",
    });
    choose(entries, "Benachrichtigungen", "Stummschaltung aufheben");
    expect(muted.unmute).toHaveBeenCalled();
  });

  // GEL-199, GEL-171: muting the channel too would change nothing you notice.
  it.each([
    ["category", "Planung", "Stummschaltung der Kategorie aufheben"],
    ["server", "Wohnzimmer", "Server-Stummschaltung aufheben"],
  ] as const)(
    "offers a channel muted through its %s to unmute that",
    (scope, name, label) => {
      const given = actions({
        mutedAbove: {
          scope,
          id: "above",
          name,
          own: { level: "all", muted: true, muted_until: null },
        },
      });
      const entries = notificationEntries(channel, given, noReport);
      expect(entries[1]).toMatchObject({ hint: `Stumm über ${name}` });
      choose(entries, "Benachrichtigungen", label);
      expect(given.unmuteAbove).toHaveBeenCalledOnce();
      expect(given.mute).not.toHaveBeenCalled();
      // A channel muted itself keeps its own entry.
      const own = notificationEntries(
        channel,
        actions({ muted: true, mutedAbove: given.mutedAbove }),
        noReport,
      );
      menuEntry(own, "Benachrichtigungen", "Stummschaltung aufheben");
    },
  );

  it("saves the picked length and level, and reports a failed save", async () => {
    const report = vi.fn();
    const failing = actions({
      setLevel: vi.fn(() => Promise.reject(new Error("offline"))),
    });
    const entries = notificationEntries(
      channel,
      failing,
      (what) => (error) => report(what, error),
    );
    choose(entries, "Benachrichtigungen", "Stumm für", "1 Std.");
    expect(failing.mute).toHaveBeenCalledWith(60);
    choose(entries, "Benachrichtigungen", "Stumm für", "Immer");
    expect(failing.mute).toHaveBeenLastCalledWith(undefined);
    choose(entries, "Benachrichtigungen", "Nichts");
    expect(failing.setLevel).toHaveBeenCalledWith("none");
    await Promise.resolve();
    expect(report).toHaveBeenCalledWith(
      "Nicht gespeichert.",
      expect.any(Error),
    );
  });
});

describe("menu keys", () => {
  it("open the menu with Umschalt+F10 or the context-menu key only", () => {
    expect(isMenuKey({ key: "F10", shiftKey: true })).toBe(true);
    expect(isMenuKey({ key: "ContextMenu", shiftKey: false })).toBe(true);
    expect(isMenuKey({ key: "F10", shiftKey: false })).toBe(false);
    expect(isMenuKey({ key: "Enter", shiftKey: true })).toBe(false);
  });
});

describe("a server's menu", () => {
  const MEMBER: ServerMenuFacts = {
    owner: false,
    invites: true,
    creates: false,
    events: true,
    settings: false,
    preview: false,
    hideMuted: false,
    avatarsOnly: true,
    chooses: false,
    rules: false,
    requests: 0,
    flags: 0,
    paused: false,
    pauses: false,
  };
  const acts = () =>
    Object.fromEntries(
      [
        "invite",
        "createChannel",
        "createCategory",
        "createEvent",
        "toggle",
        "editProfile",
        "chooseRoles",
        "showRules",
        "openSettings",
        "openRequests",
        "openFlags",
        "pauseJoins",
        "resumeJoins",
        "report",
        "leave",
      ].map((name) => [name, vi.fn()]),
    ) as unknown as ServerMenuActions;
  const entries = (
    facts: Partial<ServerMenuFacts> = {},
    given = acts(),
    rail: ServerRailActions | null = null,
  ) => serverEntries({ ...MEMBER, ...facts }, given, [], rail);

  it("gives a member few entries, the rare ones in Mehr, and leave last and red", () => {
    const given = acts();
    const menu = entries({}, given);
    expect(outline(menu)).toEqual([
      "Leute einladen",
      "—",
      "Ansicht ▸ [ ] Stumme Kanäle ausblenden | [x] Leute nur als Gesichter",
      "Serverprofil bearbeiten",
      "—",
      "Mitglieder",
      "Mehr ▸ Server melden",
      "—",
      "Server verlassen",
    ]);
    expect(menu.at(-1)).toMatchObject({ danger: true });
    choose(menu, "Leute einladen");
    expect(given.invite).toHaveBeenCalledOnce();
    expect(given.leave).not.toHaveBeenCalled();
    choose(menu, "Server verlassen");
    expect(given.leave).toHaveBeenCalledOnce();
  });

  it("lets the owner create and set up, but not leave or report", () => {
    expect(
      outline(
        entries({ owner: true, creates: true, settings: true, pauses: true }),
      ),
    ).toEqual([
      "Leute einladen",
      "Neu ▸ Kanal | Kategorie | Event",
      "—",
      "Ansicht ▸ [ ] Stumme Kanäle ausblenden | [x] Leute nur als Gesichter",
      "Serverprofil bearbeiten",
      "—",
      "Servereinstellungen",
      "Mehr ▸ Beitritte pausieren",
    ]);
  });

  it("hides invite from a member without create_invites (GEL-327)", () => {
    expect(outline(entries({ invites: false }))).not.toContain(
      "Leute einladen",
    );
  });

  it("starts with what waits for an answer (GEL-146, GEL-136, GEL-157)", () => {
    const given = acts();
    const menu = entries({ requests: 2, flags: 3, paused: true }, given);
    expect(outline(menu).slice(0, 4)).toEqual([
      "2 Personen möchten beitreten",
      "3 offene Meldungen",
      "Beitritte fortsetzen",
      "—",
    ]);
    choose(menu, "2 Personen möchten beitreten");
    expect(given.openRequests).toHaveBeenCalledOnce();
  });

  it("offers roles to choose and the rules where there are any", () => {
    expect(outline(entries({ chooses: true, rules: true }))).toContain(
      "Mehr ▸ Rollen wählen | Regeln | — | Server melden",
    );
  });

  it("changes nothing in a preview as a role (GEL-110)", () => {
    expect(outline(entries({ preview: true }))).toEqual([
      "Ansicht ▸ [ ] Stumme Kanäle ausblenden | [x] Leute nur als Gesichter",
      "—",
      "Mitglieder",
    ]);
  });

  it("moves the server along the rail, but not past its ends (GEL-189)", () => {
    const up = vi.fn();
    const menu = entries({}, acts(), {
      moves: { up, down: null },
      folders: null,
    });
    expect(menuEntry(menu, "Mehr", "Nach unten")).toMatchObject({
      disabled: true,
    });
    choose(menu, "Mehr", "Nach oben");
    expect(up).toHaveBeenCalledOnce();
  });

  it("puts the server into a folder and out of its own (GEL-192)", () => {
    const folders = {
      others: [{ id: "f2", label: "Spiele" }],
      add: vi.fn(),
      create: vi.fn(),
      remove: vi.fn(),
    };
    const moves = { up: null, down: null };
    const menu = (choices: FolderChoices) =>
      entries({}, acts(), { moves, folders: choices });
    choose(menu(folders), "Mehr", "Zu Ordner hinzufügen…", "Spiele");
    expect(folders.add).toHaveBeenCalledExactlyOnceWith("f2");
    choose(menu(folders), "Mehr", "Zu Ordner hinzufügen…", "Neuer Ordner");
    expect(folders.create).toHaveBeenCalledOnce();
    choose(menu(folders), "Mehr", "Aus Ordner entfernen");
    expect(folders.remove).toHaveBeenCalledOnce();
    // In no folder, with none there: only a new one.
    const alone = menu({ ...folders, others: [], remove: null });
    expect(outline(alone).join()).toContain(
      "Zu Ordner hinzufügen… ▸ Neuer Ordner | — | Server melden",
    );
  });
});

describe("a folder's menu (GEL-192)", () => {
  it("renames, colours and dissolves it", () => {
    const actions = {
      moves: { up: null, down: vi.fn() },
      color: "teal",
      setColor: vi.fn(),
      rename: vi.fn(),
      ungroup: vi.fn(),
    };
    const entries = folderEntries(actions);
    expect(
      entries.map((entry) => (entry.kind === "separator" ? "—" : entry.label)),
    ).toEqual([
      "Umbenennen",
      "Farbe",
      "—",
      "Nach oben",
      "Nach unten",
      "—",
      "Ordner auflösen",
    ]);
    const colors = entries[1]!;
    if (colors.kind !== "submenu") throw new Error("submenu expected");
    const radios = colors.entries.filter((entry) => entry.kind === "radio");
    expect(
      radios.filter((entry) => entry.checked).map((entry) => entry.label),
    ).toEqual(["Türkis"]);
    radios.find((entry) => entry.label === "Rot")!.onSelect();
    radios.find((entry) => entry.label === "Keine Farbe")!.onSelect();
    expect(actions.setColor.mock.calls).toEqual([["red"], [null]]);
  });
});
