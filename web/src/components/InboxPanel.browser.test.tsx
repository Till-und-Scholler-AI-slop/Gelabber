// The inbox (GEL-221): what its two tabs list and where an entry leads,
// with the real router and the API answering from the fixtures.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { DirectMessage } from "../dms/types.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Message } from "../messages/types.ts";
import type { Server, ServerDetail } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  /** What `GET /me/mentions` answers, by its `before`. */
  pages: {} as Record<string, unknown>,
  /** The paths the API was asked for. */
  asked: [] as string[],
  markMany: vi.fn(),
}));

vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: (path: string) => {
    fixture.asked.push(path);
    if (!path.startsWith("/me/mentions")) return new Promise(() => {});
    const before = new URLSearchParams(path.split("?")[1]).get("before");
    // In a later task, as a server does: the page is drawn while it waits.
    return new Promise((resolve) =>
      setTimeout(() => resolve(fixture.pages[before ?? "first"])),
    );
  },
}));
vi.mock("../messages/readState.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/readState.ts")>()),
  useMarkManyRead: () => fixture.markMany,
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { blockKeys } from "../blocks/queries.ts";
import { dmKeys } from "../dms/queries.ts";
import { readKey } from "../messages/readState.ts";
import { serverKeys } from "../servers/queries.ts";
import { InboxPanel } from "./InboxPanel.tsx";
import { closeInbox, showInbox, useInboxView } from "./inboxView.ts";
import { clearToasts, useToasts } from "./toasts.ts";

const ME = "00000000-0000-4000-8000-0000000000e1";
const BO = "00000000-0000-4000-8000-0000000000b0";
const TROLL = "00000000-0000-4000-8000-0000000000f0";
const created_at = "2026-12-16T09:30:00Z";
const uuid = (n: number) =>
  `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;

const server = (id: string, name: string): Server => ({
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
  id,
  name,
  owner_id: ME,
  created_at,
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
});
const wohnzimmer = server("s-wohn", "Wohnzimmer");
const werkbank = server("s-werk", "Werkbank");
const detail = (
  of: Server,
  channels: [id: string, name: string, kind: "text" | "voice"][],
): ServerDetail => ({
  ...of,
  categories: [],
  channels: channels.map(([id, name, kind]) => ({
    id,
    server_id: of.id,
    category_id: null,
    name,
    kind,
    created_at,
    limited: false,
    role_ids: [],
    user_limit: null,
    audio_quality: "standard",
    topic: null,
    content_warning: null,
  })),
  members: [
    [ME, "Lena"],
    [BO, "Bo"],
  ].map(([user_id, name]) => ({
    user_id: user_id!,
    name: name!,
    username: name!.toLowerCase(),
    avatar_url: null,
    nickname: null,
    server_avatar_url: null,
    joined_at: created_at,
    deactivated: false,
    bot: false,
    role: "member",
    role_ids: [],
    status_text: null,
    accent_color: null,
    avatar_decoration: null,
  })),
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});
const boDm: DirectMessage = {
  id: "d-bo",
  kind: "dm",
  callable: true,
  created_at,
  peer: { id: BO, name: "Bo", avatar_url: null },
};

const message = (
  n: number,
  channel_id: string,
  author: [id: string, name: string],
  content: string,
): Message => ({
  id: uuid(n),
  revision: 1,
  created_order: n,
  channel_id,
  author: { id: author[0], name: author[1], avatar_url: null },
  content,
  created_at,
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [ME],
  mention_everyone: false,
});
const inServer = (
  msg: Message,
  of: Server,
  channel: string,
  kind: "text" | "voice" = "text",
) => ({
  message: msg,
  server_id: of.id,
  server_name: of.name,
  channel_name: channel,
  channel_kind: kind,
});

const row = (
  channel_id: string,
  server_id: string | null,
  unread_count: number,
  more: Partial<ReadState> = {},
): ReadState => ({
  channel_id,
  server_id,
  read_message_id: null,
  read_at: null,
  read_order: null,
  membership_at: created_at,
  latest_order: unread_count,
  unread_count,
  mention_count: 0,
  suppress_everyone: false,
  content_hidden: false,
  ...more,
});

let client: QueryClient;
/** What the toasts say, with their button. */
const toasts = () =>
  useToasts
    .getState()
    .toasts.map((toast) => [toast.message, toast.action?.label]);

async function mount() {
  const root = createRootRoute({
    component: () => (
      <>
        <InboxPanel />
        <Outlet />
      </>
    ),
  });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({ getParentRoute: () => root, path: "/" }),
      createRoute({
        getParentRoute: () => root,
        path: "/s/$serverId/c/$channelId",
      }),
      createRoute({ getParentRoute: () => root, path: "/d/$channelId" }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await router.load();
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

const dialog = () => page.getByRole("dialog", { name: "Posteingang" });
const mentionLinks = () =>
  [...document.querySelectorAll<HTMLAnchorElement>("a.inbox-mention")].map(
    (link) => link.textContent,
  );

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: ME,
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at,
      locale: "de",
    },
  });
  client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  const generation = scopeGeneration();
  client.setQueryData(serverKeys.list(ME, generation), [wohnzimmer, werkbank]);
  client.setQueryData(
    serverKeys.detail(ME, generation, wohnzimmer.id),
    detail(wohnzimmer, [
      ["allgemein", "allgemein", "text"],
      ["kueche", "küche", "text"],
      ["sofa", "Sofa", "voice"],
    ]),
  );
  client.setQueryData(
    serverKeys.detail(ME, generation, werkbank.id),
    detail(werkbank, [["bau", "bau", "text"]]),
  );
  client.setQueryData(dmKeys.list(ME, generation), [boDm]);
  client.setQueryData(blockKeys.list(ME, generation), [
    { id: TROLL, name: "Troll", avatar_url: null },
  ]);
  client.setQueryData(readKey({ userId: ME, generation }), []);
  fixture.asked = [];
  fixture.pages = {};
  fixture.markMany.mockReset();
  fixture.markMany.mockResolvedValue(async () => {});
});
afterEach(() => {
  closeInbox();
  clearToasts();
  useSession.setState({ status: "unknown", user: null });
});

describe("the inbox's mentions", () => {
  beforeEach(() => {
    fixture.pages = {
      first: {
        mentions: [
          inServer(
            message(9, "allgemein", [BO, "Bo"], `Kommst du, <@${ME}>?`),
            wohnzimmer,
            "allgemein",
          ),
          // Blocked a moment ago: the server still sent it.
          inServer(
            message(8, "allgemein", [TROLL, "Troll"], `<@${ME}> hallo`),
            wohnzimmer,
            "allgemein",
          ),
          inServer(
            message(7, "sofa", [BO, "Bo"], `<@${ME}> Film läuft`),
            wohnzimmer,
            "Sofa",
            "voice",
          ),
        ],
        has_more: true,
      },
      "7": {
        mentions: [
          {
            message: message(3, "d-bo", [BO, "Bo"], `Alte Nachricht <@${ME}>`),
            server_id: null,
            server_name: null,
            channel_name: null,
            channel_kind: "dm",
          },
          {
            message: message(2, "g-wander", [BO, "Bo"], `Samstag? <@${ME}>`),
            server_id: null,
            server_name: null,
            channel_name: null,
            channel_kind: "group",
          },
        ],
        has_more: false,
      },
    };
  });

  // GEL-264
  it("say only where before the channel's content warning is confirmed", async () => {
    client.setQueryData(
      readKey({ userId: ME, generation: scopeGeneration() }),
      [row("allgemein", wohnzimmer.id, 1, { content_hidden: true })],
    );
    await mount();
    showInbox({ tab: "mentions" });
    await expect.poll(mentionLinks).toHaveLength(4);
    const [hidden, voice] = mentionLinks();
    expect(hidden).toBe(
      "allgemeinWohnzimmerWird erst angezeigt, wenn du den Kanal öffnest.",
    );
    expect(voice).toContain("Film läuft");
  });

  // GEL-272: a post goes by its forum. The server's detail knows of a new
  // warning before the unread rows are read again.
  it.each([
    ["the forum's unread row", true, false],
    ["the server, before the rows", false, true],
    ["the server, for a forum without a row", undefined, true],
  ])(
    "say only where before the content warning of a post's forum is confirmed, as %s says",
    async (_, content_hidden, marked) => {
      client.setQueryData(
        readKey({ userId: ME, generation: scopeGeneration() }),
        content_hidden === undefined
          ? [row("allgemein", wohnzimmer.id, 0)]
          : [row("hilfe", wohnzimmer.id, 0, { content_hidden })],
      );
      if (marked) {
        const known = detail(wohnzimmer, [["hilfe", "hilfe", "text"]]);
        client.setQueryData(
          serverKeys.detail(ME, scopeGeneration(), wohnzimmer.id),
          {
            ...known,
            channels: known.channels.map((channel) => ({
              ...channel,
              content_warning: "spoiler" as const,
            })),
            channel_notices: ["hilfe"],
          },
        );
      }
      fixture.pages = {
        first: {
          mentions: [
            {
              ...inServer(
                message(9, "frage", [BO, "Bo"], `Er stirbt, <@${ME}>`),
                wohnzimmer,
                "Regelfrage",
              ),
              channel_kind: "post",
              forum_name: "hilfe",
              forum_id: "hilfe",
            },
          ],
          has_more: false,
        },
      };
      await mount();
      showInbox({ tab: "mentions" });
      await expect.poll(mentionLinks).toHaveLength(1);
      const [hidden] = mentionLinks();
      expect(hidden).toContain(
        "Wird erst angezeigt, wenn du den Kanal öffnest.",
      );
      expect(hidden).not.toMatch(/Er stirbt|Bo|Regelfrage/);
    },
  );

  it("lists them newest first without blocked people, and asks for the next page below the last one", async () => {
    await mount();
    showInbox({ tab: "mentions" });
    await expect.poll(mentionLinks).toHaveLength(4);
    expect(fixture.asked).toEqual([
      "/me/mentions?limit=30",
      "/me/mentions?before=7&limit=30",
    ]);
    const [first, voice, dm, group] = mentionLinks();
    // Channel, server, author and the text with the mention named.
    expect(first).toContain("allgemein");
    expect(first).toContain("Wohnzimmer");
    expect(first).toContain("Kommst du, @Lena?");
    expect(voice).toContain("Sofa");
    expect(dm).toContain("Direktnachrichten");
    expect(dm).toContain("Alte Nachricht @Lena");
    // A group's mention (GEL-311) is listed like a direct message's.
    expect(group).toContain("Samstag? @Lena");
    expect(mentionLinks().join()).not.toContain("Troll");
  });

  it("opens the message an entry shows and closes", async () => {
    const router = await mount();
    showInbox({ tab: "mentions" });
    await expect.poll(mentionLinks).toHaveLength(4);
    const links = [
      ...document.querySelectorAll<HTMLAnchorElement>("a.inbox-mention"),
    ];
    // A voice channel's message opens in its chat; a direct one in the DM.
    expect(links[1]?.getAttribute("href")).toBe(
      `/s/s-wohn/c/sofa?m=${uuid(7)}#chat`,
    );
    expect(links[2]?.getAttribute("href")).toBe(`/d/d-bo?m=${uuid(3)}`);

    await userEvent.click(links[0]!);
    await expect
      .poll(() => router.state.location.pathname)
      .toBe("/s/s-wohn/c/allgemein");
    expect(router.state.location.search).toEqual({ m: uuid(9) });
    expect(useInboxView.getState().view).toBeNull();
  });

  it("asks again each time it opens", async () => {
    await mount();
    const firstPages = () =>
      fixture.asked.filter((path) => path === "/me/mentions?limit=30").length;
    showInbox({ tab: "mentions" });
    await expect.poll(firstPages).toBe(1);
    closeInbox();
    await expect.element(dialog()).not.toBeInTheDocument();
    showInbox({ tab: "mentions" });
    await expect.poll(firstPages).toBe(2);
  });

  // GEL-803
  it("stops after a failed next page and reads on when asked to", async () => {
    const next = fixture.pages["7"];
    fixture.pages["7"] = { mentions: "nope" };
    await mount();
    showInbox({ tab: "mentions" });
    await expect
      .element(page.getByText("Die Erwähnungen konnten nicht geladen werden."))
      .toBeVisible();
    // Long enough for the end of the list to be observed again.
    for (let frame = 0; frame < 10; frame += 1)
      await new Promise((resolve) => requestAnimationFrame(resolve));
    const nextPages = () =>
      fixture.asked.filter((path) => path.includes("before=7")).length;
    expect(nextPages()).toBe(1);
    expect(mentionLinks()).toHaveLength(2);

    fixture.pages["7"] = next;
    await userEvent.click(
      page.getByRole("button", { name: "Erneut versuchen" }),
    );
    await expect.poll(mentionLinks).toHaveLength(4);
    expect(nextPages()).toBe(2);
  });

  it("says so when they could not be loaded", async () => {
    fixture.pages = { first: { mentions: "nope" } };
    await mount();
    showInbox({ tab: "mentions" });
    await expect
      .element(page.getByText("Die Erwähnungen konnten nicht geladen werden."))
      .toBeVisible();
    await expect
      .element(page.getByRole("button", { name: "Erneut versuchen" }))
      .toBeVisible();
  });

  it("closes with Strg+I", async () => {
    await mount();
    showInbox({ tab: "mentions" });
    await expect.element(dialog()).toBeVisible();
    await userEvent.keyboard("{Control>}i{/Control}");
    await expect.poll(() => useInboxView.getState().view).toBeNull();
  });
});

describe("the inbox's unread conversations", () => {
  beforeEach(() => {
    client.setQueryData(
      readKey({ userId: ME, generation: scopeGeneration() }),
      [
        row("bau", werkbank.id, 1),
        row("allgemein", wohnzimmer.id, 3, { mention_count: 1 }),
        row("kueche", wohnzimmer.id, 5, { muted: true, muted_until: null }),
        row("d-bo", null, 2),
      ],
    );
  });

  const headings = () =>
    [...document.querySelectorAll(".inbox-group__name")].map(
      (heading) => heading.textContent,
    );

  it("groups them, direct messages first, without muted ones, and marks one read", async () => {
    await mount();
    showInbox({ tab: "unread", serverId: null });
    await expect
      .poll(headings)
      .toEqual(["Direktnachrichten", "Wohnzimmer", "Werkbank"]);
    expect(document.body.textContent).not.toContain("küche");
    await expect.element(page.getByText("3 neu")).toBeVisible();
    await expect
      .element(page.getByRole("img", { name: "1 Erwähnung" }))
      .toBeVisible();

    await page
      .getByRole("button", { name: "#allgemein als gelesen markieren" })
      .click();
    expect(fixture.markMany).toHaveBeenCalledWith({ channel: "allgemein" });
    await expect
      .poll(toasts)
      .toEqual([["#allgemein als gelesen markiert", "Rückgängig"]]);
  });

  it("keeps to one server when filtered, marks only that one read, and lets go of the filter", async () => {
    await mount();
    showInbox({ tab: "unread", serverId: wohnzimmer.id });
    await expect.poll(headings).toEqual(["Wohnzimmer"]);
    await expect.element(page.getByText("Nur Wohnzimmer")).toBeVisible();

    await page
      .getByRole("button", { name: "Alles als gelesen markieren" })
      .click();
    expect(fixture.markMany).toHaveBeenCalledWith({ server: wohnzimmer.id });
    // With "Rückgängig", which puts the server's read positions back.
    await expect
      .poll(toasts)
      .toEqual([["Wohnzimmer als gelesen markiert", "Rückgängig"]]);

    await page.getByRole("button", { name: "Filter entfernen" }).click();
    await expect
      .poll(headings)
      .toEqual(["Direktnachrichten", "Wohnzimmer", "Werkbank"]);
  });

  it("opens a conversation from its row", async () => {
    const router = await mount();
    showInbox({ tab: "unread", serverId: null });
    await page.getByRole("link", { name: /^bau/ }).click();
    await expect
      .poll(() => router.state.location.pathname)
      .toBe("/s/s-werk/c/bau");
    expect(useInboxView.getState().view).toBeNull();
  });
});
