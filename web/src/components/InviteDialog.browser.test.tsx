import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { Invite } from "../servers/types.ts";

const DAY = 24 * 3_600_000;

const fixture = vi.hoisted(() => ({
  own: [] as Invite[],
  create: vi.fn(),
  revoke: vi.fn(),
}));

vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  listOwnInvites: () => Promise.resolve(fixture.own),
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

beforeEach(() => {
  // A week link made yesterday and used three times.
  fixture.own = [link("abcdefghjkmn", Date.now() - DAY, 3)];
  fixture.create.mockImplementation(() =>
    Promise.resolve(link("neuerlinkabc", Date.now(), 0)),
  );
});
afterEach(() => {
  fixture.create.mockReset();
  fixture.revoke.mockReset();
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
