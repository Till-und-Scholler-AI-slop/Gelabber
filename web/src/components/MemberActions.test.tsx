import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Member, ServerDetail, ServerRole } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  kickPending: false,
  banPending: false,
  kick: vi.fn(),
  ban: vi.fn(),
  confirm: vi.fn<(options: { title: string }) => Promise<boolean>>(
    async () => false,
  ),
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
}));
vi.mock("./confirm.ts", () => ({ confirmAction: fixture.confirm }));
// `handlers()` calls the component outside a render: useT without React.
vi.mock("../i18n/catalog.ts", async (original) => {
  const actual = await original<typeof import("../i18n/catalog.ts")>();
  return {
    ...actual,
    useT:
      (catalog: Parameters<typeof actual.translate>[0]) =>
      (key: string, params?: Record<string, string>) =>
        (actual.translate as (...args: unknown[]) => string)(
          catalog,
          key,
          params,
        ),
  };
});

import { MemberActions } from "./MemberActions.tsx";

const member = (overrides: Partial<Member> = {}): Member => ({
  user_id: "jonas",
  name: "Jonas",
  avatar_url: null,
  joined_at: "2026-01-01T00:00:00Z",
  role: "member",
  role_ids: [],
  ...overrides,
});
const rank = (id: string, position: number): ServerRole => ({
  id,
  server_id: "s",
  name: id,
  color: "blue",
  permissions: [],
  position,
  hoist: false,
  mentionable: false,
  created_at: "2026-01-01T00:00:00Z",
});
// The caller ("self") holds Moderation, below Admins and above Stammgäste.
const server: Pick<
  ServerDetail,
  "id" | "role" | "permissions" | "owner_id" | "members" | "roles"
> = {
  id: "s",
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
type Props = { children?: unknown; onClick?: () => Promise<void> };
/** The kick and ban buttons, from the element tree MemberActions returns. */
function handlers() {
  const details = MemberActions({ server, member: member() }) as ReactElement<{
    children: ReactElement<Props>[];
  }>;
  const actions = details.props.children[1] as ReactElement<Props>;
  const [kick, ban] = actions.props.children as ReactElement<Props>[];
  return { kick: kick.props.onClick!, ban: ban.props.onClick! };
}

describe("member actions", () => {
  beforeEach(() => {
    fixture.kickPending = false;
    fixture.banPending = false;
    fixture.kick.mockReset();
    fixture.ban.mockReset();
    fixture.confirm.mockReset().mockResolvedValue(false);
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

  it("asks before it kicks or bans, and does nothing on Abbrechen", async () => {
    const { kick, ban } = handlers();
    await kick();
    await ban();
    expect(fixture.confirm).toHaveBeenCalledTimes(2);
    expect(fixture.confirm.mock.calls[0][0]).toMatchObject({
      title: "Jonas vom Server entfernen?",
      confirmLabel: "Entfernen",
    });
    expect(fixture.confirm.mock.calls[1][0]).toMatchObject({
      title: "Jonas sperren?",
      confirmLabel: "Sperren",
    });
    expect(fixture.kick).not.toHaveBeenCalled();
    expect(fixture.ban).not.toHaveBeenCalled();

    fixture.confirm.mockResolvedValue(true);
    await handlers().kick();
    expect(fixture.kick).toHaveBeenCalledWith("jonas");
    await handlers().ban();
    expect(fixture.ban).toHaveBeenCalledWith("jonas");
  });

  it("allows one kick or ban at a time", () => {
    fixture.kickPending = true;
    let html = renderToStaticMarkup(
      <MemberActions server={server} member={member()} />,
    );
    expect(button(html, "Vom Server entfernen")).toContain(DISABLED);
    expect(button(html, "Sperren")).toContain(DISABLED);

    fixture.kickPending = false;
    fixture.banPending = true;
    html = renderToStaticMarkup(
      <MemberActions server={server} member={member()} />,
    );
    expect(button(html, "Vom Server entfernen")).toContain(DISABLED);
    expect(button(html, "Sperren")).toContain(DISABLED);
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
