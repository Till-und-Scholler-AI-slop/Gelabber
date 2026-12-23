import { expect, it } from "vitest";

import type { DirectMessage } from "../dms/types.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { forwardConversations } from "./forward.ts";

const created_at = "2026-09-13T00:00:00Z";
const channel = (id: string, more: Partial<Channel> = {}): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind: "text",
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
  ...more,
});
const server = (more: Partial<ServerDetail>): ServerDetail => ({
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
  owner_id: "u2",
  created_at,
  role: "member",
  permissions: ["send_messages", "send_files"],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
  ...more,
});
const dm = (id: string, more: Partial<DirectMessage> = {}): DirectMessage => ({
  id,
  kind: "dm",
  callable: true,
  created_at,
  peer: { id: `peer-${id}`, name: id, avatar_url: null },
  ...more,
});

const offered = (
  details: ServerDetail[],
  dms: DirectMessage[] = [],
  { files = false, latest = {} as Record<string, number> } = {},
) =>
  forwardConversations({
    servers: details,
    details,
    dms,
    latest: new Map(Object.entries(latest)),
    userId: "u1",
    files,
    textOnly: !files,
  }).map((entry) => entry.target.channelId);

it("lists the conversation with the newest message first", () => {
  const club = server({
    channels: [channel("allgemein"), channel("still"), channel("spiele")],
  });
  expect(
    offered([club], [dm("mia"), dm("tom")], {
      latest: { allgemein: 5, mia: 2, spiele: 9, tom: 7 },
    }),
  ).toEqual(["spiele", "tom", "allgemein", "mia", "still"]);
});

it("offers only conversations the user writes in", () => {
  const club = server({
    channels: [
      channel("offen"),
      channel("ansagen", { send_limited: true, send_role_ids: ["r1"] }),
      // Who speaks there is limited, not who writes.
      channel("bühne", { kind: "voice", send_limited: true }),
    ],
  });
  const request = { incoming: false, remaining: 1 };
  expect(
    offered(
      [
        club,
        server({ id: "s2", permissions: [], channels: [channel("stumm")] }),
        server({
          id: "s3",
          timeout_until: "2999-01-01T00:00:00Z",
          channels: [channel("pause")],
        }),
      ],
      [
        dm("mia"),
        dm("blockiert", { blocked: true }),
        dm("gelöscht", {
          peer: { id: "u9", name: "", avatar_url: null, deleted: true },
        }),
        dm("anfrage", { request }),
        dm("verbraucht", { request: { ...request, remaining: 0 } }),
        dm("eingang", { request: { incoming: true, remaining: 3 } }),
      ],
    ).toSorted(),
  ).toEqual(["anfrage", "bühne", "mia", "offen"]);
});

it("offers only conversations that take files for a message with files", () => {
  expect(
    offered(
      [
        server({ channels: [channel("bilder")] }),
        server({
          id: "s2",
          permissions: ["send_messages"],
          channels: [channel("nur-text")],
        }),
      ],
      [
        dm("mia"),
        dm("anfrage", { request: { incoming: false, remaining: 2 } }),
      ],
      { files: true },
    ).toSorted(),
  ).toEqual(["bilder", "mia"]);
});
