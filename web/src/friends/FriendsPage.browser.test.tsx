import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { commands, page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { testGif } from "../auth/testImages.ts";
import { useConfirm } from "../components/confirm.ts";
import { useToasts } from "../components/toasts.ts";
import { listRequests, openDm } from "../dms/api.ts";
import { useInstallation } from "../pwa/install.ts";
import { sendRequest, withdrawRequest } from "./api.ts";
import { validateFriendsSearch } from "./search.ts";
import type { Friend, FriendList } from "./types.ts";

const list = vi.hoisted(() => ({
  current: { friends: [], incoming: [], outgoing: [] } as FriendList,
}));

vi.mock("./api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api.ts")>()),
  sendRequest: vi.fn(),
  withdrawRequest: vi.fn(),
}));

vi.mock("../dms/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/api.ts")>()),
  openDm: vi.fn(),
  listRequests: vi.fn(async () => []),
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
import { signIn } from "../auth/session.testing.ts";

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
    .element(page.getByRole("heading", { level: 1, name: "Leute" }))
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
    await renderAt("/d/friends");
    const picture = (name: string) =>
      page.getByRole("button", { name: `Profil von ${name}` }).element();
    await expect
      .poll(() => picture("Lena Berg").querySelector(".gel-deco-glow"))
      .not.toBeNull();
    expect(picture("Kai Lenz").querySelector(".gel-deco")).toBeNull();
  });
});

// GEL-1069: every friend has a row, but a picture far below the view waits.
describe("a long list of friends", () => {
  it("loads the pictures in view at once and the others on the way there", async () => {
    const address = (index: number) =>
      `/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-${String(index).padStart(12, "0")}`;
    const names = Array.from({ length: 300 }, (_, index) => `Person ${index}`);
    await commands.serveImages(
      Object.fromEntries(names.map((_, i) => [address(i), [...testGif()]])),
    );
    list.current = {
      friends: names.map((name, index) => {
        const one = friend(`p${index}`, name, index < 5 ? { status: "o" } : {});
        return { ...one, user: { ...one.user, avatar_url: address(index) } };
      }),
      incoming: [],
      outgoing: [],
    };
    await renderAt("/d/friends");
    const requested = async () =>
      new Set((await commands.servedImages()).map(({ url }) => url));
    const first = names.slice(0, 30).map((_, index) => address(index));
    await expect
      .poll(requested)
      .toEqual(
        expect.toSatisfy((urls: Set<string>) =>
          first.every((url) => urls.has(url)),
        ),
      );
    expect(await requested()).not.toContain(address(299));
    expect((await requested()).size).toBeLessThan(200);

    page
      .getByRole("button", { name: "Profil von Person 299" })
      .element()
      .scrollIntoView();
    await expect.poll(requested).toContain(address(299));
  });
});

const signedIn = () => signIn("me", "Ich", { email: "me@example.com" });

afterEach(() => {
  vi.mocked(listRequests).mockReset().mockResolvedValue([]);
  list.current = { friends: [], incoming: [], outgoing: [] };
  useSession.setState({ status: "unknown", user: null });
  useInstallation.setState({ desktop: null });
});

const addDialog = () => page.getByRole("dialog", { name: "Freund hinzufügen" });

describe("friends page", () => {
  it("offers to add a friend on an empty page, and closes that again", async () => {
    signedIn();
    const router = await renderAt("/d/friends");
    await expect.element(page.getByText("Noch keine Freunde.")).toBeVisible();
    expect(addDialog().query()).toBeNull();
    await page.getByRole("button", { name: "Freund hinzufügen" }).click();
    await expect.element(addDialog()).toBeVisible();
    await expect
      .element(page.getByLabelText("Benutzername oder Freundescode"))
      .toHaveFocus();
    expect(router.state.location.search).toEqual({ tab: "add" });
    await addDialog().getByRole("button", { name: "Schließen" }).click();
    await expect.poll(() => router.state.location.search).toEqual({});
    await expect.element(addDialog()).not.toBeInTheDocument();
  });

  it("puts who asks first, then the friends, online ones before the others", async () => {
    signedIn();
    vi.mocked(listRequests).mockResolvedValue([
      {
        id: "d1",
        kind: "dm",
        created_at: "2026-01-01T00:00:00.000Z",
        peer: { id: "ada", name: "Ada", avatar_url: null },
        request: { incoming: true, remaining: 1 },
        shared_servers: [],
        shared_server_count: 0,
      } as never,
    ]);
    list.current = {
      friends: [kai, lena],
      incoming: [{ user: friend("mia", "Mia").user, created_at: "" } as never],
      outgoing: [],
    };
    await renderAt("/d/friends");
    const people = (group: string) =>
      page
        .getByRole("list", { name: group })
        .getByRole("listitem")
        .elements()
        .map((row) => row.querySelector(".friend-row__name span")!.textContent);
    await expect.poll(() => people("Offene Anfragen").length).toBe(2);
    expect(
      page
        .getByRole("heading", { level: 2 })
        .elements()
        .map((heading) => heading.textContent),
    ).toEqual(["Offene Anfragen", "Online", "Offline"]);
    expect(people("Online")).toEqual(["Lena Berg @lena"]);
    expect(people("Offline")).toEqual(["Kai Lenz @kai"]);
  });

  it("withdraws a sent request from Gesendete Anfragen", async () => {
    signedIn();
    vi.mocked(withdrawRequest).mockResolvedValue(undefined);
    list.current = {
      friends: [lena],
      incoming: [],
      outgoing: [{ user: kai.user, created_at: "" } as never],
    };
    await renderAt("/d/friends");
    await page.getByRole("button", { name: "Mehr", exact: true }).click();
    await page.getByRole("menuitem", { name: "Gesendete Anfragen" }).click();
    const sent = page.getByRole("dialog", { name: "Gesendete Anfragen" });
    await expect.element(sent.getByText("Kai Lenz")).toBeVisible();
    await sent.getByRole("button", { name: "Zurückziehen" }).click();
    await expect
      .poll(() => vi.mocked(withdrawRequest).mock.lastCall?.[0])
      .toBe("kai");
  });
});

// GEL-265: what "Anfrage senden" says when the request does not go out.
describe("sending a friend request", () => {
  beforeEach(() => {
    // A signed-in account: only its mutations report their errors.
    signIn("lena", "Lena");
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
    const message = "Diesen Freundescode gibt es nicht.";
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
        "Anfrage nicht gesendet. Eine neue Freundschaftsanfrage geht in 40 Minuten wieder.",
      ]);
  });
});

// GEL-285: who is online, the search field, status text, and the ways out
// of a row.
describe("the friend list", () => {
  const row = (username: string) =>
    page.getByRole("listitem").filter({ hasText: `@${username}` });

  it("shows presence that is more than online, and the status, under the name", async () => {
    list.current = {
      friends: [
        { ...lena, status_emoji: "🏖️" },
        friend("mo", "Mo Kern", { status: "o", status_emoji: "🎧" }),
        kai,
      ],
      incoming: [],
      outgoing: [],
    };
    await renderAt("/d/friends");
    await expect
      .element(row("lena").getByText("Nicht stören, 🏖️ Bin im Urlaub"))
      .toBeVisible();
    // The emoji alone counts as a status too (GEL-111).
    await expect
      .element(row("mo").getByText("🎧", { exact: true }))
      .toBeVisible();
    // Offline friends still say theirs.
    await expect.element(row("kai").getByText("Bis Montag weg")).toBeVisible();
  });

  it("searches names and usernames, and hides the rest", async () => {
    list.current = { friends: [lena, kai], incoming: [], outgoing: [] };
    await renderAt("/d/friends");
    const search = page.getByRole("searchbox", { name: "Freunde suchen" });
    await search.fill("LEN");
    await expect.element(row("lena")).toBeVisible();
    await expect.element(row("kai")).toBeVisible();
    await search.fill("berg");
    await expect.element(row("kai")).not.toBeInTheDocument();
    await expect.element(row("lena")).toBeVisible();
    await search.fill("zoe");
    await expect
      .element(page.getByText("Niemand passt zu „zoe“."))
      .toBeVisible();
  });

  it("asks before it takes a friend off the list", async () => {
    signedIn();
    list.current = { friends: [lena], incoming: [], outgoing: [] };
    await renderAt("/d/friends");
    await page
      .getByRole("button", { name: "Weitere Aktionen für Lena Berg" })
      .click();
    await page.getByRole("menuitem", { name: "Freund entfernen" }).click();
    expect(useConfirm.getState().pending?.title).toContain("Lena Berg");
    useConfirm.setState({ pending: null });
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
    const router = await renderAt("/d/friends");
    await page.getByRole("button", { name: "Profil von Lena Berg" }).click();
    await expect.element(page.getByRole("dialog")).toBeVisible();
    expect(openDm).not.toHaveBeenCalled();
    await userEvent.keyboard("{Escape}");
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
    await page.getByText("Nicht stören, Bin im Urlaub").click();
    await expect.poll(() => router.state.location.pathname).toBe("/d/dm-lena");
    expect(openDm).toHaveBeenCalledWith("lena");
  });

  it("leads to the blocked people in the settings", async () => {
    const router = await renderAt("/d/friends");
    await page.getByRole("button", { name: "Mehr", exact: true }).click();
    await page.getByRole("menuitem", { name: "Blockierte Personen" }).click();
    await expect
      .poll(() => router.state.location.href)
      .toBe("/settings/privacy#blocked");
  });
});

// GEL-285: a friend link opens "Freund hinzufügen" with its code in the field.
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
