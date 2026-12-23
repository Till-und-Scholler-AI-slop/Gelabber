// For tests: a server's list as one line. Channels without a category first,
// then each category as "Name: channel channel"; a voice channel has a "*".

import type { ServerDetail } from "./types.ts";

const created_at = "2026-12-22T00:00:00Z";

export function serverOf(line: string): ServerDetail {
  const [loose = "", ...groups] = line.split("|").map((part) => part.trim());
  const channels = (names: string, category_id: string | null) =>
    names
      .split(" ")
      .filter(Boolean)
      .map((name) => ({
        id: name.replace("*", ""),
        server_id: "s1",
        category_id,
        name: name.replace("*", ""),
        kind: name.endsWith("*") ? ("voice" as const) : ("text" as const),
        created_at,
        limited: false,
        role_ids: [],
        user_limit: null,
        audio_quality: "standard" as const,
        topic: null,
        content_warning: null,
      }));
  const parts = groups.map((group) => {
    const [, name = "", names = ""] = /^(.*?):(?: (.*))?$/.exec(group) ?? [];
    return { name, names };
  });
  return {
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
    rail_folder: null,
    stats_since: "2026-12-21T00:00:00Z",
    adult: false,
    adult_notice: false,
    accent: null,
    whiteboard: true,
    webhooks: true,
    categories: parts.map(({ name }) => ({
      id: name,
      server_id: "s1",
      name,
      created_at,
      limited: false,
      role_ids: [],
      send_limited: false,
      send_role_ids: [],
    })),
    channels: [
      ...channels(loose, null),
      ...parts.flatMap(({ name, names }) => channels(names, name)),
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
}

/** The line `serverOf` reads, with loose text channels before voice ones. */
export function listed(server: ServerDetail): string {
  const names = (category: string | null) =>
    server.channels
      .filter((channel) => channel.category_id === category)
      .sort((a, b) =>
        category === null
          ? Number(a.kind === "voice") - Number(b.kind === "voice")
          : 0,
      )
      .map(({ name, kind }) => (kind === "voice" ? `${name}*` : name))
      .join(" ");
  return [
    names(null),
    ...server.categories.map(({ id, name }) => `${name}: ${names(id)}`.trim()),
  ].join(" | ");
}
