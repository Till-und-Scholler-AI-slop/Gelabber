import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { NotificationSetting } from "../messages/notificationSettings.ts";
import type { ServerDetail } from "../servers/types.ts";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    to,
    params,
    onClick,
    children,
  }: {
    to: string;
    params: { area: string };
    onClick?: () => void;
    children?: ReactNode;
  }) => (
    <a href={to.replace("$area", params.area)} onClick={onClick}>
      {children}
    </a>
  ),
}));
const actions = vi.hoisted(() => ({
  voice: false,
  suppressEveryone: false,
  unread: false,
  live: false,
}));
vi.mock("./notificationActions.ts", async (original) => ({
  ...(await original<typeof import("./notificationActions.ts")>()),
  useNotificationActions: () => ({
    own: { level: null, muted: false, muted_until: null },
    muted: false,
    unread: actions.unread,
    mutedAbove: null,
    inherited: { level: "all", from: "server" },
    voice: actions.voice,
    setVoice: vi.fn(),
    live: actions.live,
    setLive: vi.fn(),
    suppressEveryone: actions.suppressEveryone,
    setSuppressEveryone: vi.fn(),
    mute: vi.fn(),
    unmute: vi.fn(),
    setLevel: vi.fn(),
    markRead: vi.fn(),
    openSettings: vi.fn(),
  }),
}));

const NOW = Date.parse("2026-12-17T10:00:00Z");
const cache = vi.hoisted(() => ({
  settings: [] as NotificationSetting[],
  servers: {} as Record<string, ServerDetail>,
}));
vi.mock("../messages/notificationSettings.ts", async (original) => ({
  ...(await original<typeof import("../messages/notificationSettings.ts")>()),
  useNotificationSettings: () => ({ data: cache.settings }),
  useChangeNotificationSetting: () => vi.fn(),
  useMuteClock: () => NOW,
}));
vi.mock("../servers/queries.ts", () => ({
  useRawServer: (id: string) => ({ data: cache.servers[id] }),
}));

import { NotificationSettingsForm } from "./NotificationSettingsDialog.tsx";
import type { NotificationTarget } from "./notificationTarget.ts";

function render(target: NotificationTarget) {
  return renderToStaticMarkup(
    <NotificationSettingsForm target={target} onDone={() => {}} />,
  );
}

afterEach(() => {
  actions.voice = false;
  actions.suppressEveryone = false;
  actions.unread = false;
  actions.live = false;
  cache.settings = [];
  cache.servers = {};
  setLocale("de", { persist: false });
});

describe("the way to all notification settings (GEL-210)", () => {
  const link =
    '<a href="/settings/notifications">Alle Benachrichtigungseinstellungen</a>';
  it("is in a server's dialog, not in a channel's", () => {
    expect(render({ scope: "server", id: "s1", name: "Wohnzimmer" })).toContain(
      link,
    );
    expect(
      render({
        scope: "channel",
        id: "c1",
        name: "#allgemein",
        serverId: "s1",
      }),
    ).not.toContain(link);
  });
});

describe("the voice push in the notification dialog (#616)", () => {
  const server: NotificationTarget = {
    scope: "server",
    id: "s1",
    name: "Wohnzimmer",
  };

  it("is a switch of the server, off unless asked for", () => {
    const html = render(server);
    expect(html).toContain("Melden, wenn ein Anruf beginnt");
    expect(html).toMatch(/<input[^>]*role="switch"/);
    expect(html).not.toMatch(/<input[^>]*role="switch"[^>]*checked=""/);

    actions.voice = true;
    expect(render(server)).toMatch(/<input[^>]*role="switch"[^>]*checked=""/);
  });

  it("is not offered for a channel or a direct message", () => {
    for (const target of [
      { scope: "channel", id: "c1", name: "#allgemein", serverId: "s1" },
      { scope: "channel", id: "d1", name: "Jonas", dm: true },
    ] satisfies NotificationTarget[]) {
      const html = render(target);
      expect(html).toContain("Stummschalten");
      expect(html).not.toContain('role="switch"');
      expect(html).not.toContain("Ausnahmen");
    }
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = render(server);
    expect(html).toContain("Notify when a call begins");
  });
});

// GEL-235: Live notices are a server's switch of their own, apart from the
// level, showing what holds.
describe("Live notices in the notification dialog", () => {
  const server: NotificationTarget = {
    scope: "server",
    id: "s1",
    name: "Wohnzimmer",
  };
  const live = (html: string) =>
    html.match(/<input[^>]*id="notify-live"[^>]*>/)?.[0];

  it("is a switch of the server that shows what holds", () => {
    const html = render(server);
    expect(html).toContain("Live-Hinweise");
    expect(live(html)).toMatch(/role="switch"/);
    expect(live(html)).not.toContain('checked=""');
    actions.live = true;
    expect(live(render(server))).toContain('checked=""');
  });

  it("is not offered for a channel or a direct message", () => {
    for (const target of [
      { scope: "channel", id: "c1", name: "#allgemein", serverId: "s1" },
      { scope: "channel", id: "d1", name: "Jonas", dm: true },
    ] satisfies NotificationTarget[])
      expect(live(render(target))).toBeUndefined();
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = render(server);
    expect(html).toContain("Live notices");
  });
});

describe("mark as read in the notification dialog", () => {
  const channel: NotificationTarget = {
    scope: "channel",
    id: "c1",
    name: "#allgemein",
    serverId: "s1",
  };
  const button = (html: string) =>
    html.match(/<button[^>]*>Als gelesen markieren<\/button>/)?.[0];

  it("is there for something unread", () => {
    expect(button(render(channel))).toBeUndefined();
    actions.unread = true;
    expect(button(render(channel))).toBeDefined();
  });
});

describe("the level choices in the notification dialog (GEL-203)", () => {
  it("mark the one that holds without a choice", () => {
    const html = render({ scope: "server", id: "s1", name: "Wohnzimmer" });
    expect(html).toContain("Alle Nachrichten (Standard)");
    expect(html.match(/type="radio"/g)).toHaveLength(3);
    setLocale("en", { persist: false });
    expect(render({ scope: "server", id: "s1", name: "Wohnzimmer" })).toContain(
      "All messages (Default)",
    );
  });
});

// GEL-207: a server's dialog ignores @everyone and @here on request.
describe("the mentions switch in the notification dialog", () => {
  const server: NotificationTarget = {
    scope: "server",
    id: "s1",
    name: "Wohnzimmer",
  };
  /** The switch after its label. */
  const suppressSwitch = (html: string) =>
    html.match(
      /@everyone und @here ignorieren(?:(?!<input).)*(<input[^>]*role="switch"[^>]*>)/s,
    )?.[1];

  it("shows the server's choice, off unless asked for", () => {
    const html = render(server);
    expect(suppressSwitch(html)).toBeDefined();
    expect(suppressSwitch(html)).not.toMatch(/checked=""/);

    actions.suppressEveryone = true;
    expect(suppressSwitch(render(server))).toMatch(/checked=""/);

    setLocale("en", { persist: false });
    expect(render(server)).toContain("Ignore @everyone and @here");
  });

  it("is not offered for all direct messages", () => {
    const html = render({
      scope: "server",
      id: "dms",
      name: "Direktnachrichten",
      allDms: true,
    });
    expect(html).not.toContain("@everyone und @here ignorieren");
    expect(html).not.toContain("Ausnahmen");
  });
});

describe("the channels with their own setting in a server's dialog", () => {
  const server: NotificationTarget = {
    scope: "server",
    id: "s1",
    name: "Wohnzimmer",
  };
  const channel = (id: string, name: string, serverId = "s1") => ({
    id,
    server_id: serverId,
    category_id: null as string | null,
    name,
    kind: "text" as const,
    created_at: "",
    limited: false,
    role_ids: [],
  });
  const detail = (id: string, channels: ReturnType<typeof channel>[]) =>
    ({
      id,
      categories: [],
      channels,
      members: [],
      roles: [],
      emoji: [],
      welcome: null,
      directory_join_mode: null,
      channel_notices: [],
      forums: true,
      rules: null,
    }) as unknown as ServerDetail;
  const own = (
    id: string,
    change: Partial<NotificationSetting>,
  ): NotificationSetting => ({
    scope: "channel",
    id,
    level: null,
    muted: false,
    muted_until: null,
    voice: false,
    live: null,
    suppress_everyone: false,
    ...change,
  });
  /** The rows' text, with each Reset button's name. */
  const rows = (html: string) =>
    [...html.matchAll(/<li[^>]*>(.*?)<\/li>/gs)].map(([, row]) =>
      row!
        .replace(/<button[^>]*aria-label="([^"]*)"[^>]*>.*?<\/button>/s, "[$1]")
        .replace(/<svg.*?<\/svg>/gs, "")
        .replace(/<[^>]+>/g, " ")
        .replace(/\s+/g, " ")
        .trim(),
    );

  it("lists a muted channel and one at Nothing, in the sidebar's order, with a reset each", () => {
    cache.servers = {
      s1: detail("s1", [
        channel("c1", "allgemein"),
        channel("c2", "spiele"),
        channel("c3", "musik"),
      ]),
      s2: detail("s2", [channel("x1", "fremd", "s2")]),
    };
    cache.settings = [
      own("c3", { level: "none" }),
      own("c2", { muted: true }),
      // Another server's channel, and one gone or out of sight.
      own("x1", { level: "none" }),
      own("gone", { muted: true }),
      { ...own("s1", { level: "mentions" }), scope: "server" },
    ];
    expect(rows(render(server))).toEqual([
      "#spiele Wie der Server (Alle Nachrichten) Stumm, bis du es aufhebst [#spiele zurücksetzen]",
      "#musik Nichts [#musik zurücksetzen]",
    ]);

    setLocale("en", { persist: false });
    expect(rows(render(server))).toEqual([
      "#spiele Same as the server (All messages) Muted until you unmute [Reset #spiele]",
      "#musik Nothing [Reset #musik]",
    ]);
  });

  it("lists categories above their channels, which follow their level (GEL-171)", () => {
    cache.servers = {
      s1: {
        ...detail("s1", [
          { ...channel("c1", "termine"), category_id: "k1" },
          channel("c2", "allgemein"),
        ]),
        categories: [{ id: "k1", name: "Planung" }],
      } as unknown as ServerDetail,
    };
    cache.settings = [
      own("c1", { muted: true }),
      { ...own("k1", { level: "mentions" }), scope: "category" },
      { ...own("gone", { muted: true }), scope: "category" },
    ];
    expect(rows(render(server))).toEqual([
      "Planung Nur @Erwähnungen [Planung zurücksetzen]",
      "#termine Wie die Kategorie (Nur @Erwähnungen) Stumm, bis du es aufhebst [#termine zurücksetzen]",
    ]);
  });

  it("says nothing while all follow the server", () => {
    cache.servers = { s1: detail("s1", [channel("c1", "allgemein")]) };
    expect(render(server)).not.toContain("Ausnahmen");
  });
});
