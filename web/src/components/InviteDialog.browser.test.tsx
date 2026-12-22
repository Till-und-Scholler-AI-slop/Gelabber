import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import type { Friend } from "../friends/types.ts";
import type { Invite, ServerDetail } from "../servers/types.ts";

const DAY = 24 * 3_600_000;

const fixture = vi.hoisted(() => ({
  own: [] as Invite[],
  create: vi.fn(),
  revoke: vi.fn(),
  friends: [] as Friend[],
  members: [] as string[],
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
      members: fixture.members.map((user_id) => ({ user_id })),
    } as ServerDetail),
  inviteUrl: (code: string) => `https://gelabber.test/invite/${code}`,
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useCreateInvite: () => ({
    mutateAsync: fixture.create,
    isPending: false,
    isError: false,
    error: null,
  }),
  useRevokeInvite: () => ({ mutateAsync: fixture.revoke }),
}));

import { InviteDialog } from "./InviteDialog.tsx";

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
  fixture.friends = [];
  fixture.members = ["u1"];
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

describe("invite dialog", () => {
  it("shows the own link and creates none", async () => {
    const { field } = await openDialog();
    await vi.waitFor(() =>
      expect(field().value).toMatch(/\/invite\/abcdefghjkmn$/),
    );
    expect(fixture.create).not.toHaveBeenCalled();
  });

  it("says what is left of a link from before", async () => {
    const { screen, field } = await openDialog();
    await vi.waitFor(() =>
      expect(field().value).toMatch(/\/invite\/abcdefghjkmn$/),
    );
    await expect
      .element(screen.getByText("3/∞ benutzt", { exact: false }))
      .toBeInTheDocument();
    expect(page.getByText("gültig 7 Tage", { exact: false }).query()).toBe(
      null,
    );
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
      .toHaveTextContent(
        "Du hast diese Person blockiert. Heb die Blockierung auf, um zu schreiben.",
      );
    await userEvent.click(sendTo("Jonas"));
    await expect.element(page.getByText("Gesendet")).toBeInTheDocument();
    const nonces = fixture.createMessage.mock.calls.map((call) => call[5]);
    expect(nonces[0]).toBeTruthy();
    expect(nonces[1]).toBe(nonces[0]);
  });

  it("keeps a link made here once it was sent, and revokes it otherwise", async () => {
    fixture.own = [];
    fixture.friends = [friend("u2", "Jonas")];
    const unsent = await openDialog();
    await expect.element(sendTo("Jonas")).toBeEnabled();
    await unsent.screen.unmount();
    expect(fixture.revoke).toHaveBeenCalledExactlyOnceWith("neuerlinkabc");

    fixture.revoke.mockClear();
    const sent = await openDialog();
    await userEvent.click(sendTo("Jonas"));
    await expect.element(page.getByText("Gesendet")).toBeInTheDocument();
    await sent.screen.unmount();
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
