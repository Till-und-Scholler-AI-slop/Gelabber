// "Als diese Rolle ansehen" (GEL-110): the server as a member with only
// "Alle Mitglieder" and the chosen roles would get it from the API, and
// which channels each role opens.
import { afterEach, describe, expect, it } from "vitest";

import {
  asPreviewed,
  endPreview,
  previewDetail,
  previewing,
  roleReach,
  startPreview,
} from "./preview.ts";
import { BASE_ROLE, talksIn } from "./roles.ts";
import type {
  Category,
  Channel,
  Member,
  ServerDetail,
  ServerRole,
} from "./types.ts";

afterEach(() => endPreview());

const created_at = "2026-12-01T00:00:00Z";
const channel = (id: string, rest: Partial<Channel> = {}): Channel => ({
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
  member_ids: [],
  send_limited: false,
  send_role_ids: [],
  ...rest,
});
const category = (id: string, rest: Partial<Category> = {}): Category => ({
  id,
  server_id: "s1",
  name: id,
  created_at,
  limited: false,
  role_ids: [],
  send_limited: false,
  send_role_ids: [],
  ...rest,
});
const role = (
  id: string,
  position: number,
  permissions: ServerRole["permissions"] = [],
): ServerRole => ({
  id,
  server_id: "s1",
  name: id === "mod" ? "Moderation" : id === "admin" ? "Admins" : "Team",
  color: "blue",
  color2: null,
  icon: null,
  permissions,
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at,
});
const member = (user_id: string, rest: Partial<Member> = {}): Member => ({
  user_id,
  name: user_id,
  username: user_id.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: created_at,
  deactivated: false,
  bot: false,
  role: "member",
  role_ids: [],
  ...rest,
});

// Lena owns it. "Alle Mitglieder" sees and writes; Moderation sees #team
// and writes in #ansagen, Admins are administrators. #lena is opened to
// Lena alone, "Intern" holds only #team, "Leer" is limited to Moderation
// and empty, "Offen" is open and empty.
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
  name: "Wohnzimmer",
  owner_id: "lena",
  created_at,
  role: "owner",
  permissions: [],
  member_permissions: ["view_channels", "send_messages", "join_voice"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [
    category("intern"),
    category("leer", { limited: true, role_ids: ["mod"] }),
    category("offen"),
  ],
  channels: [
    channel("allgemein"),
    channel("ansagen", { send_limited: true, send_role_ids: ["mod"] }),
    channel("team", {
      category_id: "intern",
      limited: true,
      role_ids: ["mod"],
    }),
    channel("lena", { limited: true, member_ids: ["lena", "max"] }),
    channel("buehne", {
      kind: "voice",
      send_limited: true,
      send_role_ids: ["mod"],
    }),
  ],
  members: [
    member("lena", { role: "owner" }),
    member("max", { role_ids: ["admin"] }),
  ],
  roles: [
    role("admin", 0, ["administrator"]),
    role("mod", 1, ["manage_messages", "moderate_members", "speak"]),
    role("team", 2),
  ],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

const ids = (list: { id: string }[]) => list.map((item) => item.id);

describe("the server as a role sees it", () => {
  it("hides a limited channel from who lacks its role, and single members never count", () => {
    expect(ids(previewDetail(server, [], "lena").channels)).toEqual([
      "allgemein",
      "ansagen",
      "buehne",
    ]);
    expect(ids(previewDetail(server, ["mod"], "lena").channels)).toEqual([
      "allgemein",
      "ansagen",
      "team",
      "buehne",
    ]);
  });

  it("keeps a category with a channel it sees, or with none hidden that it sees itself", () => {
    // "Intern" holds only the hidden #team, "Leer" is Moderation's.
    expect(ids(previewDetail(server, [], "lena").categories)).toEqual([
      "offen",
    ]);
    expect(ids(previewDetail(server, ["mod"], "lena").categories)).toEqual([
      "intern",
      "leer",
      "offen",
    ]);
  });

  it("shows no channel and no category without „Kanäle sehen“", () => {
    const blind = { ...server, member_permissions: [] };
    const view = previewDetail(blind, ["team"], "lena");
    expect(view.channels).toEqual([]);
    expect(view.categories).toEqual([]);
  });

  it("shows an administrator role every channel, and lets it talk everywhere", () => {
    const view = previewDetail(server, ["admin"], "lena");
    expect(ids(view.channels)).toEqual(ids(server.channels));
    expect(view.permissions).toContain("administrator");
    const ansagen = server.channels.find((c) => c.id === "ansagen")!;
    expect(talksIn(view, "lena", ansagen)).toEqual({ talks: true });
  });

  it("gives the signed-in user's own row the roles, and leaves the others", () => {
    const view = previewDetail(server, ["mod"], "lena");
    expect(view.role).toBe("member");
    expect(view.members).toEqual([
      member("lena", { role: "member", role_ids: ["mod"] }),
      member("max", { role_ids: ["admin"] }),
    ]);
    const ansagen = server.channels.find((c) => c.id === "ansagen")!;
    expect(talksIn(view, "lena", ansagen)).toEqual({ talks: true });
    expect(talksIn(previewDetail(server, [], "lena"), "lena", ansagen)).toEqual(
      { talks: false, roles: ["Moderation"] },
    );
  });

  it("leaves out the flags that only open management tools", () => {
    expect(previewDetail(server, ["mod"], "lena").permissions).toEqual([
      "view_channels",
      "send_messages",
      "join_voice",
      "speak",
    ]);
    const admin = previewDetail(server, ["admin"], "lena").permissions;
    for (const flag of [
      "manage_server",
      "manage_channels",
      "manage_messages",
      "pin_messages",
      "moderate_members",
      "create_invites",
    ] as const)
      expect(admin).not.toContain(flag);
    expect(admin).toContain("administrator");
  });

  it("applies only to the previewed server, and gives the same view twice", () => {
    expect(asPreviewed(server, null, "lena")).toBe(server);
    expect(asPreviewed(server, { server: "s2", roles: [] }, "lena")).toBe(
      server,
    );
    const preview = { server: "s1", roles: ["mod"] };
    const view = asPreviewed(server, preview, "lena");
    expect(view).not.toBe(server);
    expect(asPreviewed(server, preview, "lena")).toBe(view);
  });

  it("ends for its own server, never for another", () => {
    startPreview({ server: "s1", roles: ["mod"] });
    expect(previewing("s1")).toBe(true);
    expect(previewing(undefined)).toBe(false);
    endPreview("s2");
    expect(previewing("s1")).toBe(true);
    endPreview("s1");
    expect(previewing("s1")).toBe(false);
    expect(previewing(undefined)).toBe(false);
  });
});

describe("which channels a role opens", () => {
  it("lists what a custom role unlocks and where it writes and speaks", () => {
    const reach = roleReach(server, "mod");
    expect(ids(reach.sees)).toEqual(["team"]);
    expect(ids(reach.writes)).toEqual(["ansagen"]);
    expect(ids(reach.speaks)).toEqual(["buehne"]);
    expect(roleReach(server, "team")).toEqual({
      sees: [],
      writes: [],
      speaks: [],
    });
  });

  it("lists what „Alle Mitglieder“ sees, in the sidebar's order", () => {
    expect(ids(roleReach(server, BASE_ROLE).sees)).toEqual([
      "allgemein",
      "ansagen",
      "buehne",
    ]);
    expect(roleReach(server, BASE_ROLE).writes).toEqual([]);
    expect(roleReach(server, BASE_ROLE).speaks).toEqual([]);
  });

  it("lets an administrator role write and speak in every limited channel", () => {
    const reach = roleReach(server, "admin");
    expect(ids(reach.sees)).toEqual(["lena", "team"]);
    expect(ids(reach.writes)).toEqual(["ansagen"]);
    expect(ids(reach.speaks)).toEqual(["buehne"]);
  });
});
