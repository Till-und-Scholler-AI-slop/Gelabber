import { describe, expect, it } from "vitest";

import type { Member, ServerDetail } from "../servers/types.ts";
import { dmCandidates, filterCandidates } from "./people.ts";
import type { DirectMessage } from "./types.ts";

const created_at = "2026-09-13T00:00:00Z";
const member = (user_id: string, name: string) =>
  ({ user_id, name, avatar_url: null }) as Member;
const server = (id: string, name: string, members: Member[]): ServerDetail => ({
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
  owner_id: "me",
  created_at,
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members,
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});
const dm = (id: string, peer: string): DirectMessage => ({
  id,
  kind: "dm",
  callable: true,
  created_at,
  peer: { id: peer, name: peer, avatar_url: null },
});

const details = [
  server("s1", "Spieleabend", [
    member("me", "Rafi"),
    member("u-zoe", "Zoe"),
    member("u-mia", "Mia"),
  ]),
  server("s2", "Kochclub", [member("u-mia", "Mia"), member("u-ben", "Ben")]),
];

describe("new message candidates", () => {
  it("lists everyone the user shares a server with, once, without the user", () => {
    const people = dmCandidates(details, [], "me");
    expect(people.map((person) => person.name)).toEqual(["Ben", "Mia", "Zoe"]);
    expect(people.find((person) => person.id === "u-mia")?.servers).toEqual([
      "Spieleabend",
      "Kochclub",
    ]);
  });

  it("leaves out a bot, which takes no direct message (GEL-292)", () => {
    const bot = { ...member("u-bot", "Wetterfee"), bot: true };
    const people = dmCandidates(
      [server("s1", "Spieleabend", [bot, member("u-mia", "Mia")])],
      [],
      "me",
    );
    expect(people.map((person) => person.name)).toEqual(["Mia"]);
  });

  it("puts people already written to first, with their conversation", () => {
    const people = dmCandidates(details, [dm("d1", "u-zoe")], "me");
    expect(people.map((person) => person.name)).toEqual(["Zoe", "Ben", "Mia"]);
    expect(people[0]?.dmId).toBe("d1");
    expect(people[1]?.dmId).toBeNull();
  });

  it("leaves out a conversation whose peer deleted their account (GEL-291)", () => {
    const deleted: DirectMessage = {
      ...dm("d2", "u-gone"),
      peer: { id: "u-gone", name: "", avatar_url: null, deleted: true },
    };
    const people = dmCandidates(details, [deleted, dm("d1", "u-zoe")], "me");
    expect(people.map((person) => person.id)).not.toContain("u-gone");
    expect(people[0]?.dmId).toBe("d1");
  });

  it("filters by name, best match first", () => {
    const people = dmCandidates(details, [], "me");
    expect(filterCandidates(people, "").map((p) => p.name)).toEqual([
      "Ben",
      "Mia",
      "Zoe",
    ]);
    expect(filterCandidates(people, "mi").map((p) => p.name)).toEqual(["Mia"]);
    expect(filterCandidates(people, "e").map((p) => p.name)).toEqual([
      "Ben",
      "Zoe",
    ]);
  });
});

describe("new message candidates with friends (#563)", () => {
  const friend = (id: string, name: string) => ({
    id,
    name,
    username: name.toLowerCase(),
    avatar_url: null,
  });

  it("offers friends without a shared server before server members", () => {
    const people = dmCandidates(details, [], "me", [friend("u-ida", "Ida")]);
    expect(people.map((person) => person.name)).toEqual([
      "Ida",
      "Ben",
      "Mia",
      "Zoe",
    ]);
    expect(people[0]?.friend).toBe(true);
    expect(people[0]?.servers).toEqual([]);
    expect(people[1]?.friend).toBe(false);
  });

  it("keeps an accepted DM with someone who shares nothing any more", () => {
    const people = dmCandidates(details, [dm("d9", "u-old")], "me");
    expect(people[0]).toMatchObject({ id: "u-old", dmId: "d9", servers: [] });
  });
});
