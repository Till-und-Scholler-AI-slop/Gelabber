import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { formatUntil } from "../i18n/format.ts";
import { setLocale } from "../i18n/locale.ts";
import type { NotificationSetting } from "../messages/notificationSettings.ts";
import type { Server } from "../servers/types.ts";
import {
  LEVELS,
  MUTES,
  mutedLine,
  levelHint,
  restoring,
  rowBell,
  useNotificationActions,
} from "./notificationActions.ts";
import type { NotificationTarget } from "./notificationTarget.ts";

const cache = vi.hoisted(() => ({
  settings: [] as NotificationSetting[],
  servers: [] as Partial<Server>[],
  change: vi.fn(),
  liveNotices: true,
}));
vi.mock("../messages/notificationSettings.ts", async (original) => ({
  ...(await original<typeof import("../messages/notificationSettings.ts")>()),
  useNotificationSettings: () => ({ data: cache.settings }),
  useChangeNotificationSetting: () => cache.change,
  useMuteClock: () => 0,
}));
vi.mock("../messages/readState.ts", () => ({
  useReadState: () => ({ data: [] }),
  useMarkManyRead: () => vi.fn(),
}));
vi.mock("../messages/notificationPrivacy.ts", () => ({
  useNotificationPrivacy: () => ({
    data: { hide_content: false, live_notices: cache.liveNotices },
  }),
}));
vi.mock("../servers/queries.ts", () => ({
  useServers: () => ({ data: cache.servers }),
}));

/** The actions of `target` with what the caches hold. */
function actionsFor(target: NotificationTarget) {
  let actions: ReturnType<typeof useNotificationActions> | undefined;
  renderToStaticMarkup(
    createElement(() => {
      actions = useNotificationActions(target);
      return null;
    }),
  );
  return actions!;
}

describe("notification choices", () => {
  afterEach(() => {
    vi.useRealTimers();
    setLocale("de", { persist: false });
  });

  it("names the end of a mute in the interface's language", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 10, 3, 9, 0));
    const today = new Date(2026, 10, 3, 14, 30).toISOString();
    const later = new Date(2026, 10, 5, 14, 30).toISOString();

    expect(formatUntil(today)).toBe("14:30 Uhr");
    expect(formatUntil(later)).toBe("Do., 5. Nov., 14:30 Uhr");
    expect(mutedLine(null)).toBe("Stumm, bis du es aufhebst");

    setLocale("en", { persist: false });
    expect(formatUntil(today)).toBe("14:30");
    expect(formatUntil(later)).toBe("Thu 5 Nov, 14:30");
    expect(mutedLine(today)).toBe("Muted until 14:30");
  });

  it("reads the mute and level names when they are shown", () => {
    expect(MUTES.map((mute) => mute.short)).toEqual([
      "15 Min.",
      "1 Std.",
      "3 Std.",
      "8 Std.",
      "24 Std.",
      "3 Tage",
      "Bis zum Einschalten",
    ]);
    expect(MUTES.map((mute) => mute.minutes)).toEqual([
      15,
      60,
      180,
      480,
      1440,
      4320,
      undefined,
    ]);
    setLocale("en", { persist: false });
    expect(MUTES[0].label).toBe("15 minutes");
    expect(MUTES[6].short).toBe("Until turned on");
    // The presence API's names for the same lengths (GEL-199).
    expect(MUTES.map((mute) => mute.duration)).toEqual([
      "15m",
      "1h",
      "3h",
      "8h",
      "24h",
      "3d",
      "forever",
    ]);
    expect(LEVELS.map((row) => row.label)).toEqual([
      "All messages",
      "Only @mentions",
      "Nothing",
    ]);
  });
});

// GEL-195: "Rückgängig" after a menu change saves the setting as it was.
describe("putting a setting back", () => {
  const now = Date.parse("2026-11-03T14:00:00Z");

  it("restores the level and a mute's own end, not a new full length", () => {
    // Muted until 14:30 before the change; undone at 14:00.
    expect(
      restoring(
        { level: "mentions", muted: true, muted_until: "2026-11-03T14:30:00Z" },
        now,
      ),
    ).toEqual({ level: "mentions", muted: true, mute_minutes: 30 });
    expect(
      restoring({ level: null, muted: true, muted_until: null }, now),
    ).toEqual({ level: null, muted: true });
    expect(
      restoring({ level: "none", muted: false, muted_until: null }, now),
    ).toEqual({ level: "none", muted: false });
  });

  it("does not bring back a mute whose end has passed", () => {
    expect(
      restoring(
        { level: null, muted: true, muted_until: "2026-11-03T13:59:00Z" },
        now,
      ),
    ).toEqual({ level: null, muted: false });
  });
});

describe("a row's crossed bell", () => {
  it("says how long a mute holds, else that the row's own level is Nichts", () => {
    expect(rowBell({ muted_until: null }, "none")).toBe(
      "Stumm, bis du es aufhebst",
    );
    expect(rowBell(null, "none")).toBe("Benachrichtigungen: Nichts");
    expect(rowBell(null, null)).toBeNull();
    expect(rowBell(null, "mentions")).toBeNull();
  });
});

describe("a server's default level (GEL-203)", () => {
  const server: NotificationTarget = {
    scope: "server",
    id: "s1",
    name: "Wohnzimmer",
  };
  const channel: NotificationTarget = {
    scope: "channel",
    id: "c1",
    name: "#allgemein",
    serverId: "s1",
  };
  const serverSetting = (level: NotificationSetting["level"]) => ({
    scope: "server" as const,
    id: "s1",
    level,
    muted: false,
    muted_until: null,
    voice: false,
    live: null,
    suppress_everyone: false,
  });

  beforeEach(() => {
    cache.settings = [];
    cache.servers = [{ id: "s1", default_notify_level: "mentions" }];
    cache.change.mockReset();
  });

  it("stores a server's All messages as all, and its default as null", () => {
    const actions = actionsFor(server);
    void actions.setLevel("all");
    void actions.setLevel(null);
    expect(cache.change.mock.calls.map(([, , change]) => change.level)).toEqual(
      ["all", null],
    );
  });

  it("checks the server default while nothing is chosen, and All once it is", () => {
    expect(actionsFor(server).inherited).toBe("mentions");
    expect(actionsFor(server).isLevel(null)).toBe(true);
    expect(actionsFor(server).isLevel("mentions")).toBe(false);

    cache.settings = [serverSetting("all")];
    expect(actionsFor(server).isLevel("all")).toBe(true);
    expect(actionsFor(server).isLevel(null)).toBe(false);
  });

  it("names what a level that follows stands for, as menus and notices show it", () => {
    expect(levelHint(server, null, "mentions")).toBe(
      "Server-Standard: Nur @Erwähnungen",
    );
    expect(levelHint(channel, null, "all")).toBe(
      "Wie der Server (Alle Nachrichten)",
    );
    expect(levelHint(server, "all", "mentions")).toBe("Alle Nachrichten");
  });

  it("gives a channel the server's own level, else its default", () => {
    expect(actionsFor(channel).inherited).toBe("mentions");
    cache.settings = [serverSetting("all")];
    expect(actionsFor(channel).inherited).toBe("all");
  });
});

// GEL-235: the dialog's switch shows what holds and saves a choice.
describe("a server's Live notices", () => {
  const server: NotificationTarget = {
    scope: "server",
    id: "s1",
    name: "Wohnzimmer",
  };
  const own = (change: Partial<NotificationSetting>): NotificationSetting => ({
    scope: "server",
    id: "s1",
    level: null,
    muted: false,
    muted_until: null,
    voice: false,
    live: null,
    suppress_everyone: false,
    ...change,
  });

  beforeEach(() => {
    cache.settings = [];
    cache.servers = [{ id: "s1", default_notify_level: "all" }];
    cache.liveNotices = true;
    cache.change.mockReset();
  });

  it("shows the server's own choice, else what the account's switch and the level make of it", () => {
    expect(actionsFor(server).live).toBe(true);
    cache.liveNotices = false;
    expect(actionsFor(server).live).toBe(false);
    cache.liveNotices = true;
    cache.servers = [{ id: "s1", default_notify_level: "mentions" }];
    expect(actionsFor(server).live).toBe(false);
    cache.settings = [own({ level: "all" })];
    expect(actionsFor(server).live).toBe(true);
    cache.settings = [own({ level: "all", live: false })];
    expect(actionsFor(server).live).toBe(false);
    cache.settings = [own({ level: "none", live: true })];
    cache.liveNotices = false;
    expect(actionsFor(server).live).toBe(true);
  });

  it("saves the choice explicitly, with level and mute as they are", () => {
    cache.settings = [own({ level: "mentions", muted: true })];
    void actionsFor(server).setLive(true);
    expect(cache.change).toHaveBeenCalledWith("server", "s1", {
      level: "mentions",
      muted: true,
      live: true,
    });
  });
});
