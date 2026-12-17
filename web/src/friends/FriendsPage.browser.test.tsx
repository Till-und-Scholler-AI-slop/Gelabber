import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { useToasts } from "../components/toasts.ts";
import { sendRequest } from "./api.ts";
import { validateFriendsSearch } from "./search.ts";

vi.mock("./api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api.ts")>()),
  sendRequest: vi.fn(),
}));

vi.mock("./queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./queries.ts")>()),
  useFriends: () => ({
    data: { friends: [], incoming: [], outgoing: [] },
    isPending: false,
    isError: false,
    isFetching: false,
    refetch: () => {},
  }),
}));

import { FriendsPage } from "./FriendsPage.tsx";

/** The friends page at `address`, routed as in the app. */
async function renderAt(address: string) {
  const root = createRootRoute();
  const friends = createRoute({
    getParentRoute: () => root,
    path: "/d/friends",
    validateSearch: validateFriendsSearch,
    component: () => <FriendsPage {...friends.useSearch()} />,
  });
  const router = createRouter({
    routeTree: root.addChildren([friends]),
    history: createMemoryHistory({ initialEntries: [address] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("heading", { level: 1, name: "Freunde" }))
    .toBeVisible();
  return router;
}

const addForm = () => page.getByRole("heading", { name: "Freund hinzufügen" });

describe("friends page", () => {
  it("offers to add a friend under an empty list, on the Hinzufügen tab", async () => {
    const router = await renderAt("/d/friends");
    await expect
      .element(page.getByText("Noch keine Freunde.", { exact: false }))
      .toBeVisible();
    expect(addForm().query()).toBeNull();
    await page.getByRole("button", { name: "Freund hinzufügen" }).click();
    await expect.element(addForm()).toBeVisible();
    await expect
      .element(page.getByRole("radio", { name: "Hinzufügen" }))
      .toBeChecked();
    expect(router.state.location.search).toEqual({ tab: "add" });
  });

  it("opens the tab the address names", async () => {
    await renderAt("/d/friends?tab=add");
    await expect.element(addForm()).toBeVisible();
    await expect
      .element(page.getByLabelText("Benutzername oder Freundescode"))
      .toBeVisible();
  });

  it("opens Alle for an unknown tab", async () => {
    await renderAt("/d/friends?tab=blocked");
    await expect
      .element(page.getByText("Noch keine Freunde.", { exact: false }))
      .toBeVisible();
  });
});

// GEL-265: what "Anfrage senden" says when the request does not go out.
describe("sending a friend request", () => {
  beforeEach(() => {
    // A signed-in account: only its mutations report their errors.
    useSession.setState({
      status: "authenticated",
      user: {
        id: "lena",
        email: "lena@example.com",
        name: "Lena",
        username: "lena",
        username_chosen: true,
        avatar_url: null,
        created_at: "2026-01-01T00:00:00.000Z",
        locale: "de",
      },
    });
    useToasts.setState({ toasts: [] });
    vi.mocked(sendRequest).mockReset();
  });
  afterEach(() => {
    useSession.setState({ status: "unknown", user: null });
    useToasts.setState({ toasts: [] });
  });

  async function send(target: string) {
    await renderAt("/d/friends?tab=add");
    await page.getByLabelText("Benutzername oder Freundescode").fill(target);
    await page.getByRole("button", { name: "Anfrage senden" }).click();
  }

  // GEL-269: one field for both.
  it("asks by username, or by code when a dash or space is in it", async () => {
    vi.mocked(sendRequest).mockResolvedValue({
      status: "pending",
      peer: { id: "bo", name: "Bo", username: "bo", avatar_url: null },
    });
    await renderAt("/d/friends?tab=add");
    const field = page.getByLabelText("Benutzername oder Freundescode");
    for (const typed of [" @Bo.B ", "K7QX-M2PD", "k7qx m2pd", "K7QXM2PD"]) {
      await field.fill(typed);
      await page.getByRole("button", { name: "Anfrage senden" }).click();
      await expect.element(field).toHaveValue("");
    }
    expect(vi.mocked(sendRequest).mock.calls.map(([target]) => target)).toEqual(
      [
        { username: "bo.b" },
        { code: "K7QX-M2PD" },
        { code: "k7qx m2pd" },
        { username: "k7qxm2pd" },
      ],
    );
  });

  it("says at the field that nobody has a username", async () => {
    vi.mocked(sendRequest).mockRejectedValue(
      new ApiError("validation_failed", 422, "Some fields are invalid.", {
        username: "unknown",
      }),
    );
    await send("niemand");
    await expect
      .element(
        page.getByText("Niemand hat diesen Benutzernamen oder Freundescode."),
      )
      .toBeVisible();
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("says once, at the field, that no account has an unknown code", async () => {
    vi.mocked(sendRequest).mockRejectedValue(
      new ApiError("validation_failed", 422, "Some fields are invalid.", {
        code: "unknown",
      }),
    );
    await send("ZZZZ-ZZZZ");
    const message = "Zu diesem Code gibt es kein Konto. Prüf, ob er stimmt.";
    await expect.element(page.getByText(message)).toBeVisible();
    expect(page.getByText(message).all()).toHaveLength(1);
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("says when a new request is possible after a decline", async () => {
    vi.mocked(sendRequest).mockRejectedValue(
      new ApiError(
        "friend_request_declined",
        409,
        "You can send a new friend request later.",
        {},
        40 * 60,
      ),
    );
    await send("K7QX-M2PD");
    await expect
      .poll(() => useToasts.getState().toasts.map((t) => t.message))
      .toEqual([
        "Die Anfrage wurde nicht gesendet. Eine neue Freundschaftsanfrage geht in 40 Minuten wieder.",
      ]);
  });
});
