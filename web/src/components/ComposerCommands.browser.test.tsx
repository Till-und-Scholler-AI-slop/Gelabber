// Slash commands in the composer (GEL-85).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const fixture = vi.hoisted(() => ({
  gifs: true,
  members: [] as { user_id: string; name: string; avatar_url: null }[],
}));
const sent = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../messages/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/queries.ts")>()),
  useSendMessage: () => sent,
}));
const feed = vi.hoisted(() => ({ search: vi.fn() }));
vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: { enabled: fixture.gifs } }),
  useGifFeed: (query: string) => {
    feed.search(query);
    return { isPending: true, isError: false, data: undefined };
  },
  useGifFavourites: () => ({ ready: false, gifs: [], full: false }),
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
    mutate: (id: string, then: { onSuccess: (dm: { id: string }) => void }) =>
      then.onSuccess({ id: `dm-${id}` }),
    isPending: false,
  }),
}));
vi.mock("../friends/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../friends/queries.ts")>()),
  useFriends: () => ({ data: { friends: [], incoming: [], outgoing: [] } }),
}));
vi.mock("../discover/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/queries.ts")>()),
  useDirectoryStatus: () => ({ data: { enabled: false } }),
}));

import { createRef } from "react";
import { useSession } from "../auth/store.ts";
import { saveDraft } from "../messages/drafts.ts";
import { setReplyTarget } from "../messages/replyTarget.ts";
import { Composer } from "./Composer.tsx";
import { MentionContext } from "./mentionContext.ts";
import type { ComposerHandle } from "./messagePaneContext.ts";
import "./chat.css";

let channel = 0;
const handle = createRef<ComposerHandle>();
beforeEach(() => {
  sent.mutate.mockReset();
  feed.search.mockReset();
  fixture.gifs = true;
  fixture.members = [];
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  // A channel of its own per test: drafts outlive the component.
  channel += 1;
});

const PLANS = "0190f7a2-0000-7000-8000-0000000000c1";

/** The composer, with the keyboard in it, in a router that knows DMs and a
 * server with the channel #pläne. */
async function composer(props: { textOnly?: boolean } = {}) {
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/",
        component: () => (
          <Composer
            handle={handle}
            channelId={`k${channel}`}
            channelName="allgemein"
            canSend
            canSendFiles
            mention="#"
            author={{ id: "u1", name: "Ada", avatar_url: null }}
            attempts={[]}
            onSent={() => {}}
            onShowAttempt={() => {}}
            {...props}
          />
        ),
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/d/$channelId",
        component: () => <p>Unterhaltung</p>,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <MentionContext.Provider
        value={{
          members: [],
          mentionable: [],
          roles: [],
          channels: [
            { id: PLANS, name: "pläne", kind: "text", category: "Projekte" },
          ],
          me: "u1",
          keywords: false,
        }}
      >
        <RouterProvider router={router as never} />
      </MentionContext.Provider>
    </QueryClientProvider>,
  );
  const field = page.getByRole("combobox", { name: "Nachricht an #allgemein" });
  await userEvent.click(field);
  return { field, router };
}

const list = () => page.getByRole("listbox", { name: "Befehle" });
const names = () =>
  list()
    .getByRole("option")
    .elements()
    .map((option) => option.querySelector("span")?.textContent);
const unknown = () => page.getByText("Diesen Befehl gibt es nicht");

describe("the command list", () => {
  it("opens with / at the start only, filters while typing and completes with Tab", async () => {
    const { field } = await composer();
    await userEvent.keyboard("/");
    await expect.element(list()).toBeVisible();
    expect(names()).toEqual([
      "/gif",
      "/poll",
      "/spoiler",
      "/me",
      "/shrug",
      "/msg",
    ]);
    expect(
      list().getByRole("option", { name: /^\/me/ }).element().textContent,
    ).toContain("Text kursiv senden");
    await userEvent.keyboard("s");
    expect(names()).toEqual(["/spoiler", "/shrug"]);
    await userEvent.keyboard("{ArrowDown}{Tab}");
    await expect.element(field).toHaveValue("/shrug ");
    expect(list().query()).toBeNull();
    expect(sent.mutate).not.toHaveBeenCalled();

    await userEvent.fill(field, "und ");
    await userEvent.keyboard("/");
    expect(list().query()).toBeNull();
  });

  it("puts a clicked command into the field, to write on", async () => {
    const { field } = await composer();
    await userEvent.keyboard("/");
    await list()
      .getByRole("option", { name: /^\/shrug/ })
      .click();
    await expect.element(field).toHaveValue("/shrug ");
    expect(sent.mutate).not.toHaveBeenCalled();
  });

  it("has no /gif where the instance switched GIFs off", async () => {
    fixture.gifs = false;
    await composer();
    await userEvent.keyboard("/g");
    await expect.element(unknown()).toBeVisible();
  });
});

// GEL-318: a message request takes text alone, so neither the GIF button
// nor /gif and /poll are offered.
describe("a message request", () => {
  it("offers no GIF and no poll", async () => {
    await composer({ textOnly: true });
    expect(page.getByRole("button", { name: "GIF senden" }).query()).toBeNull();
    await userEvent.keyboard("/");
    await expect.element(list()).toBeVisible();
    expect(names()).toEqual(["/spoiler", "/me", "/shrug", "/msg"]);
  });
});

describe("running a command", () => {
  it("opens the GIF picker with the search and keeps the reply", async () => {
    setReplyTarget(`k${channel}`, {
      id: "m1",
      channel_id: `k${channel}`,
      author: { id: "u2", name: "Bea", avatar_url: null },
      content: "Wer kommt mit?",
      created_at: "2026-11-27T18:00:00Z",
      edited_at: null,
      attachments: [],
      reactions: [],
      mentions: [],
      mention_everyone: false,
    });
    const { field } = await composer();
    await userEvent.keyboard("/gif cats{Enter}");
    await expect
      .element(page.getByRole("searchbox", { name: "GIF suchen" }))
      .toHaveValue("cats");
    expect(feed.search.mock.calls[0]).toEqual(["cats"]);
    await expect.element(field).toHaveValue("");
    await expect.element(page.getByText(/^Antwort an/)).toBeInTheDocument();
    expect(sent.mutate).not.toHaveBeenCalled();
  });

  it("sends the formatted text, with the attached files", async () => {
    const { field } = await composer();
    const file = new File(["x"], "bild.png", { type: "image/png" });
    const clipboardData = new DataTransfer();
    clipboardData.items.add(file);
    field
      .element()
      .dispatchEvent(
        new ClipboardEvent("paste", { clipboardData, bubbles: true }),
      );
    await expect.element(page.getByText("bild.png")).toBeVisible();
    await userEvent.keyboard("/spoiler das Ende{Enter}");
    expect(sent.mutate.mock.calls[0][0]).toMatchObject({
      content: "||das Ende||",
      files: [{ name: "bild.png" }],
    });
    await expect.element(field).toHaveValue("");
  });

  it("lists channels in the text of a command and sends their link", async () => {
    const { field } = await composer();
    await userEvent.keyboard("/me schreibt in #pl");
    await expect
      .element(page.getByRole("listbox", { name: "Kanal verlinken" }))
      .toBeVisible();
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue("/me schreibt in #pläne ");
    await userEvent.keyboard("{Enter}");
    expect(sent.mutate.mock.calls[0][0]).toMatchObject({
      content: `*schreibt in <#${PLANS}>*`,
    });
  });

  it("sends the GIF that waits for its text along", async () => {
    const gif = {
      slug: "katze",
      query: "",
      gif: {
        provider: "klipy",
        slug: "katze",
        title: "Katze",
        width: 200,
        height: 100,
        url: "/g.webp",
        still: "/g.webp",
      },
    };
    saveDraft("u1", `k${channel}`, { text: "", files: [], gif });
    await composer();
    await expect
      .element(page.getByRole("button", { name: /Katze/ }))
      .toBeVisible();
    await userEvent.keyboard("/me lacht{Enter}");
    expect(sent.mutate.mock.calls[0][0]).toMatchObject({
      content: "*lacht*",
      gif: { slug: "katze" },
    });
  });

  it("runs the lit command on Enter, and completes one that still needs a text", async () => {
    const { field } = await composer();
    await userEvent.keyboard("/me{Enter}");
    await expect.element(field).toHaveValue("/me ");
    await userEvent.keyboard("{Enter}");
    expect(sent.mutate).not.toHaveBeenCalled();
    await expect
      .element(page.getByRole("button", { name: "Senden" }))
      .toBeDisabled();
    await userEvent.fill(field, "/sh");
    await userEvent.keyboard("{Enter}");
    expect(sent.mutate.mock.calls[0][0]).toMatchObject({
      content: "¯\\\\\\_(ツ)\\_/¯",
    });
  });

  it("opens the conversation with the one person of that name", async () => {
    fixture.members = [
      { user_id: "p1", name: "Lena", avatar_url: null },
      { user_id: "p2", name: "Lena Maria", avatar_url: null },
    ];
    const { router } = await composer();
    await userEvent.keyboard("/msg lena{Enter}");
    await expect.element(page.getByText("Unterhaltung")).toBeVisible();
    expect(router.state.location.pathname).toBe("/d/dm-p1");
  });

  it("asks who is meant when two people have the name", async () => {
    fixture.members = [
      { user_id: "p1", name: "Lena", avatar_url: null },
      { user_id: "p2", name: "Lena", avatar_url: null },
    ];
    const { router } = await composer();
    await userEvent.keyboard("/msg Lena{Enter}");
    const dialog = page.getByRole("dialog", { name: "Neue Nachricht" });
    await expect.element(dialog.getByRole("combobox")).toHaveValue("Lena");
    expect(dialog.getByRole("option").elements()).toHaveLength(2);
    expect(router.state.location.pathname).toBe("/");
  });
});

describe("text that starts with a slash", () => {
  it("keeps an unknown command in the field and says so, also after Escape", async () => {
    const { field } = await composer();
    // Not the command that starts like it.
    await userEvent.keyboard("/s bar{Enter}");
    await expect.element(unknown()).toBeVisible();
    await userEvent.fill(field, "");
    await userEvent.keyboard("/foo bar");
    await expect.element(unknown()).toBeVisible();
    await userEvent.keyboard("{Escape}");
    expect(unknown().query()).toBeNull();
    await userEvent.keyboard("{Enter}");
    await expect.element(unknown()).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await page.getByRole("button", { name: "Senden" }).click();
    await expect.element(unknown()).toBeVisible();
    await expect.element(field).toHaveValue("/foo bar");
    expect(sent.mutate).not.toHaveBeenCalled();
  });

  it("sends // as one slash, and a path as it is", async () => {
    await composer();
    await userEvent.keyboard("//me winkt{Enter}");
    await userEvent.keyboard("/home/ada{Enter}");
    expect(sent.mutate.mock.calls.map(([input]) => input.content)).toEqual([
      "/me winkt",
      "/home/ada",
    ]);
  });

  it("takes an unsent message back as text, not as a command", async () => {
    const { field } = await composer();
    handle.current?.takeBack({
      id: "a1",
      content: "/me winkt",
      files: [],
    } as never);
    await expect.element(field).toHaveValue("//me winkt");
  });
});
