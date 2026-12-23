import { describe, expect, it } from "vitest";

import type { DirectMessage } from "../dms/types.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import { unreadGroups, unreadServers } from "./inboxUnread.ts";

const created_at = "2026-12-01T00:00:00Z";
const NOW = Date.parse("2026-12-17T12:00:00Z");

const row = (
  channel_id: string,
  server_id: string | null,
  unread_count: number,
  more: Partial<ReadState> = {},
): ReadState => ({
  channel_id,
  server_id,
  read_message_id: null,
  read_at: null,
  read_order: null,
  membership_at: created_at,
  latest_order: unread_count,
  unread_count,
  mention_count: 0,
  suppress_everyone: false,
  content_hidden: false,
  ...more,
});
const server = (id: string, name: string): Server => ({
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
  id,
  name,
  owner_id: "ada",
  created_at,
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
});
const detail = (
  of: Server,
  channels: [id: string, name: string, kind: "text" | "voice"][],
): ServerDetail => ({
  ...of,
  categories: [],
  channels: channels.map(([id, name, kind]) => ({
    id,
    server_id: of.id,
    category_id: null,
    name,
    kind,
    created_at,
    limited: false,
    role_ids: [],
    user_limit: null,
    audio_quality: "standard",
    topic: null,
    content_warning: null,
  })),
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});
const dm = (id: string, name: string): DirectMessage => ({
  id,
  kind: "dm",
  callable: true,
  created_at,
  peer: { id: `u-${id}`, name, avatar_url: null },
});

const wohnzimmer = server("s-wohn", "Wohnzimmer");
const werkbank = server("s-werk", "Werkbank");
const details = [
  detail(wohnzimmer, [
    ["allgemein", "allgemein", "text"],
    ["sofa", "Sofa", "voice"],
    ["kueche", "küche", "text"],
  ]),
  detail(werkbank, [["bau", "bau", "text"]]),
];
const dms = [dm("d-bo", "Bo"), dm("d-cy", "Cy")];
// Neither in the rail's order nor in the lists' own.
const rows = [
  row("bau", werkbank.id, 4, { mention_count: 1 }),
  row("kueche", wohnzimmer.id, 2),
  row("allgemein", wohnzimmer.id, 0),
  row("sofa", wohnzimmer.id, 5, { mention_count: 2 }),
  row("d-cy", null, 1),
  row("d-bo", null, 3),
];
const shown = (groups: ReturnType<typeof unreadGroups>) =>
  groups.map((group) => [
    group.server?.name ?? "DMs",
    group.entries.map(
      (entry) => `${entry.name} ${entry.unread}@${entry.mentions}`,
    ),
  ]);

describe("the inbox's unread conversations", () => {
  it("lists the direct messages first, then the servers in the rail's order, each in its list's order", () => {
    const groups = unreadGroups({
      rows,
      servers: [wohnzimmer, werkbank],
      details,
      dms,
      serverId: null,
      now: NOW,
      viewer: "me",
    });
    expect(shown(groups)).toEqual([
      ["DMs", ["Bo 3@0", "Cy 1@0"]],
      // Uncategorised voice rooms come after the text channels there.
      ["Wohnzimmer", ["küche 2@0", "Sofa 5@2"]],
      ["Werkbank", ["bau 4@1"]],
    ]);
    expect(groups[1]?.entries[1]?.kind).toBe("voice");
  });

  // GEL-264
  it("names a post by its title only once its forum's content warning is confirmed", () => {
    const name = (channel_notices: string[]) => {
      const [channel] = details[0]!.channels;
      const groups = unreadGroups({
        rows: [
          row("frage", wohnzimmer.id, 1, {
            forum_id: "hilfe",
            title: "Wie geht der Film aus?",
          }),
        ],
        servers: [wohnzimmer],
        details: [
          {
            ...details[0]!,
            channels: [
              {
                ...channel!,
                id: "hilfe",
                name: "hilfe",
                kind: "forum",
                content_warning: "spoiler",
              },
            ],
            channel_notices,
          },
        ],
        dms: [],
        serverId: null,
        now: NOW,
        viewer: "me",
      });
      return groups[0]?.entries[0]?.name;
    };
    expect(name(["hilfe"])).toBe("hilfe");
    expect(name([])).toBe("hilfe › Wie geht der Film aus?");
  });

  it("leaves muted conversations out, until their mute ends", () => {
    const muted = [
      row("kueche", wohnzimmer.id, 2, { muted: true, muted_until: null }),
      row("bau", werkbank.id, 4, {
        muted: true,
        muted_until: "2026-12-18T00:00:00Z",
      }),
      row("d-bo", null, 3, {
        muted: true,
        muted_until: "2026-12-17T11:00:00Z",
      }),
    ];
    const input = {
      rows: muted,
      servers: [wohnzimmer, werkbank],
      details,
      dms,
      serverId: null,
      now: NOW,
      viewer: "me",
    };
    expect(shown(unreadGroups(input))).toEqual([["DMs", ["Bo 3@0"]]]);
    expect(unreadServers(muted, NOW)).toEqual([]);
  });

  it("keeps to one server when filtered", () => {
    expect(
      shown(
        unreadGroups({
          rows,
          servers: [wohnzimmer, werkbank],
          details,
          dms,
          serverId: werkbank.id,
          now: NOW,
          viewer: "me",
        }),
      ),
    ).toEqual([["Werkbank", ["bau 4@1"]]]);
  });

  it("waits for a server's channels before it names them", () => {
    expect(
      shown(
        unreadGroups({
          rows,
          servers: [wohnzimmer, werkbank],
          details: details.slice(1),
          dms: [],
          serverId: null,
          now: NOW,
          viewer: "me",
        }),
      ),
    ).toEqual([["Werkbank", ["bau 4@1"]]]);
    expect(unreadServers(rows, NOW)).toEqual([werkbank.id, wohnzimmer.id]);
  });
});
