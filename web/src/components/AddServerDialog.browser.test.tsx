// "Server erstellen" from the rail's "+" (GEL-115): what was entered stays
// over "Zurück", and the starter layouts (GEL-142).

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/session.ts";
import type { StarterLayout } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  createServer: vi.fn(),
  listStarterLayouts: vi.fn(),
  navigate: vi.fn(),
  listOwnRequests: vi.fn(),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ to, children }: { to: string; children: ReactNode }) => (
    <a href={to}>{children}</a>
  ),
  useNavigate: () => fixture.navigate,
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  createServer: fixture.createServer,
  listStarterLayouts: fixture.listStarterLayouts,
}));

vi.mock("../discover/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/api.ts")>()),
  listOwnRequests: fixture.listOwnRequests,
}));

import { AddServerDialog } from "./ServerDialogs.tsx";
import { fakeServerDetail } from "../servers/fixtures.testing.ts";

const CREATED = fakeServerDetail({
  id: "s1",
  name: "Werkstatt",
  owner_id: "u1",
  icon_url: null,
  role: "owner",
  permissions: [],
});

const LAYOUTS: StarterLayout[] = [
  ["empty", "Leer"],
  ["friends", "Freunde"],
  ["gaming", "Spielegruppe"],
].map(([id, name]) => ({
  id: id!,
  name: name!,
  layout: { channels: [], categories: [], roles: [] },
}));

let client: QueryClient;
const onClose = vi.fn();
beforeEach(() => {
  for (const call of [...Object.values(fixture), onClose]) call.mockReset();
  client = new QueryClient();
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
  fixture.createServer.mockResolvedValue(CREATED);
  fixture.listOwnRequests.mockResolvedValue([]);
  fixture.listStarterLayouts.mockResolvedValue(LAYOUTS);
});

const name = page.getByLabelText("Name");
const choice = page.getByRole("button", { name: "Server erstellen" });
const create = page.getByRole("button", { name: "Erstellen", exact: true });
const layoutWord = (name: string) =>
  page.getByRole("radio", { name, exact: true });

/** The dialog at its empty create form. */
async function show() {
  await render(
    <QueryClientProvider client={client}>
      <AddServerDialog open onClose={onClose} />
    </QueryClientProvider>,
  );
  await choice.click();
  await expect.element(name).toHaveFocus();
}

it("starts with the friends' channels and creates the chosen layout", async () => {
  await show();
  await expect.element(layoutWord("Freunde")).toBeChecked();
  // "Leer" is the exception, not the first thing to read.
  expect(
    page
      .getByRole("radio")
      .elements()
      .map((word) => word.textContent),
  ).toEqual(["Freunde", "Spielegruppe", "Leer"]);
  await layoutWord("Spielegruppe").click();
  await name.fill("Raid");
  await page.getByRole("button", { name: "Zurück" }).click();
  await choice.click();
  await expect.element(name).toHaveValue("Raid");
  await expect.element(layoutWord("Spielegruppe")).toBeChecked();

  await create.click();
  await expect.poll(() => onClose).toHaveBeenCalledOnce();
  expect(fixture.createServer).toHaveBeenCalledExactlyOnceWith(
    "Raid",
    "gaming",
  );
  expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/s/$serverId",
    params: { serverId: "s1" },
  });
});

it("creates an empty server when the layouts did not load", async () => {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  fixture.listStarterLayouts.mockRejectedValue(
    new ApiError("not_found", 404, "no such route"),
  );
  await show();
  expect(page.getByRole("radio").elements()).toEqual([]);
  await name.fill("Werkstatt");
  await create.click();
  await expect.poll(() => onClose).toHaveBeenCalledOnce();
  expect(fixture.createServer).toHaveBeenCalledExactlyOnceWith(
    "Werkstatt",
    "empty",
  );
});

it("has the button off without a name, and says why on Enter", async () => {
  await show();
  await expect.element(create).toHaveAttribute("aria-disabled", "true");
  await userEvent.keyboard("{Enter}");
  await expect.element(name).toHaveAttribute("aria-invalid", "true");
  expect(fixture.createServer).not.toHaveBeenCalled();
});

it("leads to one's own requests to join while there are any (GEL-150)", async () => {
  const dialog = () =>
    render(
      <QueryClientProvider client={client}>
        <AddServerDialog open onClose={onClose} />
      </QueryClientProvider>,
    );
  const link = page.getByRole("link", { name: "Deine Beitrittsanfragen" });
  const none = await dialog();
  await expect.poll(() => client.isFetching()).toBe(0);
  await expect.element(link).not.toBeInTheDocument();
  await none.unmount();
  fixture.listOwnRequests.mockResolvedValue([{ server_id: "s2" }]);
  await dialog();
  await expect.element(link).toHaveAttribute("href", "/join-requests");
});
