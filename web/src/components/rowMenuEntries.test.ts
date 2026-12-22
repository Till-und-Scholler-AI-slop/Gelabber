import { describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { NotifyLevel } from "../messages/notifyLevel.ts";
import {
  notificationEntries,
  serverEntries,
  type MenuEntry,
  type NotificationMenuActions,
} from "./rowMenuEntries.ts";
import { isMenuKey } from "./rowMenuTrigger.ts";

function actions(
  over: Partial<NotificationMenuActions> = {},
): NotificationMenuActions {
  return {
    muted: false,
    unread: true,
    own: { level: null, muted: false, muted_until: null },
    inherited: { level: "mentions", from: "server" },
    isLevel: (level: NotifyLevel | null) => level === null,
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

const outline = (entries: MenuEntry[]) =>
  entries.map((entry) =>
    entry.kind === "separator"
      ? "—"
      : entry.kind === "submenu"
        ? `${entry.label}${entry.hint ? ` [${entry.hint}]` : ""} ▸ ${entry.entries
            .map((child) =>
              child.kind === "radio"
                ? `${child.checked ? "(•)" : "( )"} ${child.label}`
                : child.kind === "item"
                  ? child.label
                  : "—",
            )
            .join(" | ")}`
        : entry.label,
  );

const channel = {
  scope: "channel" as const,
  id: "c1",
  name: "#spiele",
  serverId: "s1",
};
const noReport = () => () => {};

describe("row menu entries", () => {
  it("offers a channel: read, mute, its level as the server's or its own, the dialog", () => {
    expect(outline(notificationEntries(channel, actions(), noReport))).toEqual([
      "Als gelesen markieren",
      "Stummschalten ▸ 15 Minuten | 1 Stunde | 3 Stunden | 8 Stunden | 24 Stunden | 3 Tage | Bis ich es wieder einschalte",
      "Benachrichtigen bei [Wie der Server (Nur @Erwähnungen)] ▸ (•) Wie der Server (Nur @Erwähnungen) | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts",
      "Benachrichtigungseinstellungen…",
    ]);
  });

  // GEL-195: the submenu names the level chosen in it, without opening it.
  it("names a channel's own level under Benachrichtigen bei", () => {
    const own = actions({
      own: { level: "none", muted: false, muted_until: null },
      isLevel: (level) => level === "none",
    });
    expect(outline(notificationEntries(channel, own, noReport))[2]).toBe(
      "Benachrichtigen bei [Nichts] ▸ ( ) Wie der Server (Nur @Erwähnungen) | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | (•) Nichts",
    );
    setLocale("en", { persist: false });
    try {
      const inherits = actions({ inherited: { level: "all", from: "server" } });
      expect(
        outline(notificationEntries(channel, inherits, noReport))[2],
      ).toMatch(/^Notify me about \[Same as the server \(All messages\)\] ▸/);
    } finally {
      setLocale("de", { persist: false });
    }
  });

  // The same word is the call's microphone control (GEL-211). One submenu
  // holds the chat's level, mute and dialog (design review F22, GEL-512).
  it("puts a voice channel's chat notifications in one submenu", () => {
    const voice = { ...channel, name: "Sofa", voiceChat: true };
    const given = actions();
    const entries = notificationEntries(voice, given, noReport);
    expect(outline(entries)).toEqual([
      "Als gelesen markieren",
      "Chat-Benachrichtigungen ▸ (•) Wie der Server (Nur @Erwähnungen) | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts | — | Chat stummschalten | — | Benachrichtigungseinstellungen…",
    ]);
    // Muted until it is lifted; the dialog has the timed mutes.
    const chat = entries[1];
    if (chat?.kind === "submenu") {
      const item = chat.entries.find(
        (entry) =>
          entry.kind === "item" && entry.label === "Chat stummschalten",
      );
      if (item?.kind === "item") item.onSelect();
    }
    expect(given.mute).toHaveBeenCalledWith();
    const muted = notificationEntries(
      voice,
      actions({ muted: true }),
      noReport,
    );
    expect(outline(muted)[1]).toContain("— | Chat-Stummschaltung aufheben | —");
  });

  it("gives a server its default first, then its own levels (GEL-203)", () => {
    const server = { scope: "server" as const, id: "s1", name: "Wohnzimmer" };
    expect(outline(notificationEntries(server, actions(), noReport))[2]).toBe(
      "Benachrichtigen bei [Server-Standard: Nur @Erwähnungen] ▸ (•) Server-Standard: Nur @Erwähnungen | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts",
    );
    const all = notificationEntries(
      server,
      actions({
        own: { level: "all", muted: false, muted_until: null },
        isLevel: (level) => level === "all",
      }),
      noReport,
    );
    expect(outline(all)[2]).toBe(
      "Benachrichtigen bei [Alle Nachrichten] ▸ ( ) Server-Standard: Nur @Erwähnungen | (•) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts",
    );
  });

  it("has no level for a conversation, and only mark-read for all of them", () => {
    const dm = { scope: "channel" as const, id: "d1", name: "Jonas", dm: true };
    expect(outline(notificationEntries(dm, actions(), noReport))).toEqual([
      "Als gelesen markieren",
      "Stummschalten ▸ 15 Minuten | 1 Stunde | 3 Stunden | 8 Stunden | 24 Stunden | 3 Tage | Bis ich es wieder einschalte",
      "Benachrichtigungseinstellungen…",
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
    const [, unmute] = notificationEntries(channel, muted, noReport);
    expect(unmute).toMatchObject({
      kind: "item",
      label: "Stummschaltung aufheben",
      hint: "Stumm, bis du es aufhebst",
      icon: "bell-off",
    });
    if (unmute?.kind === "item") unmute.onSelect();
    expect(muted.unmute).toHaveBeenCalled();
  });

  // GEL-171: the same for a category that is muted.
  it("offers a channel muted through its category to unmute the category", () => {
    const given = actions({
      inherited: { level: "all", from: "category" },
      mutedAbove: {
        scope: "category",
        id: "k1",
        name: "Planung",
        own: { level: "all", muted: true, muted_until: null },
      },
    });
    const entries = notificationEntries(channel, given, noReport);
    expect(outline(entries).slice(1, 3)).toEqual([
      "Stummschaltung der Kategorie aufheben",
      "Benachrichtigen bei [Wie die Kategorie (Alle Nachrichten)] ▸ (•) Wie die Kategorie (Alle Nachrichten) | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts",
    ]);
    const unmute = entries[1];
    expect(unmute?.kind === "item" && unmute.hint).toBe("Stumm über Planung");
  });

  // GEL-199: muting the channel too would change nothing you notice.
  it("offers a channel muted through its server to unmute the server", () => {
    const given = actions({
      mutedAbove: {
        scope: "server",
        id: "s1",
        name: "Wohnzimmer",
        own: { level: "mentions", muted: true, muted_until: null },
      },
    });
    const entries = notificationEntries(channel, given, noReport);
    expect(outline(entries)).toEqual([
      "Als gelesen markieren",
      "Server-Stummschaltung aufheben",
      "Benachrichtigen bei [Wie der Server (Nur @Erwähnungen)] ▸ (•) Wie der Server (Nur @Erwähnungen) | ( ) Alle Nachrichten | ( ) Nur @Erwähnungen | ( ) Nichts",
      "Benachrichtigungseinstellungen…",
    ]);
    const unmute = entries[1];
    if (unmute?.kind !== "item") throw new Error("an item expected");
    expect(unmute.hint).toBe("Stumm über Wohnzimmer");
    expect(unmute.icon).toBe("bell-off");
    unmute.onSelect();
    expect(given.unmuteAbove).toHaveBeenCalledOnce();
    expect(given.mute).not.toHaveBeenCalled();
    // A channel muted itself keeps its own entry.
    const own = actions({
      muted: true,
      own: { level: null, muted: true, muted_until: null },
      mutedAbove: given.mutedAbove,
    });
    expect(outline(notificationEntries(channel, own, noReport))[1]).toBe(
      "Stummschaltung aufheben",
    );
    setLocale("en", { persist: false });
    try {
      const [, english] = notificationEntries(channel, given, noReport);
      expect(english?.kind === "item" && english.label).toBe("Unmute server");
      expect(english?.kind === "item" && english.hint).toBe(
        "Muted through Wohnzimmer",
      );
    } finally {
      setLocale("de", { persist: false });
    }
  });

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
    const mute = entries[1];
    const level = entries[2];
    if (mute?.kind !== "submenu" || level?.kind !== "submenu")
      throw new Error("submenus expected");
    const hour = mute.entries[1];
    if (hour?.kind === "item") hour.onSelect();
    expect(failing.mute).toHaveBeenCalledWith(60);
    const forever = mute.entries[6];
    if (forever?.kind === "item") forever.onSelect();
    expect(failing.mute).toHaveBeenLastCalledWith(undefined);
    const nothing = level.entries[3];
    if (nothing?.kind === "radio") nothing.onSelect();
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

describe("a server's own entries", () => {
  const acts = () => ({ invite: vi.fn(), leave: vi.fn(), moves: null });

  it("gives a member's server invite and, last and red, leave", () => {
    const a = acts();
    const entries = serverEntries(
      { role: "member", permissions: ["create_invites"] },
      a,
    );
    expect(outline(entries)).toEqual([
      "Leute einladen",
      "—",
      "Server verlassen",
    ]);
    const [invite, , leave] = entries;
    expect(leave).toMatchObject({ kind: "item", danger: true });
    if (invite?.kind !== "item" || leave?.kind !== "item")
      throw new Error("items expected");
    invite.onSelect();
    expect(a.invite).toHaveBeenCalledOnce();
    expect(a.leave).not.toHaveBeenCalled();
    leave.onSelect();
    expect(a.leave).toHaveBeenCalledOnce();
  });

  it("moves the server along the rail, but not past its ends (GEL-189)", () => {
    const up = vi.fn();
    const entries = serverEntries(
      { role: "member", permissions: ["create_invites"] },
      { ...acts(), moves: { up, down: null } },
    );
    expect(outline(entries)).toEqual([
      "Leute einladen",
      "Nach oben",
      "Nach unten",
      "—",
      "Server verlassen",
    ]);
    expect(entries.slice(1, 3)).toMatchObject([
      { disabled: false },
      { disabled: true },
    ]);
    const moveUp = entries[1]!;
    if (moveUp.kind !== "item") throw new Error("item expected");
    moveUp.onSelect();
    expect(up).toHaveBeenCalledOnce();
  });

  it("hides leave from the owner", () => {
    expect(
      outline(serverEntries({ role: "owner", permissions: [] }, acts())),
    ).toEqual(["Leute einladen"]);
  });

  it("hides invite from a member without create_invites (GEL-327)", () => {
    expect(
      outline(
        serverEntries(
          { role: "member", permissions: ["send_messages"] },
          acts(),
        ),
      ),
    ).toEqual(["Server verlassen"]);
  });
});
