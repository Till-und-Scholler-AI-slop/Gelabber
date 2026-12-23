import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { confirmedActions } from "./confirmedActions.ts";
import type { NotificationMenuActions } from "./rowMenuEntries.ts";
import { clearToasts, useToasts } from "./toasts.ts";

function actions(
  over: Partial<NotificationMenuActions> = {},
): NotificationMenuActions {
  return {
    muted: false,
    unread: true,
    own: { level: "mentions", muted: false, muted_until: null },
    inherited: { level: "all", from: "server" },
    isLevel: () => false,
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
const shown = () =>
  useToasts.getState().toasts.map((toast) => ({
    message: toast.message,
    action: toast.action?.label,
  }));

describe("a menu's notification change (GEL-195)", () => {
  afterEach(() => {
    clearToasts();
    setLocale("de", { persist: false });
  });

  it("says what it did once saved, and Rückgängig puts back the setting before", async () => {
    const before = {
      level: "mentions" as const,
      muted: true,
      muted_until: "2026-11-03T14:30:00Z",
    };
    const given = actions({ own: before });
    const confirmed = confirmedActions(channel, given);

    await confirmed.setLevel("none");
    expect(given.setLevel).toHaveBeenCalledWith("none");
    expect(shown()).toEqual([
      {
        message: "Benachrichtigungen für #spiele: Nichts",
        action: "Rückgängig",
      },
    ]);
    useToasts.getState().toasts[0]!.action!.onClick();
    expect(given.restore).toHaveBeenCalledWith(before);
    // Undo itself says nothing more.
    await Promise.resolve();
    expect(shown()).toHaveLength(1);
  });

  it("names the length of a mute, its end, and following the server", async () => {
    const confirmed = confirmedActions(channel, actions());
    await confirmed.mute(60);
    await confirmed.mute();
    await confirmed.unmute();
    await confirmed.setLevel(null);
    expect(shown().map((toast) => toast.message)).toEqual([
      "#spiele für 1 Stunde stummgeschaltet",
      "#spiele stummgeschaltet, bis du es aufhebst",
      "Stummschaltung für #spiele aufgehoben",
      "Benachrichtigungen für #spiele: Wie der Server (Alle Nachrichten)",
    ]);
    expect(shown().every((toast) => toast.action === "Rückgängig")).toBe(true);
  });

  // GEL-199: a channel muted through its server unmutes the server.
  it("names the server it unmuted, and Rückgängig mutes it again", async () => {
    const server = {
      level: "mentions" as const,
      muted: true,
      muted_until: "2026-11-03T14:30:00Z",
    };
    const above = {
      scope: "server" as const,
      id: "s1",
      name: "Wohnzimmer",
      own: server,
    };
    const given = actions({
      mutedAbove: above,
    });
    await confirmedActions(channel, given).unmuteAbove();
    expect(given.unmuteAbove).toHaveBeenCalledOnce();
    expect(shown()).toEqual([
      {
        message: "Stummschaltung für Wohnzimmer aufgehoben",
        action: "Rückgängig",
      },
    ]);
    useToasts.getState().toasts[0]!.action!.onClick();
    expect(given.restoreAbove).toHaveBeenCalledWith(above);
    expect(given.restore).not.toHaveBeenCalled();
  });

  it("confirms marking read, and Rückgängig puts the read positions back (GEL-225)", async () => {
    setLocale("en", { persist: false });
    const undo = vi.fn(() => Promise.resolve());
    await confirmedActions(
      channel,
      actions({ markRead: vi.fn(() => Promise.resolve(undo)) }),
    ).markRead();
    const dms = {
      scope: "channel" as const,
      id: "dms",
      name: "Direct messages",
      allDms: true,
    };
    await confirmedActions(dms, actions()).markRead();
    expect(shown()).toEqual([
      { message: "#spiele marked as read", action: "Undo" },
      { message: "All direct messages marked as read", action: "Undo" },
    ]);
    useToasts.getState().toasts[0]!.action!.onClick();
    expect(undo).toHaveBeenCalledOnce();
  });

  it("says so when putting the read positions back fails", async () => {
    const undo = vi.fn(() => Promise.reject(new Error("offline")));
    await confirmedActions(
      channel,
      actions({ markRead: vi.fn(() => Promise.resolve(undo)) }),
    ).markRead();
    useToasts.getState().toasts[0]!.action!.onClick();
    await vi.waitFor(() =>
      expect(useToasts.getState().toasts.map((toast) => toast.tone)).toEqual([
        "info",
        "error",
      ]),
    );
  });

  it("confirms nothing when the save fails", async () => {
    const failing = actions({
      mute: vi.fn(() => Promise.reject(new Error("offline"))),
    });
    await expect(confirmedActions(channel, failing).mute(15)).rejects.toThrow(
      "offline",
    );
    expect(shown()).toEqual([]);
  });
});
