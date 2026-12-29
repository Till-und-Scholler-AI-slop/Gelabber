// For tests: a server's list as one line. Channels without a category first,
// then each category as "Name: channel channel"; a voice channel has a "*".

import type { ServerDetail } from "./types.ts";
import { fakeChannel, fakeServerDetail } from "./fixtures.testing.ts";

const created_at = "2026-12-22T00:00:00Z";

export function serverOf(line: string): ServerDetail {
  const [loose = "", ...groups] = line.split("|").map((part) => part.trim());
  const channels = (names: string, category_id: string | null) =>
    names
      .split(" ")
      .filter(Boolean)
      .map((name) =>
        fakeChannel(name.replace("*", ""), {
          category_id,
          kind: name.endsWith("*") ? ("voice" as const) : ("text" as const),
          created_at,
        }),
      );
  const parts = groups.map((group) => {
    const [, name = "", names = ""] = /^(.*?):(?: (.*))?$/.exec(group) ?? [];
    return { name, names };
  });
  return fakeServerDetail({
    id: "s1",
    name: "Spieleabend",
    owner_id: "u1",
    created_at,
    role: "owner",
    permissions: ["manage_channels"],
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
  });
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
