import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { validateFriendsSearch } from "../friends/search.ts";

const fixture = vi.hoisted(() => ({
  directory: true,
  members: [] as { user_id: string; name: string; avatar_url: null }[],
  friends: [] as { id: string; name: string }[],
  /** Whom `POST /api/dms` was asked for. */
  opened: [] as string[],
  /** What `POST /api/dms/groups` was asked for. */
  created: [] as { userIds: readonly string[]; name: string | null }[],
  /** How it answers: nothing (pending) or a failure. */
  createFails: null as Error | null,
}));

vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "me",
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServers: () => ({ data: [{ id: "s1" }], isPending: false }),
  useServerDetails: () => [
    { id: "s1", name: "Spieleabend", members: fixture.members },
  ],
}));
vi.mock("../dms/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/queries.ts")>()),
  useDms: () => ({ data: [] }),
  useOpenDm: () => ({
    mutate: (id: string) => fixture.opened.push(id),
    isPending: false,
  }),
}));
vi.mock("../dms/groupQueries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/groupQueries.ts")>()),
  useCreateGroup: () => ({
    mutate: (
      input: { userIds: readonly string[]; name: string | null },
      handlers: { onError: (error: Error) => void },
    ) => {
      fixture.created.push(input);
      if (fixture.createFails) handlers.onError(fixture.createFails);
    },
    isPending: false,
  }),
}));
vi.mock("../friends/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../friends/queries.ts")>()),
  useFriends: () => ({
    data: {
      friends: fixture.friends.map((user) => ({
        user: { ...user, username: user.name.toLowerCase(), avatar_url: null },
      })),
      incoming: [],
      outgoing: [],
    },
    isPending: false,
  }),
}));
vi.mock("../discover/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/queries.ts")>()),
  useDirectoryStatus: () => ({ data: { enabled: fixture.directory } }),
}));

import { ApiError } from "../api/client.ts";
import { NewMessageDialog } from "./NewMessageDialog.tsx";

beforeEach(() => {
  fixture.directory = true;
  fixture.members = [];
  fixture.friends = [];
  fixture.opened = [];
  fixture.created = [];
  fixture.createFails = null;
});

/** The dialog open on `/d`, in a router that knows where its links lead. */
async function openDialog() {
  const onClose = vi.fn();
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/d",
        component: () => <NewMessageDialog open onClose={onClose} />,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/d/friends",
        validateSearch: validateFriendsSearch,
        component: () => <p>Freunde</p>,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/discover",
        component: () => <p>Entdecken</p>,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/d"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("dialog", { name: "Neue Nachricht" }))
    .toBeVisible();
  return { router, onClose };
}

describe("new message with nobody to write to", () => {
  it("says so in the live region and offers the next steps after it", async () => {
    await openDialog();
    const status = page.getByRole("status");
    await expect
      .element(status)
      .toHaveTextContent(
        "Keine Personen. Schreiben kannst du Freunden und Mitgliedern deiner Server.",
      );
    // Read out is only the text, not the actions.
    expect(status.getByRole("link").query()).toBeNull();
    await expect
      .element(page.getByRole("link", { name: "Freundescode eingeben" }))
      .toBeVisible();
    await expect
      .element(page.getByRole("link", { name: "Server entdecken" }))
      .toBeVisible();
  });

  it("closes and opens Hinzufügen on the friends page for a friend code", async () => {
    const { router, onClose } = await openDialog();
    await page.getByRole("link", { name: "Freundescode eingeben" }).click();
    await expect.element(page.getByText("Freunde")).toBeVisible();
    expect(router.state.location.pathname).toBe("/d/friends");
    expect(router.state.location.search).toEqual({ tab: "add" });
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("closes and opens the server directory", async () => {
    const { router, onClose } = await openDialog();
    await page.getByRole("link", { name: "Server entdecken" }).click();
    await expect.element(page.getByText("Entdecken")).toBeVisible();
    expect(router.state.location.pathname).toBe("/discover");
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("offers no directory while the instance runs none", async () => {
    fixture.directory = false;
    await openDialog();
    await expect
      .element(page.getByRole("link", { name: "Freundescode eingeben" }))
      .toBeVisible();
    expect(
      page.getByRole("link", { name: "Server entdecken" }).query(),
    ).toBeNull();
  });
});

describe("new message to a server member", () => {
  it("says how many messages a request carries until it is accepted", async () => {
    fixture.members = [{ user_id: "p1", name: "Lena", avatar_url: null }];
    await openDialog();
    const option = page.getByRole("option", { name: /Lena/ });
    await expect
      .element(
        option.getByText("Nachrichtenanfrage · Spieleabend", { exact: true }),
      )
      .toBeVisible();
    const rule = option.getByText(
      "Bis zur Annahme 3 Nachrichten, nur Text ohne Links",
      { exact: true },
    );
    await expect.element(rule).toBeVisible();
    // Each line fits the dialog: none ends in "…" (GEL-261 review).
    for (const line of option
      .element()
      .querySelectorAll(".shell-picker-detail"))
      expect(line.scrollWidth, line.textContent ?? "").toBeLessThanOrEqual(
        line.clientWidth,
      );
    // Someone to write to: no next steps for an empty list.
    expect(
      page.getByRole("link", { name: "Freundescode eingeben" }).query(),
    ).toBeNull();
  });
});

// GEL-311: one person picked opens a direct message as before; two to nine
// friends make a group, with a name if one is given.
describe("new message to several friends", () => {
  const friends = (...names: string[]) =>
    names.map((name) => ({ id: `f-${name}`, name }));
  const pick = (name: string) =>
    page.getByRole("option", { name: new RegExp(name) }).click();
  const nameField = () =>
    page.getByRole("textbox", { name: "Gruppenname (optional)" });

  it("writes a direct message to one", async () => {
    fixture.friends = friends("Anna", "Ben");
    await openDialog();
    await pick("Anna");
    await expect
      .element(page.getByRole("option", { name: /Anna/ }))
      .toHaveAttribute("aria-selected", "true");
    expect(nameField().query()).toBeNull();
    await page.getByRole("button", { name: "Nachricht schreiben" }).click();
    expect(fixture.opened).toEqual(["f-Anna"]);
    expect(fixture.created).toEqual([]);
  });

  it("makes a named group of two or more", async () => {
    fixture.friends = friends("Anna", "Ben", "Cem");
    await openDialog();
    await pick("Anna");
    await pick("Ben");
    await nameField().fill("Wanderfreunde");
    await page.getByRole("button", { name: "Gruppe erstellen" }).click();
    expect(fixture.created).toEqual([
      { userIds: ["f-Anna", "f-Ben"], name: "Wanderfreunde" },
    ]);
    expect(fixture.opened).toEqual([]);
  });

  it("makes one without a name when the field stays empty", async () => {
    fixture.friends = friends("Anna", "Ben");
    await openDialog();
    await pick("Anna");
    await pick("Ben");
    await page.getByRole("button", { name: "Gruppe erstellen" }).click();
    expect(fixture.created).toEqual([
      { userIds: ["f-Anna", "f-Ben"], name: null },
    ]);
  });

  it("stops at nine friends", async () => {
    fixture.friends = friends(
      "Anna",
      "Ben",
      "Cem",
      "Dana",
      "Emil",
      "Fritz",
      "Gina",
      "Hugo",
      "Ida",
      "Jan",
    );
    await openDialog();
    for (const name of fixture.friends.slice(0, 9)) await pick(name.name);
    await expect
      .element(page.getByText("Höchstens 9 Freunde in einer neuen Gruppe."))
      .toBeVisible();
    await expect
      .element(page.getByRole("option", { name: /Jan/ }))
      .toHaveAttribute("aria-disabled", "true");
    // A tap on it changes nothing.
    await page.getByRole("option", { name: /Jan/ }).click({ force: true });
    await page.getByRole("button", { name: "Gruppe erstellen" }).click();
    expect(fixture.created[0]?.userIds).toHaveLength(9);
    expect(fixture.created[0]?.userIds).not.toContain("f-Jan");
  });

  it("shows the server's refusal as it says it", async () => {
    fixture.friends = friends("Anna", "Ben");
    fixture.createFails = new ApiError(
      "group_member_refused",
      403,
      "Anna kann nicht hinzugefügt werden.",
    );
    await openDialog();
    await pick("Anna");
    await pick("Ben");
    await page.getByRole("button", { name: "Gruppe erstellen" }).click();
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Gruppe nicht erstellt. Anna kann nicht hinzugefügt werden.",
      );
    // Still open, to pick again.
    await expect
      .element(page.getByRole("dialog", { name: "Neue Nachricht" }))
      .toBeVisible();
  });
});
