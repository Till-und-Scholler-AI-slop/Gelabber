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
    isLevel: (level: string | null) => level === "all",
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
    expect(html).toContain("Sprachkanäle");
    expect(html).toContain("Push, wenn ein Anruf beginnt");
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
      expect(html).not.toContain("Kanäle mit eigener Einstellung");
    }
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = render(server);
    expect(html).toContain("Voice channels");
    expect(html).toContain("Push when a call begins");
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
    expect(html).toContain(
      "Wenn hier jemand live geht, unabhängig von der Benachrichtigungsstufe.",
    );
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
    expect(html).toContain(
      "When someone goes live here, whatever the message level.",
    );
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

  it("waits for something unread, like the row menu", () => {
    expect(button(render(channel))).toMatch(/disabled=""/);
    actions.unread = true;
    expect(button(render(channel))).toBeDefined();
    expect(button(render(channel))).not.toMatch(/disabled=""/);
  });
});

describe("the level choices in the notification dialog (GEL-203)", () => {
  it("open a server's with its default, a channel's with the server's level", () => {
    const server = render({ scope: "server", id: "s1", name: "Wohnzimmer" });
    expect(server).toContain("Server-Standard: Alle Nachrichten");
    expect(server).not.toContain("Wie der Server");

    const channel = render({
      scope: "channel",
      id: "c1",
      name: "#allgemein",
      serverId: "s1",
    });
    expect(channel).toContain("Wie der Server (Alle Nachrichten)");
    expect(channel).not.toContain("Server-Standard");

    setLocale("en", { persist: false });
    expect(render({ scope: "server", id: "s1", name: "Wohnzimmer" })).toContain(
      "Server default: All messages",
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
    expect(html).toContain("Erwähnungen");
    expect(html).toContain(
      "Mit @Name oder über eine deiner Rollen erreicht man dich weiter.",
    );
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
    expect(html).not.toContain("Kanäle mit eigener Einstellung");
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

  it("says that all follow the server when none has its own", () => {
    cache.servers = { s1: detail("s1", [channel("c1", "allgemein")]) };
    const html = render(server);
    expect(html).toContain("Kategorien und Kanäle mit eigener Einstellung");
    expect(html).toContain("Alle Kategorien und Kanäle folgen dem Server.");
    expect(rows(html)).toEqual([]);

    setLocale("en", { persist: false });
    expect(render(server)).toContain(
      "Every category and channel follows the server.",
    );
  });
});
