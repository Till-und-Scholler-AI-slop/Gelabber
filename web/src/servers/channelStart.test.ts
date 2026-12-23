import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { channelStart } from "./channelStart.ts";
import type {
  Channel,
  Member,
  Permission,
  ServerDetail,
  ServerRole,
} from "./types.ts";

const created_at = "2026-12-01T00:00:00Z";
const role = (id: string, name: string, position: number): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color: "blue",
  color2: null,
  icon: null,
  permissions: [],
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at,
});
const member = (user_id: string, name: string): Member => ({
  user_id,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: created_at,
  deactivated: false,
  bot: false,
  role: user_id === "lena" ? "owner" : "member",
  role_ids: [],
});
const server = (
  permissions: Permission[],
  members = [member("lena", "Lena"), member("jonas", "Jonas")],
): ServerDetail => ({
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
  owner_id: "lena",
  created_at,
  role: "member",
  permissions,
  member_permissions: ["view_channels"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members,
  // Out of position order on purpose.
  roles: [role("r-team", "Team", 1), role("r-mod", "Moderation", 0)],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});
const channel = (
  access: Partial<Pick<Channel, "limited" | "role_ids" | "member_ids">> = {},
): Channel => ({
  id: "c1",
  server_id: "s1",
  category_id: null,
  name: "planung",
  kind: "text",
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
  ...access,
});
const audience = (c: Channel) => channelStart(server([]), c, false).audience;

afterEach(() => setLocale("de"));

describe("channelStart (GEL-103)", () => {
  it("names the roles in position order, then the single members", () => {
    expect(
      audience(
        channel({
          limited: true,
          role_ids: ["r-team", "r-mod"],
          member_ids: ["jonas"],
        }),
      ),
    ).toBe("Dieser Kanal ist für Moderation, Team, Jonas.");
  });

  it("says only the owner where no role or member is left", () => {
    expect(audience(channel({ limited: true }))).toBe(
      "Dieser Kanal ist nur für den Inhaber.",
    );
    // A deleted role and a member who left are skipped.
    expect(
      audience(
        channel({ limited: true, role_ids: ["r-gone"], member_ids: ["x"] }),
      ),
    ).toBe("Dieser Kanal ist nur für den Inhaber.");
  });

  it("says nothing about who an open channel is for", () => {
    expect(audience(channel())).toBeNull();
  });

  it("is in English too", () => {
    setLocale("en");
    expect(audience(channel({ limited: true, role_ids: ["r-mod"] }))).toBe(
      "This channel is for Moderation.",
    );
    expect(audience(channel({ limited: true }))).toBe(
      "This channel is only for the owner.",
    );
  });

  it("offers Kanal bearbeiten to who manages channels, the owner included", () => {
    expect(
      channelStart(server(["manage_channels"]), channel(), false).edit,
    ).toBe(true);
    expect(channelStart(server([]), channel(), true).edit).toBe(false);
    const owned = { ...server([]), role: "owner" as const };
    expect(channelStart(owned, channel(), false).edit).toBe(true);
  });

  it("offers Leute einladen in an empty channel of a server with nobody else", () => {
    const alone = server(["create_invites"], [member("jonas", "Jonas")]);
    expect(channelStart(alone, channel(), true).invite).toBe(true);
    // Messages written, someone else there, or no right to invite: not.
    expect(channelStart(alone, channel(), false).invite).toBe(false);
    expect(
      channelStart(server(["create_invites"]), channel(), true).invite,
    ).toBe(false);
    const lone = server([], [member("jonas", "Jonas")]);
    expect(channelStart(lone, channel(), true).invite).toBe(false);
    const owner = {
      ...server([], [member("lena", "Lena")]),
      role: "owner" as const,
    };
    expect(channelStart(owner, channel(), true).invite).toBe(true);
  });
});
