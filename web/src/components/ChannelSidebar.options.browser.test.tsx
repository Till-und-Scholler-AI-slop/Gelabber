// GEL-182: what a member arranges for themselves: muted channels hidden,
// channels pinned, people in voice channels as avatars only.
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { Badge } from "../messages/notifyLevel.ts";
import type { NotificationSetting } from "../messages/notificationSettings.ts";
import type { Member, ServerDetail } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  server: null as unknown,
  badges: {} as Record<string, Badge>,
  /** The channel the shell's keys start from. */
  open: undefined as string | undefined,
  moved: vi.fn(() => Promise.resolve(null)),
}));

vi.mock("../messages/useBadge.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/useBadge.ts")>()),
  useBadge: ({ channelId }: { channelId?: string }) =>
    fixture.badges[channelId ?? ""] ?? { count: 0, dot: false },
  useBadges: () => new Map(Object.entries(fixture.badges)),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  getServer: () => Promise.resolve(fixture.server),
  listServers: () => Promise.resolve([]),
  moveChannel: fixture.moved,
  moveCategory: fixture.moved,
}));
vi.mock("./UserPanel.tsx", () => ({ UserPanel: () => null }));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { settingsKey } from "../messages/notificationSettings.ts";
import { serverOf } from "../servers/channelMoves.testing.ts";
import { useCollapsedCategories } from "../servers/collapsedCategories.ts";
import {
  changeListOptions,
  listOptionsIn,
  useStoredListOptions,
} from "../servers/listOptions.ts";
import { serverKeys, useServer } from "../servers/queries.ts";
import { applyVoiceSig, resetVoiceRoster } from "../voice/roster.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { ChannelSidebar } from "./ChannelSidebar.tsx";
import { isMac } from "./shellShortcuts.ts";
import { useShellShortcuts } from "./useShellShortcuts.ts";
import { useOpenCrowds } from "./voiceRows.ts";
import "../index.css";

const muted = (
  scope: NotificationSetting["scope"],
  id: string,
): NotificationSetting => ({
  scope,
  id,
  level: null,
  muted: true,
  muted_until: null,
  voice: false,
  live: null,
  suppress_everyone: false,
});

function Sidebar() {
  const { data } = useServer("s1");
  useShellShortcuts({
    serverId: "s1",
    channelId: fixture.open,
    dms: false,
    onSwitcher: () => {},
    onInbox: () => {},
    onHelp: () => {},
  });
  return data ? (
    <ChannelSidebar server={data} activeChannelId={fixture.open} />
  ) : null;
}

async function show(
  server: ServerDetail,
  settings: NotificationSetting[] = [],
) {
  fixture.server = server;
  const client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity } },
  });
  const stamp = { userId: "me", generation: scopeGeneration() };
  client.setQueryData(serverKeys.detail("me", scopeGeneration(), "s1"), server);
  client.setQueryData(settingsKey(stamp), settings);
  const router = createRouter({
    routeTree: createRootRoute({
      component: Sidebar,
      notFoundComponent: () => null,
    }),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={client}>
      {/* The tests run without Tailwind, whose class places the rows. */}
      <style>{".relative { position: relative }"}</style>
      <div style={{ width: 240, height: 700, display: "flex" }}>
        <RouterProvider router={router as never} />
      </div>
    </QueryClientProvider>,
  );
  await expect
    .element(page.getByRole("heading", { name: /^Spieleabend/ }))
    .toBeInTheDocument();
  return { path: () => router.state.location.pathname };
}

/** The list from top to bottom: categories as "[X]", headings as "(Y)". */
const shown = () =>
  [
    ...document.querySelectorAll<HTMLElement>(
      ".channel-row-name, .sidebar-category-name, .sidebar-section-heading, .sidebar-divider",
    ),
  ]
    .sort(
      (a, b) => a.getBoundingClientRect().top - b.getBoundingClientRect().top,
    )
    .map((row) =>
      row.matches(".channel-row-name")
        ? row.textContent
        : row.matches(".sidebar-divider")
          ? "—"
          : row.matches(".sidebar-section-heading")
            ? `(${row.textContent})`
            : `[${row.textContent}]`,
    )
    .join(" ");
const link = (name: string) =>
  page.getByRole("link", { name, exact: true }).element() as HTMLElement;
async function pick(channel: string, ...entries: string[]) {
  link(channel).focus();
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  for (const name of entries)
    await page.getByRole("menuitem", { name, exact: true }).click();
}
async function choose(option: string) {
  await page.getByRole("button", { name: "Spieleabend" }).click();
  await page.getByRole("menuitem", { name: "Ansicht" }).click();
  await page.getByRole("menuitemcheckbox", { name: option }).click();
  await userEvent.keyboard("{Escape}{Escape}");
}
const pinned = () =>
  listOptionsIn(useStoredListOptions.getState(), "me", "s1").pinned;
const pin = (...ids: string[]) =>
  changeListOptions("me", "s1", () => ({ pinned: ids }));

beforeEach(() => {
  fixture.badges = {};
  fixture.open = undefined;
  fixture.moved.mockClear();
  useVoice.setState({ ...IDLE_VOICE });
  resetVoiceRoster();
  useOpenCrowds.setState({}, true);
  useCollapsedCategories.setState({ byUser: {} });
  useStoredListOptions.setState({ byUser: {} });
  useSession.setState({
    user: { id: "me" } as ReturnType<typeof useSession.getState>["user"],
  });
});
afterEach(() => useSession.setState({ user: null }));

describe("hiding muted channels", () => {
  it("is an entry of the server menu, and hides those of muted categories too", async () => {
    await show(serverOf("t u | X: a b | Y: c"), [
      muted("channel", "u"),
      muted("category", "X"),
      // With a level of its own, the category's mute does not hold for it.
      { ...muted("channel", "b"), muted: false, level: "all" },
    ]);
    expect(shown()).toBe("t u [X] a b [Y] c");
    await choose("Stumme Kanäle ausblenden");
    await expect.poll(shown).toBe("t [X] b [Y] c");
    await choose("Stumme Kanäle ausblenden");
    await expect.poll(shown).toBe("t u [X] a b [Y] c");
  });

  it("does not hide a muted server's channels", async () => {
    changeListOptions("me", "s1", () => ({ hideMuted: true }));
    await show(serverOf("t | X: a"), [muted("server", "s1")]);
    expect(shown()).toBe("t [X] a");
  });

  it("keeps those with a mention, people, the own call and the open one", async () => {
    changeListOptions("me", "s1", () => ({ hideMuted: true }));
    fixture.badges = {
      mention: { count: 1, dot: false },
      unread: { count: 0, dot: true },
    };
    fixture.open = "open";
    useVoice.setState({ status: "joined", serverId: "s1", channelId: "call" });
    applyVoiceSig({
      op: "sig",
      t: "r",
      s: "s1",
      snap: [{ u: "ada", c: "busy", v: false }],
    });
    const names = ["mention", "unread", "open", "quiet", "call", "busy"];
    await show(
      serverOf("| X: mention unread open quiet call* busy*"),
      names.map((name) => muted("channel", name)),
    );
    expect(shown()).toBe("[X] mention open call busy");
  });

  it("says so when no channel is left", async () => {
    changeListOptions("me", "s1", () => ({ hideMuted: true }));
    await show(serverOf("t"), [muted("channel", "t")]);
    await expect
      .element(page.getByText(/^Alle Kanäle sind stumm und ausgeblendet/))
      .toBeVisible();
  });
});

describe("pinned channels", () => {
  it("are pinned and unpinned from the menu, by any member", async () => {
    await show({
      ...serverOf("t | X: a b"),
      role: "member",
      permissions: [],
    });
    await pick("b", "Anpinnen");
    await expect.poll(shown).toBe("(Angepinnt) b — t [X] a");
    await expect.element(link("b")).toHaveFocus();
    await pick("a", "Anpinnen");
    await expect.poll(shown).toBe("(Angepinnt) b a — t [X]");
    await pick("a", "Verschieben", "Nach oben");
    await expect.poll(shown).toBe("(Angepinnt) a b — t [X]");
    await pick("b", "Abpinnen");
    await expect.poll(shown).toBe("(Angepinnt) a — t [X] b");
    expect(fixture.moved).not.toHaveBeenCalled();
  });

  it("move among themselves with the keys, also for who orders the server", async () => {
    pin("a", "t");
    await show(serverOf("t u | X: a b"));
    expect(shown()).toBe("(Angepinnt) a t — u [X] b");
    link("t").focus();
    const mod = isMac() ? "Meta" : "Control";
    const press = (arrow: string) =>
      userEvent.keyboard(`{${mod}>}{Shift>}{${arrow}}{/Shift}{/${mod}}`);
    await press("ArrowUp");
    await expect.poll(shown).toBe("(Angepinnt) t a — u [X] b");
    expect(document.querySelector('[role="status"]')?.textContent).toBe(
      "Position 1 von 2 in Angepinnt",
    );
    await expect.element(link("t")).toHaveFocus();
    // At their end the key does nothing.
    await press("ArrowUp");
    expect(pinned()).toEqual(["t", "a"]);
    expect(fixture.moved).not.toHaveBeenCalled();
    // Past the pinned "a", which stands before "b" for everyone else.
    link("b").focus();
    await press("ArrowUp");
    await expect
      .poll(() => fixture.moved.mock.calls)
      .toEqual([["b", { category: null, after: "u" }]]);
    expect(pinned()).toEqual(["t", "a"]);
  });

  it("move by dragging, inside their part only", async () => {
    pin("a", "b");
    await show(serverOf("t | X: a b c"));
    const at = (name: string, part: number) => {
      const { height } = link(name).getBoundingClientRect();
      return { x: 40, y: Math.round(height * part) };
    };
    const drag = (name: string, onto: string, part: number) =>
      userEvent.dragAndDrop(link(name), link(onto), {
        targetPosition: at(onto, part),
      });
    await drag("a", "b", 0.9);
    await expect.poll(shown).toBe("(Angepinnt) b a — t [X] c");
    await drag("a", "c", 0.5);
    await drag("c", "b", 0.5);
    expect(shown()).toBe("(Angepinnt) b a — t [X] c");
    expect(pinned()).toEqual(["b", "a"]);
    expect(fixture.moved).not.toHaveBeenCalled();
  });

  it("stay when their category is folded", async () => {
    pin("a");
    useCollapsedCategories.setState({ byUser: { me: { s1: ["X"] } } });
    await show(serverOf("t | X: a b"));
    expect(shown()).toBe("(Angepinnt) a — t [X]");
  });
});

it("Alt+↑/↓ follows the list: pinned first, without the hidden ones", async () => {
  changeListOptions("me", "s1", () => ({ hideMuted: true, pinned: ["b"] }));
  fixture.open = "b";
  const { path } = await show(serverOf("t u | X: a b"), [
    muted("channel", "t"),
  ]);
  await userEvent.keyboard("{Alt>}{ArrowDown}{/Alt}");
  await expect.poll(path).toBe("/s/s1/c/u");
});

describe("voice participants as avatars only", () => {
  const people = ["Ada", "Bob"];
  const server = {
    ...serverOf("Sofa*"),
    members: people.map(
      (name) => ({ user_id: name, name, avatar_url: null }) as Member,
    ),
  };
  const seat = () =>
    applyVoiceSig({
      op: "sig",
      t: "r",
      s: "s1",
      snap: people.map((u) => ({ u, c: "Sofa", v: false })),
    });
  const names = () =>
    [...document.querySelectorAll(".sidebar-participant-name")].map(
      (name) => name.textContent,
    );

  it("stand in one row, however few; their names in tooltips and read out", async () => {
    seat();
    await show(server);
    expect(names()).toEqual(people);
    await choose("Leute nur als Gesichter");
    const row = page.getByRole("button", { name: "2 Personen: Ada, Bob" });
    await expect.element(row).toBeVisible();
    expect(names()).toEqual([]);
    const faces = [...row.element().querySelectorAll(".gel-avatar")];
    expect(faces.map((face) => face.getAttribute("title"))).toEqual(people);
    // A click still opens the names.
    await row.click();
    await expect.poll(names).toEqual(people);
  });
});
