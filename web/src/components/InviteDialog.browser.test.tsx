import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import type { Friend } from "../friends/types.ts";
import type { Invite, Permission, ServerDetail } from "../servers/types.ts";

const DAY = 24 * 3_600_000;

const fixture = vi.hoisted(() => ({
  own: [] as Invite[],
  create: vi.fn(),
  createError: null as Error | null,
  revoke: vi.fn(),
  friends: [] as Friend[],
  members: [] as string[],
  permissions: [] as Permission[],
  approval: false,
  safety: {
    wait_minutes: null as number | null,
    min_account_age_days: null as number | null,
  },
  openDm: vi.fn(),
  createMessage: vi.fn(),
}));

vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "u1",
}));
vi.mock("../friends/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../friends/api.ts")>()),
  listFriends: () =>
    Promise.resolve({ friends: fixture.friends, incoming: [], outgoing: [] }),
}));
vi.mock("../dms/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/api.ts")>()),
  openDm: fixture.openDm,
}));
vi.mock("../messages/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/api.ts")>()),
  createMessage: fixture.createMessage,
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  listOwnInvites: () => Promise.resolve(fixture.own),
  getServer: () =>
    Promise.resolve({
      id: "s1",
      owner_id: "u0",
      member_permissions: fixture.permissions,
      join_approval: fixture.approval,
      roles: ROLES,
      members: fixture.members.map((user_id) => ({
        user_id,
        role: "member",
        role_ids: user_id === "u1" ? ["r-mod"] : [],
      })),
    } as unknown as ServerDetail),
  getSafety: () => Promise.resolve(fixture.safety),
  inviteUrl: (code: string) => `https://gelabber.test/invite/${code}`,
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useCreateInvite: () => ({
    mutateAsync: fixture.create,
    isPending: false,
    isError: fixture.createError !== null,
    error: fixture.createError,
  }),
  useRevokeInvite: () => ({ mutateAsync: fixture.revoke }),
}));

import { InviteDialog } from "./InviteDialog.tsx";
import { revokesSettled } from "./inviteSession.ts";

const { ROLES } = vi.hoisted(() => ({
  ROLES: [
    ["r-admin", "Admins", ["administrator"]],
    ["r-mod", "Moderation", []],
    ["r-reg", "Stammgäste", []],
    ["r-bots", "Automaten", ["administrator"]],
    ["r-guest", "Gäste", []],
    ["r-pick", "Spielrunde", []],
  ].map(([id, name, permissions], position) => ({
    id,
    name,
    permissions,
    position,
    color: null,
    self_assignable: id === "r-pick",
  })),
}));

const link = (code: string, made: number, uses: number): Invite => ({
  code,
  server_id: "s1",
  created_by: "u1",
  created_at: new Date(made).toISOString(),
  expires_at: new Date(made + 7 * DAY).toISOString(),
  max_uses: null,
  uses,
  creator_name: "Lena",
  creator_avatar_url: null,
  role_ids: [],
  admits_directly: false,
});

const friend = (id: string, name: string, more: Partial<Friend> = {}) => ({
  user: {
    id,
    name,
    username: name.toLowerCase(),
    avatar_url: null,
    name_font: null,
    name_color: null,
  },
  since: "2026-12-01T12:00:00Z",
  avatar_decoration: null,
  accent_color: null,
  ...more,
});

beforeEach(() => {
  fixture.createError = null;
  fixture.friends = [];
  fixture.members = ["u1"];
  fixture.permissions = [];
  fixture.approval = false;
  fixture.safety = { wait_minutes: null, min_account_age_days: null };
  fixture.revoke.mockResolvedValue(undefined);
  fixture.openDm.mockImplementation((id: string) =>
    Promise.resolve({ id: `dm-${id}`, kind: "dm", peer: { id } }),
  );
  fixture.createMessage.mockImplementation((channel_id: string) =>
    Promise.resolve({ id: "m1", channel_id }),
  );
  // A week link made yesterday and used three times.
  fixture.own = [link("abcdefghjkmn", Date.now() - DAY, 3)];
  fixture.create.mockImplementation(() =>
    Promise.resolve(link("neuerlinkabc", Date.now(), 0)),
  );
});
afterEach(async () => {
  // Closing may revoke the link shown: while the mocks still answer.
  await cleanup();
  fixture.create.mockReset();
  fixture.revoke.mockReset();
  fixture.openDm.mockReset();
  fixture.createMessage.mockReset();
});

async function openDialog() {
  const screen = await render(
    <QueryClientProvider client={new QueryClient()}>
      <InviteDialog
        server={{ id: "s1", name: "Wohnzimmer" }}
        open
        onClose={() => {}}
      />
    </QueryClientProvider>,
  );
  const field = () =>
    screen.getByLabelText("Einladungslink").element() as HTMLInputElement;
  return { screen, field };
}

const fault = () =>
  new ApiError("internal", 500, "", {}, null, {
    error: "internal",
    request_id: "0123456789abcdef",
  });
const FAULT = "Etwas ist schiefgelaufen. Referenz: 0123456789abcdef";

describe("invite dialog", () => {
  it("says why there is no link", async () => {
    fixture.own = [];
    fixture.createError = fault();
    fixture.create.mockRejectedValue(fixture.createError);
    const { screen } = await openDialog();
    await expect
      .element(screen.getByText(FAULT, { exact: false }))
      .toBeInTheDocument();
  });

  it("says what is left of a link from before", async () => {
    const { screen, field } = await openDialog();
    await vi.waitFor(() =>
      expect(field().value).toMatch(/\/invite\/abcdefghjkmn$/),
    );
    await expect
      .element(screen.getByText("3-mal benutzt", { exact: false }))
      .toBeInTheDocument();
    expect(page.getByText("gültig 1 Woche", { exact: false }).query()).toBe(
      null,
    );
  });

  it("says when its link leads to a request (GEL-153)", async () => {
    const note = () =>
      page.getByText("Über diesen Link fragt man den Beitritt an.");
    fixture.approval = true;
    const { screen } = await openDialog();
    await expect.element(note()).toBeVisible();
    await screen.unmount();

    fixture.own = [{ ...fixture.own[0]!, admits_directly: true }];
    const { field } = await openDialog();
    await vi.waitFor(() =>
      expect(field().value).toMatch(/\/invite\/abcdefghjkmn$/),
    );
    expect(note().query()).toBeNull();
  });

  it("makes a fresh link with Neuer Link", async () => {
    const { screen, field } = await openDialog();
    await vi.waitFor(() =>
      expect(field().value).toMatch(/\/invite\/abcdefghjkmn$/),
    );
    await userEvent.click(screen.getByRole("button", { name: "Neuer Link" }));
    await vi.waitFor(() =>
      expect(field().value).toMatch(/\/invite\/neuerlinkabc$/),
    );
    expect(fixture.create).toHaveBeenCalledExactlyOnceWith({
      expires_in_hours: 168,
    });
    expect(fixture.revoke).not.toHaveBeenCalled();
  });
});

describe("roles on an invite link (GEL-127)", () => {
  const roles = () => page.getByRole("group", { name: "Rollen vergeben" });
  const role = (name: string) => roles().getByRole("checkbox", { name });
  const options = () =>
    userEvent.click(page.getByText("Link-Optionen ändern", { exact: true }));

  it("offers only roles below the own highest, and none that administers", async () => {
    fixture.permissions = ["manage_server"];
    await openDialog();
    await options();
    await expect.element(role("Stammgäste")).toBeInTheDocument();
    await expect.element(role("Gäste")).toBeInTheDocument();
    await expect.element(role("Spielrunde")).toBeInTheDocument();
    expect(roles().getByRole("checkbox").elements()).toHaveLength(3);
  });

  it("offers no roles to someone who may not manage them", async () => {
    const { field } = await openDialog();
    await vi.waitFor(() => expect(field().value).toMatch(/abcdefghjkmn$/));
    await options();
    await expect
      .element(page.getByRole("radiogroup", { name: "Läuft ab nach" }))
      .toBeInTheDocument();
    expect(roles().query()).toBe(null);
  });

  it("makes a link that gives the role and warns about it", async () => {
    fixture.permissions = ["manage_server"];
    const { screen, field } = await openDialog();
    await options();
    const warning = screen.getByText(
      "Wer diesen Link hat, bekommt diese Rollen.",
    );
    await expect.element(role("Stammgäste")).toBeInTheDocument();
    expect(warning.query()).toBe(null);
    fixture.create.mockImplementation(() =>
      Promise.resolve({
        ...link("rollenlinkab", Date.now(), 0),
        role_ids: ["r-reg"],
      }),
    );
    await userEvent.click(role("Stammgäste"));
    await vi.waitFor(() => expect(field().value).toMatch(/rollenlinkab$/));
    expect(fixture.create).toHaveBeenCalledExactlyOnceWith({
      expires_in_hours: 168,
      role_ids: ["r-reg"],
    });
    await expect.element(warning).toBeInTheDocument();
    expect(screen.getByText("keine Wartezeit", { exact: false }).query()).toBe(
      null,
    );
  });

  // Such a role does not count for the waiting period (GEL-163).
  it("says nothing of the wait for a role that members pick themselves", async () => {
    fixture.permissions = ["manage_server"];
    fixture.safety.wait_minutes = 10;
    await openDialog();
    await options();
    await userEvent.click(role("Spielrunde"));
    await expect
      .element(page.getByText("Wer diesen Link hat, bekommt diese Rollen."))
      .toBeInTheDocument();
    const noWait = page.getByText(
      "Mitglieder mit einer Rolle haben keine Wartezeit.",
    );
    expect(noWait.query()).toBe(null);
    await userEvent.click(role("Gäste"));
    await expect.element(noWait).toBeInTheDocument();
  });

  it("opens with a link without roles and finds the role link when asked", async () => {
    fixture.permissions = ["manage_server"];
    fixture.own = [
      { ...link("rollenlinkab", Date.now(), 0), role_ids: ["r-reg"] },
      { ...link("abcdefghjkmn", Date.now() - DAY, 3), role_ids: [] },
    ];
    const { field } = await openDialog();
    await vi.waitFor(() => expect(field().value).toMatch(/abcdefghjkmn$/));
    await options();
    await userEvent.click(role("Stammgäste"));
    await vi.waitFor(() => expect(field().value).toMatch(/rollenlinkab$/));
    expect(fixture.create).not.toHaveBeenCalled();
  });
});

describe("friends in the invite dialog (GEL-123)", () => {
  const sendTo = (name: string) =>
    page.getByRole("button", { name: `Senden an ${name}` });

  it("sends the link shown into the DM with one friend", async () => {
    fixture.friends = [friend("u2", "Jonas"), friend("u3", "Mia")];
    await openDialog();
    await userEvent.click(sendTo("Jonas"));
    await expect.element(page.getByText("Gesendet")).toBeInTheDocument();
    expect(fixture.openDm).toHaveBeenCalledExactlyOnceWith("u2");
    expect(fixture.createMessage).toHaveBeenCalledOnce();
    expect(fixture.createMessage.mock.calls[0]?.slice(0, 2)).toEqual([
      "dm-u2",
      "https://gelabber.test/invite/abcdefghjkmn",
    ]);
    // One friend a click: the other one still can.
    expect(sendTo("Jonas").query()).toBe(null);
    await expect.element(sendTo("Mia")).toBeEnabled();
  });

  it("offers no send to members and leaves deactivated accounts out", async () => {
    fixture.friends = [
      friend("u2", "Jonas"),
      friend("u3", "Mia"),
      friend("u4", "Tom", { deactivated: true }),
    ];
    fixture.members = ["u1", "u3"];
    await openDialog();
    await expect.element(sendTo("Jonas")).toBeInTheDocument();
    await expect.element(page.getByText("Mitglied")).toBeInTheDocument();
    expect(sendTo("Mia").query()).toBe(null);
    expect(page.getByText("Tom").query()).toBe(null);
  });

  it("says why a send failed and sends the same message again", async () => {
    fixture.friends = [friend("u2", "Jonas")];
    fixture.createMessage.mockRejectedValueOnce(
      new ApiError("blocked", 403, "blocked"),
    );
    await openDialog();
    await userEvent.click(sendTo("Jonas"));
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Du hast diese Person blockiert.");
    await userEvent.click(sendTo("Jonas"));
    await expect.element(page.getByText("Gesendet")).toBeInTheDocument();
    const nonces = fixture.createMessage.mock.calls.map((call) => call[5]);
    expect(nonces[0]).toBeTruthy();
    expect(nonces[1]).toBe(nonces[0]);
  });

  it("says why no conversation opened for the link", async () => {
    fixture.friends = [friend("u2", "Jonas")];
    fixture.openDm.mockRejectedValueOnce(fault());
    await openDialog();
    await userEvent.click(sendTo("Jonas"));
    await expect.element(page.getByRole("alert")).toHaveTextContent(FAULT);
    expect(fixture.createMessage).not.toHaveBeenCalled();
  });

  it("keeps a link made here once it was sent, and revokes it otherwise", async () => {
    fixture.own = [];
    fixture.friends = [friend("u2", "Jonas")];
    const unsent = await openDialog();
    await expect.element(sendTo("Jonas")).toBeEnabled();
    await unsent.screen.unmount();
    await vi.waitFor(() =>
      expect(fixture.revoke).toHaveBeenCalledExactlyOnceWith("neuerlinkabc"),
    );

    fixture.revoke.mockClear();
    const sent = await openDialog();
    await userEvent.click(sendTo("Jonas"));
    await expect.element(page.getByText("Gesendet")).toBeInTheDocument();
    await sent.screen.unmount();
    expect(fixture.revoke).not.toHaveBeenCalled();
  });

  it("keeps a link made here that someone joined through", async () => {
    fixture.own = [];
    fixture.create.mockResolvedValue(link("benutztabcde", Date.now(), 0));
    const { screen, field } = await openDialog();
    await vi.waitFor(() =>
      expect(field().value).toMatch(/\/invite\/benutztabcde$/),
    );
    fixture.own = [link("benutztabcde", Date.now(), 1)];
    await screen.unmount();
    // A dialog opened next waits for a revoke on its way.
    await revokesSettled("s1");
    expect(fixture.revoke).not.toHaveBeenCalled();
  });

  it("searches from nine friends on", async () => {
    const names = "Ada Ben Cem Dana Emil Finn Gina Hugo".split(" ");
    fixture.friends = names.map((name) => friend(name, name));
    const { screen } = await openDialog();
    await expect.element(sendTo("Ada")).toBeInTheDocument();
    expect(page.getByRole("searchbox").query()).toBe(null);
    await screen.unmount();

    fixture.friends = [...names, "Ida"].map((name) => friend(name, name));
    await openDialog();
    await userEvent.type(page.getByRole("searchbox"), "ida");
    await expect.element(sendTo("Ida")).toBeInTheDocument();
    expect(sendTo("Ada").query()).toBe(null);
  });
});
