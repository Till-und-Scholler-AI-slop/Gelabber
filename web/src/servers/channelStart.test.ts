import { describe, expect, it } from "vitest";

import { startInvites } from "./channelStart.ts";
import type { Member, Permission, ServerDetail, ServerRole } from "./types.ts";
import { fakeMember, fakeRole, fakeServerDetail } from "./fixtures.testing.ts";

const role = (id: string, name: string, position: number): ServerRole =>
  fakeRole(id, name, { position });
const member = (user_id: string, name: string): Member =>
  fakeMember(user_id, name, { role: user_id === "lena" ? "owner" : "member" });
const server = (
  permissions: Permission[],
  members = [member("lena", "Lena"), member("jonas", "Jonas")],
): ServerDetail =>
  fakeServerDetail({
    id: "s1",
    name: "Spieleabend",
    owner_id: "lena",
    role: "member",
    permissions,
    member_permissions: ["view_channels"],
    members,
    // Out of position order on purpose.
    roles: [role("r-team", "Team", 1), role("r-mod", "Moderation", 0)],
  });
describe("startInvites (GEL-103)", () => {
  it("claims nothing about people while members are on their way (GEL-1013)", () => {
    const partial: ServerDetail = {
      ...server(["create_invites"], [member("lena", "Lena")]),
      members_left_out: true,
    };
    expect(startInvites(partial, true)).toBe(false);
  });

  it("offers Leute einladen in an empty channel of a server with nobody else", () => {
    const alone = server(["create_invites"], [member("jonas", "Jonas")]);
    expect(startInvites(alone, true)).toBe(true);
    // Messages written, someone else there, or no right to invite: not.
    expect(startInvites(alone, false)).toBe(false);
    expect(startInvites(server(["create_invites"]), true)).toBe(false);
    expect(startInvites(server([], [member("jonas", "Jonas")]), true)).toBe(
      false,
    );
    const owner = {
      ...server([], [member("lena", "Lena")]),
      role: "owner" as const,
    };
    expect(startInvites(owner, true)).toBe(true);
  });
});
