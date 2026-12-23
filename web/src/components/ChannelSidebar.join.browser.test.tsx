// Joining a voice channel from its row in the channel list (GEL-167), with
// the real router and the app's stylesheet: a double click, the row's
// button on hover and focus, and the row's menu.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useParams,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { sidebarRows } from "../servers/rows.ts";
import type { Channel, Permission, ServerDetail } from "../servers/types.ts";

const session = vi.hoisted(() => ({
  joinVoice: vi.fn<(input: { channelId: string }) => void>(),
  badges: {} as Record<string, { count: number; dot: boolean }>,
}));
vi.mock("../messages/useBadge.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/useBadge.ts")>()),
  useBadge: ({ channelId }: { channelId?: string }) =>
    session.badges[channelId ?? ""] ?? { count: 0, dot: false },
  useBadges: () => new Map(Object.entries(session.badges)),
}));
const clipboard = vi.hoisted(() => ({
  copyText: vi.fn<(text: string) => Promise<boolean>>(async () => true),
}));
vi.mock("../servers/clipboard.ts", () => clipboard);
vi.mock("../voice/session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../voice/session.ts")>()),
  joinVoice: session.joinVoice,
}));

import { ChannelList } from "./ChannelSidebar.tsx";
import { useVoiceChatState } from "./voiceChatState.ts";

beforeEach(() => {
  session.joinVoice.mockClear();
  session.badges = {};
  useVoiceChatState.setState({ asked: null });
});

const created_at = "2026-09-13T00:00:00Z";
const channel = (id: string, kind: Channel["kind"]): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind,
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});
const serverWith = (permissions: Permission[]): ServerDetail => ({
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
  id: "s1",
  name: "Spieleabend",
  owner_id: "u1",
  created_at,
  role: "member",
  permissions,
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [
    channel("allgemein", "text"),
    channel("sofa", "voice"),
    channel("werkstatt", "voice"),
  ],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});

/** The channel list in a router, as the workspace mounts it. `inCall`: the
 * voice channel the own call runs in. */
async function mount({
  permissions = ["join_voice"],
  inCall = null,
}: { permissions?: Permission[]; inCall?: string | null } = {}) {
  const server = serverWith(permissions);
  const noop = () => {};
  function Sidebar() {
    const { channelId } = useParams({ strict: false });
    return (
      <>
        <ChannelList
          server={server}
          rows={sidebarRows(server)}
          activeChannelId={channelId}
          voiceChannelId={inCall}
          liveChannels={{}}
          manageChannels={false}
          onEditChannel={noop}
          onDuplicateChannel={() => {}}
          onCreateChannel={noop}
          onEditCategory={noop}
          onOpenProfile={noop}
          onSetStatus={noop}
          onChannelNotifications={noop}
          onCategoryNotifications={noop}
        />
        <Outlet />
        <p style={{ position: "fixed", right: 0, bottom: 0 }}>abseits</p>
      </>
    );
  }
  const root = createRootRoute({ component: Sidebar });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({ getParentRoute: () => root, path: "/" }),
      createRoute({
        getParentRoute: () => root,
        path: "/s/$serverId/c/$channelId",
        component: () => <main>Seite</main>,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await router.load();
  // Every navigation the router starts from here on, also one to the page
  // already open.
  const navigations: string[] = [];
  router.subscribe("onBeforeNavigate", (event) =>
    navigations.push(event.toLocation.pathname),
  );
  const screen = await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  // The pointer rests where the last test left it: off the list with it.
  await userEvent.hover(screen.getByText("abseits"));
  /** Once the router has nothing left to do. */
  const settled = async () => {
    await expect.poll(() => router.state.status).toBe("idle");
    return router.state.location.pathname;
  };
  return { screen, navigations, settled };
}

const row = (name: string) => page.getByRole("link", { name, exact: true });
const joinButton = (name: string) =>
  page.getByRole("button", { name: `${name} beitreten`, exact: true });
/** Out of sight a row's button is out of the accessibility tree too. */
const hidden = (name: string) =>
  expect.element(joinButton(name)).not.toBeInTheDocument();
const joined = () =>
  session.joinVoice.mock.calls.map(([input]) => input.channelId);

// Design review F5: a voice row bold for its chat leads to the message.
describe("an unread voice row", () => {
  // Its name says what is unread after the channel's.
  const unreadRow = () => page.getByRole("link", { name: /^sofa/ });

  it("opens its chat with the page", async () => {
    session.badges = { sofa: { count: 1, dot: true } };
    const { settled } = await mount({ permissions: [] });
    await userEvent.click(unreadRow());
    expect(await settled()).toBe("/s/s1/c/sofa");
    expect(useVoiceChatState.getState().asked).toBe("sofa");
  });

  it("opens the stage alone once its chat is read", async () => {
    const { settled } = await mount({ permissions: [] });
    await userEvent.click(unreadRow());
    expect(await settled()).toBe("/s/s1/c/sofa");
    expect(useVoiceChatState.getState().asked).toBeNull();
  });

  it("still joins from a double click", async () => {
    session.badges = { sofa: { count: 0, dot: true } };
    const { settled } = await mount();
    await userEvent.dblClick(unreadRow());
    expect(await settled()).toBe("/s/s1/c/sofa");
    expect(session.joinVoice).toHaveBeenCalledTimes(1);
    expect(useVoiceChatState.getState().asked).toBe("sofa");
  });
});

describe("joining a voice channel from the channel list", () => {
  it("joins on a double click and opens the page once", async () => {
    const { navigations, settled } = await mount();
    await userEvent.dblClick(row("sofa"));
    expect(await settled()).toBe("/s/s1/c/sofa");
    await expect.element(page.getByText("Seite")).toBeVisible();
    expect(session.joinVoice.mock.calls).toEqual([
      [{ serverId: "s1", channelId: "sofa", channelName: "sofa" }],
    ]);
    // The first click opened the page; the second opened nothing again.
    expect(navigations).toEqual(["/s/s1/c/sofa"]);
  });

  it("only opens the page on a single click", async () => {
    const { navigations, settled } = await mount();
    await userEvent.click(row("sofa"));
    expect(await settled()).toBe("/s/s1/c/sofa");
    expect(navigations).toEqual(["/s/s1/c/sofa"]);
    expect(joined()).toEqual([]);
  });

  it("shows the row's button on hover and joins with it", async () => {
    const { navigations, settled } = await mount();
    await expect.element(row("sofa")).toBeVisible();
    await hidden("sofa");

    await userEvent.hover(row("sofa"));
    await expect.element(joinButton("sofa")).toBeVisible();
    // The other voice channel's stays out of sight.
    await hidden("werkstatt");

    await userEvent.click(joinButton("sofa"));
    expect(joined()).toEqual(["sofa"]);
    expect(await settled()).toBe("/s/s1/c/sofa");
    expect(navigations).toEqual(["/s/s1/c/sofa"]);
  });

  it("shows the row's button while the keyboard is in the row", async () => {
    const { settled } = await mount();
    await expect.element(row("sofa")).toBeVisible();
    await hidden("sofa");
    // The list is one Tab stop, on its first row; ↓ past the heading.
    await userEvent.keyboard("{Tab}{ArrowDown}");
    expect(document.activeElement).toBe(row("sofa").element());
    await expect.element(joinButton("sofa")).toBeVisible();
    await hidden("werkstatt");

    await userEvent.keyboard("{ArrowRight}");
    expect(document.activeElement).toBe(joinButton("sofa").element());
    await userEvent.keyboard("{Enter}");
    expect(joined()).toEqual(["sofa"]);
    expect(await settled()).toBe("/s/s1/c/sofa");
    // The button went with the join: the row's link has the focus.
    expect(document.activeElement).toBe(row("sofa").element());
  });

  it("offers the join first in the row's menu", async () => {
    const { settled } = await mount();
    await userEvent.click(row("sofa"), { button: "right" });
    const menu = page.getByRole("menu", { name: "sofa" });
    const items = menu.getByRole("menuitem");
    await expect.element(items.first()).toHaveTextContent("Beitreten");
    // Set apart from the notifications of the channel's chat (GEL-211).
    expect(
      [...menu.element().querySelectorAll("hr, [role=menuitem]")]
        .slice(0, 4)
        .map((entry) =>
          entry.tagName === "HR" ? "separator" : entry.textContent,
        ),
    ).toEqual([
      "Beitreten",
      "Kanal öffnen",
      "separator",
      "Als gelesen markieren",
    ]);

    await userEvent.click(menu.getByRole("menuitem", { name: "Beitreten" }));
    expect(joined()).toEqual(["sofa"]);
    expect(await settled()).toBe("/s/s1/c/sofa");
    await expect.element(menu).not.toBeInTheDocument();
  });

  // GEL-155: every member has the menu, from the keyboard too.
  it("opens the channel from the menu the menu key opens", async () => {
    session.badges = { sofa: { count: 0, dot: true } };
    const { navigations, settled } = await mount({ permissions: [] });
    const sofa = page.getByRole("link", { name: /^sofa/ });
    await expect.element(sofa).toBeVisible();
    await userEvent.keyboard("{Tab}{ArrowDown}");
    expect(document.activeElement).toBe(sofa.element());
    await userEvent.keyboard("{ContextMenu}");
    const menu = page.getByRole("menu", { name: "sofa" });
    await userEvent.click(menu.getByRole("menuitem", { name: "Kanal öffnen" }));
    expect(await settled()).toBe("/s/s1/c/sofa");
    expect(navigations).toEqual(["/s/s1/c/sofa"]);
    expect(joined()).toEqual([]);
    // As a click on the row: its unread chat opens with the page.
    expect(useVoiceChatState.getState().asked).toBe("sofa");
    await expect.element(menu).not.toBeInTheDocument();

    // A text channel's row is its own way in.
    await userEvent.click(row("allgemein"), { button: "right" });
    await expect
      .element(page.getByRole("menu", { name: "#allgemein" }))
      .toBeVisible();
    expect(
      page.getByRole("menuitem", { name: "Kanal öffnen" }).elements(),
    ).toEqual([]);
  });

  it("copies a link to the channel from the row's menu (GEL-310)", async () => {
    clipboard.copyText.mockClear();
    await mount({ permissions: [] });
    for (const name of ["allgemein", "sofa"]) {
      await userEvent.click(row(name), { button: "right" });
      await userEvent.click(
        page.getByRole("menu").getByRole("menuitem", { name: "Link kopieren" }),
      );
    }
    expect(clipboard.copyText.mock.calls).toEqual([
      [`${location.origin}/s/s1/c/allgemein`],
      [`${location.origin}/s/s1/c/sofa`],
    ]);
  });

  it("offers no join without the permission", async () => {
    const { navigations, settled } = await mount({ permissions: [] });
    await userEvent.dblClick(row("sofa"));
    expect(await settled()).toBe("/s/s1/c/sofa");
    expect(joined()).toEqual([]);
    // Two clicks, as before: nothing took the second one.
    expect(navigations).toEqual(["/s/s1/c/sofa", "/s/s1/c/sofa"]);

    await userEvent.hover(row("sofa"));
    expect(page.getByRole("button", { name: /beitreten/ }).elements()).toEqual(
      [],
    );
    // The menu is there to open the channel and for the notifications of
    // its chat (GEL-211), without the join.
    await userEvent.click(row("sofa"), { button: "right" });
    const menu = page.getByRole("menu", { name: "sofa" });
    await expect
      .element(menu.getByRole("menuitem").first())
      .toHaveTextContent("Kanal öffnen");
    expect(
      menu.getByRole("menuitem", { name: "Beitreten" }).elements(),
    ).toEqual([]);
  });

  // A held finger opens the row's menu; the line under the list says what
  // is in it.
  describe("on a touch screen", () => {
    const hint = () =>
      [...document.querySelectorAll(".sidebar-hold-hint")].map(
        (line) => line.textContent,
      );
    const onTouch = async (permissions: Permission[]) => {
      const real = window.matchMedia.bind(window);
      const touch = vi
        .spyOn(window, "matchMedia")
        .mockImplementation((query) =>
          query === "(pointer: coarse)"
            ? ({
                matches: true,
                media: query,
                addEventListener: () => {},
                removeEventListener: () => {},
              } as unknown as MediaQueryList)
            : real(query),
        );
      try {
        await mount({ permissions });
        await expect.element(row("sofa")).toBeVisible();
        return hint();
      } finally {
        touch.mockRestore();
      }
    };

    it("names the join in the long-press hint", async () => {
      expect(await onTouch(["join_voice"])).toEqual([
        "Gedrückt halten für Beitreten oder Benachrichtigungen.",
      ]);
    });

    it("leaves the join out of the hint without the permission", async () => {
      expect(await onTouch([])).toEqual([
        "Gedrückt halten für Benachrichtigungen.",
      ]);
    });
  });

  it("offers nothing on the channel the own call runs in", async () => {
    await mount({ inCall: "sofa" });
    await userEvent.dblClick(row("sofa"));
    await userEvent.hover(row("sofa"));
    expect(joined()).toEqual([]);
    expect(joinButton("sofa").elements()).toEqual([]);
    // Another voice channel still offers the move.
    await userEvent.hover(row("werkstatt"));
    await expect.element(joinButton("werkstatt")).toBeVisible();
  });
});
