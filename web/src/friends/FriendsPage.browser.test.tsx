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
import { openDm } from "../dms/api.ts";
import { useInstallation } from "../pwa/install.ts";
import { sendRequest } from "./api.ts";
import { validateFriendsSearch } from "./search.ts";
import type { Friend, FriendList } from "./types.ts";

const list = vi.hoisted(() => ({
  current: { friends: [], incoming: [], outgoing: [] } as FriendList,
}));

vi.mock("./api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api.ts")>()),
  sendRequest: vi.fn(),
}));

vi.mock("../dms/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/api.ts")>()),
  openDm: vi.fn(),
}));

vi.mock("./queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./queries.ts")>()),
  useFriends: () => ({
    data: list.current,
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
  const dm = createRoute({
    getParentRoute: () => root,
    path: "/d/$channelId",
  });
  const settings = createRoute({
    getParentRoute: () => root,
    path: "/settings/$area",
  });
  const router = createRouter({
    routeTree: root.addChildren([friends, dm, settings]),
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

function friend(
  username: string,
  name: string,
  more: Partial<Pick<Friend, "status" | "status_text" | "status_emoji">> = {},
): Friend {
  return {
    user: { id: username, name, username, avatar_url: null },
    since: "2026-01-01T00:00:00.000Z",
    ...more,
  };
}

const lena = friend("lena", "Lena Berg", {
  status: "d",
  status_text: "Bin im Urlaub",
});
const kai = friend("kai", "Kai Lenz", { status_text: "Bis Montag weg" });

describe("a friend's row", () => {
  it("draws their avatar's frame (GEL-335)", async () => {
    list.current = {
      friends: [{ ...lena, avatar_decoration: "glow" }, kai],
      incoming: [],
      outgoing: [],
    };
    await renderAt("/d/friends?tab=all");
    const picture = (name: string) =>
      page.getByRole("button", { name: `Profil von ${name}` }).element();
    await expect
      .poll(() => picture("Lena Berg").querySelector(".gel-deco-glow"))
      .not.toBeNull();
    expect(picture("Kai Lenz").querySelector(".gel-deco")).toBeNull();
  });
});

const signedIn = () =>
  useSession.setState({
    status: "authenticated",
    user: {
      id: "me",
      email: "me@example.com",
      name: "Ich",
      username: "ich",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });

afterEach(() => {
  list.current = { friends: [], incoming: [], outgoing: [] };
  useSession.setState({ status: "unknown", user: null });
  useInstallation.setState({ desktop: null });
});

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

  it("opens Alle for an unknown tab while nobody is online", async () => {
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

// GEL-285: who is online, the search field, status text, and the ways out
// of a row.
describe("the friend list", () => {
  const rows = () => page.getByRole("list", { name: /^(Online|Alle)$/ });

  it("opens Online while anyone is online, and keeps it in the address", async () => {
    list.current = { friends: [lena, kai], incoming: [], outgoing: [] };
    const router = await renderAt("/d/friends");
    await expect
      .element(page.getByRole("radio", { name: "Online" }))
      .toBeChecked();
    await expect
      .poll(() => router.state.location.search)
      .toEqual({
        tab: "online",
      });
    await expect.element(rows().getByText("Lena Berg")).toBeVisible();
    expect(rows().getByText("Kai Lenz").query()).toBeNull();
  });

  it("opens Alle while nobody is online", async () => {
    list.current = { friends: [kai], incoming: [], outgoing: [] };
    const router = await renderAt("/d/friends");
    await expect
      .element(page.getByRole("radio", { name: "Alle" }))
      .toBeChecked();
    await expect
      .poll(() => router.state.location.search)
      .toEqual({
        tab: "all",
      });
    await expect.element(rows().getByText("Kai Lenz")).toBeVisible();
  });

  it("says when nobody is online on Online", async () => {
    list.current = { friends: [kai], incoming: [], outgoing: [] };
    await renderAt("/d/friends?tab=online");
    await expect
      .element(page.getByText("Gerade ist niemand online."))
      .toBeVisible();
  });

  it("shows the username, presence and status text under the name", async () => {
    list.current = { friends: [lena, kai], incoming: [], outgoing: [] };
    await renderAt("/d/friends?tab=all");
    await expect
      .element(page.getByText("@lena · Nicht stören · Bin im Urlaub"))
      .toBeVisible();
    // Offline friends still say theirs.
    await expect.element(page.getByText("@kai · Bis Montag weg")).toBeVisible();
  });

  it("puts the status emoji before the status text, or alone (GEL-111)", async () => {
    list.current = {
      friends: [
        { ...lena, status_emoji: "🏖️" },
        friend("mo", "Mo Kern", { status: "o", status_emoji: "🎧" }),
      ],
      incoming: [],
      outgoing: [],
    };
    await renderAt("/d/friends?tab=all");
    await expect
      .element(page.getByText("@lena · Nicht stören · 🏖️ Bin im Urlaub"))
      .toBeVisible();
    await expect.element(page.getByText("@mo · Online · 🎧")).toBeVisible();
  });

  it("searches names and usernames in the open tab", async () => {
    list.current = { friends: [lena, kai], incoming: [], outgoing: [] };
    await renderAt("/d/friends?tab=all");
    const search = page.getByRole("searchbox", { name: "Freunde suchen" });
    await search.fill("LEN");
    await expect.element(rows().getByText("Lena Berg")).toBeVisible();
    await expect.element(rows().getByText("Kai Lenz")).toBeVisible();
    await search.fill("berg");
    await expect.element(rows().getByText("Lena Berg")).toBeVisible();
    expect(rows().getByText("Kai Lenz").query()).toBeNull();
    await search.fill("zoe");
    await expect
      .element(page.getByText("Niemand passt zu „zoe“."))
      .toBeVisible();
    await page.getByRole("radio", { name: "Online" }).click();
    await search.fill("kai");
    await expect
      .element(page.getByText("Niemand passt zu „kai“."))
      .toBeVisible();
  });

  it("opens the conversation from a row, and the profile from its avatar", async () => {
    signedIn();
    vi.mocked(openDm).mockReset();
    vi.mocked(openDm).mockResolvedValue({
      id: "dm-lena",
      kind: "dm",
      created_at: "2026-01-01T00:00:00.000Z",
      peer: { ...lena.user },
    } as never);
    list.current = { friends: [lena], incoming: [], outgoing: [] };
    const router = await renderAt("/d/friends?tab=online");
    await page.getByRole("button", { name: "Profil von Lena Berg" }).click();
    await expect.element(page.getByRole("dialog")).toBeVisible();
    expect(openDm).not.toHaveBeenCalled();
    await page
      .getByRole("dialog")
      .getByRole("button", { name: "Schließen" })
      .first()
      .click();
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
    await page.getByText("@lena · Nicht stören · Bin im Urlaub").click();
    await expect.poll(() => router.state.location.pathname).toBe("/d/dm-lena");
    expect(openDm).toHaveBeenCalledWith("lena");
  });

  it("leads to the blocked people in the settings", async () => {
    await renderAt("/d/friends?tab=all");
    await expect
      .element(page.getByRole("link", { name: "Blockierte Personen" }))
      .toHaveAttribute("href", "/settings/blocked");
  });
});

// GEL-285: a friend link opens Hinzufügen with its code in the field.
describe("a friend link's code", () => {
  beforeEach(() => vi.mocked(sendRequest).mockReset());

  it("waits in the field until the request is sent", async () => {
    signedIn();
    vi.mocked(sendRequest).mockResolvedValue({
      status: "pending",
      peer: { id: "bo", name: "Bo", username: "bo", avatar_url: null },
    });
    const router = await renderAt("/d/friends?tab=add&code=k7qx-m2pd");
    const field = page.getByLabelText("Benutzername oder Freundescode");
    await expect.element(field).toHaveValue("K7QX-M2PD");
    expect(sendRequest).not.toHaveBeenCalled();
    await page.getByRole("button", { name: "Anfrage senden" }).click();
    await expect.element(field).toHaveValue("");
    expect(vi.mocked(sendRequest).mock.calls.map(([target]) => target)).toEqual(
      [{ code: "K7QX-M2PD" }],
    );
    expect(router.state.location.search).toEqual({ tab: "add" });
  });

  it("offers the desktop app where it runs", async () => {
    useInstallation.setState({ desktop: "linux" });
    await renderAt("/d/friends?tab=add&code=K7QX-M2PD");
    await expect
      .element(page.getByRole("link", { name: "In der Desktop-App öffnen" }))
      .toHaveAttribute("href", `gelabber://${location.host}/friend/K7QX-M2PD`);
  });

  it("offers no desktop app without a link's code", async () => {
    useInstallation.setState({ desktop: "linux" });
    await renderAt("/d/friends?tab=add");
    await expect
      .element(page.getByLabelText("Benutzername oder Freundescode"))
      .toHaveValue("");
    expect(
      page.getByRole("link", { name: "In der Desktop-App öffnen" }).query(),
    ).toBeNull();
  });
});
