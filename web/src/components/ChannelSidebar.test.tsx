import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Badge } from "../messages/notifyLevel.ts";
import { directoryKeys } from "../discover/queries.ts";
import { reportKeys } from "../reports/queries.ts";
import { sidebarRows } from "../servers/rows.ts";
import type { Category, Channel, ServerDetail } from "../servers/types.ts";
import { resetUserVolumesForTests } from "../voice/userVolume.ts";

const fixture = vi.hoisted(() => ({
  badges: {} as Record<string, Badge>,
  drafts: [] as string[],
  speaking: [] as string[],
  muted: [] as string[],
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  // A plain anchor with the row's attributes, without the route.
  Link: (props: Record<string, unknown>) => (
    <a
      {...Object.fromEntries(
        Object.entries(props).filter(
          ([name]) => name !== "to" && name !== "params",
        ),
      )}
    />
  ),
  useNavigate: () => () => Promise.resolve(),
}));
vi.mock("../messages/useBadge.ts", () => ({
  useBadge: ({ channelId }: { channelId?: string }) =>
    fixture.badges[channelId ?? ""] ?? { count: 0, dot: false },
  useBadges: () => new Map(),
}));
vi.mock("../voice/speaking.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../voice/speaking.ts")>()),
  useSpeaking: (_server: string, _channel: string, userId: string) =>
    fixture.speaking.includes(userId),
}));
vi.mock("../messages/notificationSettings.ts", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("../messages/notificationSettings.ts")
  >()),
  useChannelMute: (channelId: string) =>
    fixture.muted.includes(channelId) ? { muted_until: null } : null,
}));
vi.mock("../messages/drafts.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/drafts.ts")>()),
  useHasDraft: (_userId: string | null, channelId: string) =>
    fixture.drafts.includes(channelId),
}));

import {
  ChannelList,
  ChannelRow,
  ParticipantRowView,
  ServerMenuItems,
} from "./ChannelSidebar.tsx";

beforeEach(() => {
  fixture.badges = {};
  fixture.drafts = [];
  fixture.speaking = [];
  fixture.muted = [];
});
afterEach(() => resetUserVolumesForTests());

const created_at = "2026-09-13T00:00:00Z";
const category = (id: string, name: string): Category => ({
  id,
  server_id: "s1",
  name,
  created_at,
  limited: false,
  role_ids: [],
  send_limited: false,
  send_role_ids: [],
});
const channel = (
  id: string,
  category_id: string | null,
  kind: Channel["kind"] = "text",
): Channel => ({
  id,
  server_id: "s1",
  category_id,
  name: id,
  kind,
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});

const server: ServerDetail = {
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
  id: "s1",
  name: "Spieleabend",
  owner_id: "u1",
  created_at,
  role: "owner",
  permissions: ["manage_channels"],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [category("cat", "Planung")],
  channels: [
    channel("allgemein", null),
    channel("wohnzimmer", null, "voice"),
    channel("termine", "cat"),
  ],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

function wrap(node: ReactNode) {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      {node}
    </QueryClientProvider>,
  );
}

function list({
  of = server,
  voiceChannelId = null,
}: { of?: ServerDetail; voiceChannelId?: string | null } = {}) {
  const noop = () => {};
  return wrap(
    <ChannelList
      server={of}
      rows={sidebarRows(of)}
      activeChannelId="allgemein"
      voiceChannelId={voiceChannelId}
      liveChannels={{}}
      manageChannels={false}
      onEditChannel={noop}
      onDuplicateChannel={() => {}}
      onCreateChannel={noop}
      onEditCategory={noop}
      onOpenProfile={noop}
      onSetStatus={noop}
      onChannelNotifications={noop}
      onCategoryNotifications={noop}
    />,
  );
}

function row({
  coarse,
  manage = true,
  voice = false,
  live = [],
  inVoice = false,
  limited = false,
  join = false,
}: {
  coarse: boolean;
  manage?: boolean;
  voice?: boolean;
  live?: string[];
  inVoice?: boolean;
  limited?: boolean;
  /** Whether the row offers to join its voice channel. */
  join?: boolean;
}) {
  const noop = () => {};
  return wrap(
    <ChannelRow
      channel={{
        ...channel("termine", "cat", voice ? "voice" : "text"),
        limited,
        role_ids: limited ? ["r-mod"] : [],
      }}
      active={false}
      inVoice={inVoice}
      live={live}
      occupancy={null}
      manage={manage}
      coarse={coarse}
      stop
      hintId={undefined}
      onEdit={noop}
      onJoin={join ? noop : undefined}
      onMenu={noop}
    />,
  );
}

// GEL-264
it("labels the rows of marked channels", () => {
  const html = list({
    of: {
      ...server,
      channels: [
        channel("offen", null),
        { ...channel("serien", null), content_warning: "spoiler" },
        { ...channel("spaet", null, "voice"), content_warning: "adult" },
      ],
    },
  });
  const labels = [...html.matchAll(/channel-row-warning">([^<]*)</g)];
  expect(labels.map(([, label]) => label)).toEqual(["Spoiler", "18+"]);
});

describe("channel list", () => {
  it("is a list whose items know their place in it", () => {
    const html = list();
    expect(html).toContain('role="list" aria-label="Kanäle"');
    expect(html.match(/role="listitem" aria-setsize="5"/g)).toHaveLength(5);
    expect(html).toContain('aria-posinset="1"');
    expect(html).toContain('aria-posinset="5"');
  });

  it("leaves the long-press hint to touch screens", () => {
    expect(list()).not.toContain("Gedrückt halten");
  });

  it("gives the list one Tab stop, on the open channel", () => {
    const links = list().match(/<a [^>]*>/g) ?? [];
    expect(links).toHaveLength(3);
    const [open, ...others] = links;
    expect(open).toContain('aria-current="page"');
    expect(open).not.toContain('tabindex="-1"');
    for (const link of others) expect(link).toContain('tabindex="-1"');
  });

  it("offers to join the voice channels to who may, but not the call's own", () => {
    const member = (
      permissions: ServerDetail["permissions"],
    ): ServerDetail => ({
      ...server,
      role: "member",
      permissions,
    });
    const offered = (html: string) =>
      html.match(/aria-label="[^"]* beitreten"/g) ?? [];
    expect(offered(list({ of: member(["join_voice"]) }))).toEqual([
      'aria-label="wohnzimmer beitreten"',
    ]);
    expect(offered(list({ of: member([]) }))).toEqual([]);
    expect(
      offered(
        list({ of: member(["join_voice"]), voiceChannelId: "wohnzimmer" }),
      ),
    ).toEqual([]);
  });
});

describe("an empty channel list (GEL-103)", () => {
  const empty = (permissions: ServerDetail["permissions"]): ServerDetail => ({
    ...server,
    role: "member",
    permissions,
    categories: [],
    channels: [],
  });

  it("tells a member without Kanäle sehen why, instead of nothing", () => {
    expect(list({ of: empty(["send_messages"]) })).toContain(
      "Keine deiner Rollen erlaubt dir, Kanäle zu sehen. Frag jemanden, der den Server verwaltet.",
    );
  });

  it("keeps the old line for who may see channels but has none", () => {
    for (const permissions of [["view_channels"], ["administrator"]] as const) {
      const html = list({ of: empty([...permissions]) });
      expect(html).toContain("Für dich gibt es hier noch keine Kanäle.");
      expect(html).not.toContain("Keine deiner Rollen");
    }
    const owned = { ...empty([]), role: "owner" as const };
    expect(list({ of: owned })).not.toContain("Keine deiner Rollen");
  });
});

describe("channel row", () => {
  // Bold only: no role or text says it (the browser test reads the draft).
  it("marks unread channels", () => {
    fixture.badges = { termine: { count: 0, dot: true } };
    expect(row({ coarse: false })).toContain("channel-row is-unread");
  });

  // A muted voice channel mutes its chat (GEL-211); the room stays as
  // reachable as before, so its name keeps its colour.
  it("dims a muted text channel, not a muted voice channel", () => {
    fixture.muted = ["termine"];
    expect(row({ coarse: false })).toContain("is-muted");
    expect(row({ coarse: false, voice: true })).not.toContain("is-muted");
  });

  it("says who is live in a voice channel", () => {
    const html = row({ coarse: false, voice: true, live: ["Mia", "Lena"] });
    expect(html).toContain('title="Mia und Lena sind live"');
    expect(row({ coarse: false, voice: true, live: ["Mia"] })).toContain(
      "Mia ist live",
    );
    expect(row({ coarse: false, voice: true })).not.toContain("live");
  });

  it("marks the own call's channel, Live or not", () => {
    const quiet = row({ coarse: false, voice: true, inVoice: true });
    expect(quiet).toContain("channel-row is-in-voice");
    expect(quiet).toContain('title="termine · verbunden"');
    // A Live there keeps both: the badge and the green speaker.
    const live = row({
      coarse: false,
      voice: true,
      inVoice: true,
      live: ["Mia"],
    });
    expect(live).toContain("is-in-voice");
    expect(live).toContain("Mia ist live");
    expect(row({ coarse: false, voice: true })).not.toContain("is-in-voice");
  });

  // GEL-69 chose the "@"; the number of mentions follows it (GEL-213).
  it("shows how many mentions wait, after an @", () => {
    fixture.badges = { termine: { count: 3, dot: true } };
    expect(row({ coarse: false })).toMatch(/aria-label="3 [^"]*">@ 3</);
    fixture.badges = { termine: { count: 120, dot: true } };
    expect(row({ coarse: false })).toContain(">@ 99+<");
  });

  it("keeps read channels plain", () => {
    const html = row({ coarse: false });
    expect(html).not.toContain("is-unread");
    expect(html).not.toContain("Entwurf");
  });

  it("shows edit and the menu beside the row for a mouse, named by the channel", () => {
    const html = row({ coarse: false });
    expect(html).toContain('aria-label="#termine bearbeiten"');
    expect(html).toMatch(
      /aria-label="Aktionen für #termine" aria-haspopup="menu" aria-expanded="false"/,
    );
    // Deleting is in the menu only.
    expect(html).not.toContain("löschen");
    // The link is the row's way in; the actions take no Tab stop.
    expect(html.match(/tabindex="0"/g)).toHaveLength(1);
    expect(html).toMatch(/<a [^>]*tabindex="0"/);
  });

  it("opens the actions by a long press on a touch screen", () => {
    const html = row({ coarse: true });
    expect(html).not.toContain("bearbeiten");
    // One button stays for screen readers, shown once a keyboard reaches it.
    expect(html).toMatch(
      /<span class="sr-only focus-within:not-sr-only"><button [^>]*aria-label="Aktionen für #termine"/,
    );
  });

  it("gives members the menu of a text channel, without edit", () => {
    const html = row({ coarse: false, manage: false });
    expect(html).toContain('aria-label="Aktionen für #termine"');
    expect(html).not.toContain("bearbeiten");
  });

  // Its chat has notifications to set (GEL-211), so the menu is there
  // without the join too.
  it("gives members who may not join the menu of a voice channel, without join or edit", () => {
    const html = row({ coarse: false, manage: false, voice: true });
    expect(html.match(/aria-label="[^"]*"/g)).toEqual([
      'aria-label="Aktionen für termine"',
    ]);
    expect(html.match(/<button/g)).toHaveLength(1);
  });

  it("puts the join before the other actions of a voice channel", () => {
    const html = row({ coarse: false, voice: true, join: true });
    expect(html.match(/aria-label="[^"]*"/g)).toEqual([
      'aria-label="termine beitreten"',
      'aria-label="termine bearbeiten"',
      'aria-label="Aktionen für termine"',
    ]);
    // The link stays the row's one Tab stop.
    expect(html.match(/tabindex="0"/g)).toHaveLength(1);
    expect(html).toMatch(/<a [^>]*tabindex="0"/);
    // A member who may join has the button and the menu that holds it.
    expect(
      row({ coarse: false, manage: false, voice: true, join: true }).match(
        /aria-label="[^"]*"/g,
      ),
    ).toEqual([
      'aria-label="termine beitreten"',
      'aria-label="Aktionen für termine"',
    ]);
  });

  it("keeps the join in the menu on a touch screen", () => {
    const html = row({ coarse: true, manage: false, voice: true, join: true });
    expect(html).not.toContain("beitreten");
    expect(html).toContain('aria-label="Aktionen für termine"');
  });
});

const participant = {
  kind: "participant" as const,
  key: "p-u-bob",
  member: {
    user_id: "u-bob",
    name: "Bob",
    avatar_url: null,
    server_avatar_url: null,
  },
  flags: { channelId: "voice", muted: true, deafened: false },
  live: false,
};

// What a speaker looks like; what is read out is in the browser test.
describe("sidebar voice participant", () => {
  it("leaves a local mute out of the row", () => {
    const html = renderToStaticMarkup(
      <ParticipantRowView
        row={participant}
        server={server}
        onOpenProfile={() => {}}
      />,
    );
    expect(html).not.toContain("Lokal stummgeschaltet");
  });

  const speaker = (flags: Partial<typeof participant.flags>) => {
    fixture.speaking = ["u-bob"];
    return renderToStaticMarkup(
      <ParticipantRowView
        row={{ ...participant, flags: { ...participant.flags, ...flags } }}
        server={server}
        onOpenProfile={() => {}}
      />,
    );
  };

  it("shows speaking by bars as well as the ring", () => {
    const html = speaker({ muted: false });
    expect(html).toContain('class="sidebar-participant is-speaking"');
    expect(html).toContain('<span class="speaking-bars" aria-hidden="true">');
  });

  // GEL-335
  it("draws a frame as a plain ring, which the speaking ring replaces", () => {
    const row = {
      ...participant,
      member: { ...participant.member, avatar_decoration: "stars" as const },
    };
    const html = (speaking: string[]) => {
      fixture.speaking = speaking;
      return renderToStaticMarkup(
        <ParticipantRowView
          row={{ ...row, flags: { ...row.flags, muted: false } }}
          server={server}
          onOpenProfile={() => {}}
        />,
      );
    };
    expect(html([])).toContain("gel-deco-plain");
    expect(html(["u-bob"])).not.toContain("gel-deco-plain");
  });

  it("shows nobody speaking who is muted or deafened", () => {
    for (const flags of [{ muted: true }, { muted: false, deafened: true }]) {
      const html = speaker(flags);
      expect(html).not.toContain("speaking-bars");
      expect(html).not.toContain("is-speaking");
    }
  });
});

describe("server menu", () => {
  const noop = () => {};
  const menu = (detail: ServerDetail, client = new QueryClient()) =>
    renderToStaticMarkup(
      <QueryClientProvider client={client}>
        <ServerMenuItems
          server={detail}
          muted={false}
          onInvite={noop}
          onNotifications={noop}
          onEditProfile={noop}
          onChooseRoles={noop}
          onShowRules={noop}
          onCreateChannel={noop}
          onCreateCategory={noop}
          onPauseJoins={noop}
          onReport={noop}
          onLeave={noop}
        />
      </QueryClientProvider>,
    );
  /** The menu's entries: their text and whether they are red. */
  const items = (detail: ServerDetail) =>
    [
      ...menu(detail).matchAll(
        /<(?:button|a)[^>]*class="shell-menu-item([^"]*)"[^>]*>(.*?)<\/(?:button|a)>/g,
      ),
    ].map((match) => ({
      text: match[2]!.replace(/<[^>]+>/g, ""),
      danger: match[1]!.includes("is-danger"),
    }));

  it("ends with Server verlassen, in danger colour, for a member", () => {
    const entries = items({
      ...server,
      role: "member",
      permissions: ["create_invites"],
    });
    expect(entries.map((entry) => entry.text)).toEqual([
      "Leute einladen",
      "Benachrichtigungseinstellungen…",
      "Stumme Kanäle ausblenden",
      "Teilnehmer nur als Avatare",
      "Serverprofil bearbeiten",
      "Mitglieder",
      "Server melden",
      "Server verlassen",
    ]);
    expect(entries.map((entry) => entry.danger)).toEqual([
      ...Array<boolean>(7).fill(false),
      true,
    ]);
  });

  it("leads to the rules of a server that has some (GEL-160)", () => {
    const texts = (rules: ServerDetail["rules"]) =>
      items({ ...server, role: "member", rules }).map((entry) => entry.text);
    expect(texts({ text: "Seid nett", required: true, version: 1 })).toContain(
      "Regeln",
    );
    expect(texts(null)).not.toContain("Regeln");
  });

  it("offers no invite to a member without create_invites (GEL-327)", () => {
    const entries = items({ ...server, role: "member", permissions: [] });
    expect(entries.map((entry) => entry.text)).toEqual([
      "Benachrichtigungseinstellungen…",
      "Stumme Kanäle ausblenden",
      "Teilnehmer nur als Avatare",
      "Serverprofil bearbeiten",
      "Mitglieder",
      "Server melden",
      "Server verlassen",
    ]);
  });

  it("offers Rollen wählen to members of a server that has such roles (GEL-163)", () => {
    const games: ServerDetail["roles"][number] = {
      id: "r-games",
      server_id: "s1",
      name: "Spiele",
      color: "blue",
      color2: null,
      icon: null,
      permissions: [],
      position: 0,
      hoist: false,
      mentionable: false,
      self_assignable: false,
      description: null,
      created_at: "2026-12-01T00:00:00Z",
    };
    const texts = (role: ServerDetail["role"], self_assignable: boolean) =>
      items({
        ...server,
        role,
        permissions: [],
        roles: [{ ...games, self_assignable }],
      }).map((entry) => entry.text);
    expect(texts("member", true)).toContain("Rollen wählen");
    expect(texts("member", false)).not.toContain("Rollen wählen");
    expect(texts("owner", true)).not.toContain("Rollen wählen");
  });

  it("offers Server melden to a member, not to the owner (GEL-136)", () => {
    const texts = (role: ServerDetail["role"]) =>
      items({ ...server, role, permissions: [] }).map((entry) => entry.text);
    expect(texts("member")).toContain("Server melden");
    expect(texts("owner")).not.toContain("Server melden");
  });

  it("leads to the join requests that wait, for who answers them (GEL-146)", () => {
    const client = new QueryClient();
    const count = directoryKeys.requestCount("", 0, "s1");
    client.setQueryData(count, 2);
    const moderator: ServerDetail = {
      ...server,
      role: "member",
      permissions: ["moderate_members"],
    };
    expect(menu(moderator, client)).toMatch(
      /hash="server-settings-beitrittsanfragen"[^>]*>.*?Beitrittsanfragen \(2\)/,
    );
    expect(menu({ ...moderator, permissions: [] }, client)).not.toContain(
      "Beitrittsanfragen",
    );
    client.setQueryData(count, 0);
    expect(menu(moderator, client)).not.toContain("Beitrittsanfragen");
  });

  it("counts the open flags beside the settings for their moderators (GEL-136)", () => {
    const client = new QueryClient();
    client.setQueryData(reportKeys.flagCount("", 0, "s1"), 3);
    const moderator = { ...server, role: "member" as const };
    expect(
      menu({ ...moderator, permissions: ["manage_messages"] }, client),
    ).toMatch(
      /Mitglieder<span class="ui-badge[^"]*"><span aria-hidden="true">3<\/span><span class="sr-only">3 offene Meldungen<\/span>/,
    );
    // A member who does not moderate flags sees no count.
    expect(menu({ ...moderator, permissions: [] }, client)).not.toContain(
      "offene Meldungen",
    );
  });

  it("has no Server verlassen for the owner", () => {
    const entries = items({
      ...server,
      role: "owner",
      permissions: ["manage_channels", "manage_server"],
    });
    expect(entries.map((entry) => entry.text)).toEqual([
      "Leute einladen",
      "Benachrichtigungseinstellungen…",
      "Stumme Kanäle ausblenden",
      "Teilnehmer nur als Avatare",
      "Serverprofil bearbeiten",
      "Kanal erstellen",
      "Kategorie erstellen",
      "Servereinstellungen",
      "Beitritte pausieren…",
    ]);
  });

  it("offers Beitritte pausieren to moderators only (GEL-157)", () => {
    const texts = (permissions: ServerDetail["permissions"]) =>
      items({ ...server, role: "member", permissions }).map(
        (entry) => entry.text,
      );
    expect(texts(["moderate_members"])).toContain("Beitritte pausieren…");
    expect(texts(["manage_server"])).toContain("Beitritte pausieren…");
    expect(texts(["create_invites", "manage_messages"])).not.toContain(
      "Beitritte pausieren…",
    );
  });
});
