import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Member, ServerDetail, ServerRole } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  kickPending: false,
  banPending: false,
  kick: vi.fn(),
  ban: vi.fn(),
}));
vi.mock("../auth/session.ts", () => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "self", name: "Rafi", avatar_url: null } }),
}));
vi.mock("../servers/queries.ts", () => ({
  useKickMember: () => ({
    isPending: fixture.kickPending,
    mutate: fixture.kick,
  }),
  useBanMember: () => ({ isPending: fixture.banPending, mutate: fixture.ban }),
  useTimeoutMember: () => ({ isPending: false, mutate: vi.fn() }),
  useLiftTimeout: () => ({ isPending: false, mutate: vi.fn() }),
  useResetNickname: () => ({ isPending: false, mutate: vi.fn() }),
  useTransferServer: () => ({ isPending: false, mutate: vi.fn() }),
}));

import { MemberActions } from "./MemberActions.tsx";

const member = (overrides: Partial<Member> = {}): Member => ({
  user_id: "jonas",
  name: "Jonas",
  username: "jonas",
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: "2026-01-01T00:00:00Z",
  deactivated: false,
  bot: false,
  role: "member",
  role_ids: [],
  ...overrides,
});
const rank = (id: string, position: number): ServerRole => ({
  id,
  server_id: "s",
  name: id,
  color: "blue",
  color2: null,
  icon: null,
  permissions: [],
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at: "2026-01-01T00:00:00Z",
});
// The caller ("self") holds Moderation, below Admins and above Stammgäste.
const server: Pick<
  ServerDetail,
  "id" | "name" | "role" | "permissions" | "owner_id" | "members" | "roles"
> = {
  id: "s",
  name: "Wohnzimmer",
  role: "member",
  permissions: ["moderate_members"],
  owner_id: "lena",
  roles: [rank("r-admin", 0), rank("r-mod", 1), rank("r-reg", 2)],
  members: [member({ user_id: "self", role_ids: ["r-mod"] })],
};
/** The attribute React writes for a disabled button. */
const DISABLED = ' disabled=""';
/** The opening tag of the button labelled `label`. */
function button(html: string, label: string): string {
  const match = html.match(new RegExp(`<button[^>]*>${label}</button>`));
  expect(match).not.toBeNull();
  return match![0];
}

describe("member actions", () => {
  beforeEach(() => {
    fixture.kickPending = false;
    fixture.banPending = false;
    fixture.kick.mockReset();
    fixture.ban.mockReset();
  });

  it("keeps kick and ban in a closed Moderation section", () => {
    const html = renderToStaticMarkup(
      <MemberActions server={server} member={member()} />,
    );
    expect(html).toMatch(
      /^<details class="member-moderation"><summary>Moderation<svg/,
    );
    expect(html).not.toContain("<details open");
    expect(button(html, "Vom Server entfernen")).not.toContain(DISABLED);
    expect(button(html, "Sperren")).not.toContain(DISABLED);
  });

  it("allows one kick or ban at a time", () => {
    fixture.kickPending = true;
    let html = renderToStaticMarkup(
      <MemberActions server={server} member={member()} />,
    );
    expect(button(html, "Vom Server entfernen")).toContain(DISABLED);
    expect(button(html, "Sperren")).toContain(DISABLED);
    expect(button(html, "Auszeit …")).toContain(DISABLED);

    fixture.kickPending = false;
    fixture.banPending = true;
    html = renderToStaticMarkup(
      <MemberActions server={server} member={member()} />,
    );
    expect(button(html, "Vom Server entfernen")).toContain(DISABLED);
    expect(button(html, "Sperren")).toContain(DISABLED);
  });

  it("offers to lift a timeout only while it runs (GEL-113)", () => {
    const render = (timeout_until: string | null) =>
      renderToStaticMarkup(
        <MemberActions server={server} member={member({ timeout_until })} />,
      );
    expect(
      button(render("2999-01-01T00:00:00Z"), "Auszeit aufheben"),
    ).not.toContain(DISABLED);
    expect(render("2000-01-01T00:00:00Z")).not.toContain("Auszeit aufheben");
    expect(render(null)).not.toContain("Auszeit aufheben");
    expect(button(render(null), "Auszeit …")).not.toContain(DISABLED);
  });

  it("offers to reset a nickname only where the member has one (GEL-91)", () => {
    const render = (nickname: string | null | undefined) =>
      renderToStaticMarkup(
        <MemberActions server={server} member={member({ nickname })} />,
      );
    expect(button(render("Jo"), "Spitznamen zurücksetzen")).not.toContain(
      DISABLED,
    );
    expect(render(null)).not.toContain("Spitznamen zurücksetzen");
    expect(render(undefined)).not.toContain("Spitznamen zurücksetzen");
  });

  it("offers no nickname reset to whom may not moderate the member (GEL-91)", () => {
    const render = (s: typeof server, m: Member) =>
      renderToStaticMarkup(<MemberActions server={s} member={m} />);
    const named = (overrides: Partial<Member>) =>
      member({ nickname: "Jo", ...overrides });
    // Oneself (the PATCH of one's own profile clears it), the owner, a
    // higher rank, and without moderate_members.
    expect(render(server, named({ user_id: "self" }))).toBe("");
    expect(render(server, named({ role: "owner" }))).toBe("");
    expect(render(server, named({ role_ids: ["r-admin"] }))).toBe("");
    expect(render({ ...server, permissions: [] }, named({}))).toBe("");
  });

  it("shows nothing for the owner, oneself or without moderate_members", () => {
    const render = (s: typeof server, m: Member) =>
      renderToStaticMarkup(<MemberActions server={s} member={m} />);
    expect(render(server, member({ role: "owner" }))).toBe("");
    expect(render(server, member({ user_id: "self" }))).toBe("");
    expect(render({ ...server, permissions: [] }, member())).toBe("");
  });

  it("needs moderate_members, not manage_server, since v0.10", () => {
    const render = (s: typeof server) =>
      renderToStaticMarkup(<MemberActions server={s} member={member()} />);
    expect(render({ ...server, permissions: ["manage_server"] })).toBe("");
    expect(render(server)).toContain("Moderation");
    expect(
      render({ ...server, owner_id: "self", role: "owner", permissions: [] }),
    ).toContain("Moderation");
  });

  it("offers the owner alone to transfer the ownership, not to a deactivated account (GEL-134)", () => {
    const render = (s: typeof server, m: Member) =>
      renderToStaticMarkup(<MemberActions server={s} member={m} />);
    const owner = { ...server, owner_id: "self", role: "owner" as const };
    expect(button(render(owner, member()), "Besitz übertragen")).not.toContain(
      DISABLED,
    );
    expect(render(owner, member({ deactivated: true }))).not.toContain(
      "Besitz übertragen",
    );
    expect(render(server, member())).not.toContain("Besitz übertragen");
  });

  it("reaches only members ranked below the caller's highest role (GEL-317)", () => {
    const render = (role_ids: string[], s: typeof server = server) =>
      renderToStaticMarkup(
        <MemberActions server={s} member={member({ role_ids })} />,
      );
    expect(render([])).toContain("Moderation");
    expect(render(["r-reg"])).toContain("Moderation");
    expect(render(["r-reg", "r-mod"])).toBe("");
    expect(render(["r-admin"])).toBe("");
    // The owner reaches everyone but themselves.
    const owner = { ...server, owner_id: "self", role: "owner" as const };
    expect(render(["r-admin"], owner)).toContain("Moderation");
  });
});
