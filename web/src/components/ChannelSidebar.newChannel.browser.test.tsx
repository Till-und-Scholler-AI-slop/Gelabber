// GEL-178: "Duplizieren" in a channel's menu, and where the app goes
// once a channel is there: a text channel opens, a voice channel is shown in
// the list, focused, without a call.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, onTestFinished, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { useSession } from "../auth/store.ts";
import {
  toggleCategory,
  useCollapsedCategories,
} from "../servers/collapsedCategories.ts";
import { useServer } from "../servers/queries.ts";
import type {
  Channel,
  CreateChannelInput,
  ServerDetail,
} from "../servers/types.ts";
import { useVoice } from "../voice/session.ts";
import { ChannelSidebar } from "./ChannelSidebar.tsx";
import { useNavigationDrawer } from "./navigationDrawer.ts";
import { WorkspaceDrawer } from "./WorkspaceNavigation.tsx";
import { fakeChannel, fakeServerDetail } from "../servers/fixtures.testing.ts";

const created_at = "2026-12-01T00:00:00Z";
const channel = (id: string, over: Partial<Channel> = {}): Channel =>
  fakeChannel(id, {
    member_ids: [],
    send_limited: false,
    send_role_ids: [],
    ...over,
  });
const lounge = channel("lounge", {
  name: "Lounge",
  kind: "voice",
  category_id: "cat",
  user_limit: 5,
  audio_quality: "high",
});
// More text channels than the list has room for, over the voice channels.
const many = Array.from({ length: 40 }, (_, n) => channel(`text-${n}`));

let detail: ServerDetail;
let requests: { call: string; body: unknown }[];

beforeEach(async () => {
  await page.viewport(1280, 700);
  // The list's own utility class, which no build makes for the tests: its
  // rows lie in it.
  const relative = document.createElement("style");
  relative.textContent = ".relative { position: relative; }";
  document.head.append(relative);
  onTestFinished(() => relative.remove());
  requests = [];
  detail = fakeServerDetail({
    id: "s1",
    name: "Wohnzimmer",
    owner_id: "lena",
    role: "owner",
    permissions: ["manage_channels", "join_voice"],
    categories: [
      {
        id: "cat",
        server_id: "s1",
        name: "Runden",
        created_at,
        limited: false,
        role_ids: [],
        send_limited: false,
        send_role_ids: [],
      },
    ],
    channels: [channel("plan"), ...many, lounge],
  });
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.com" } as never,
  });
  useCollapsedCategories.setState({ byUser: {} });
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string, init?: RequestInit) => {
      const path = new URL(url, "http://test").pathname;
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(init.body as string) : undefined;
      if (method !== "GET") requests.push({ call: `${method} ${path}`, body });
      return Promise.resolve(Response.json(answer(method, path, body)));
    }),
  );
});
afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

function answer(method: string, path: string, body: unknown): unknown {
  if (method === "POST" && path === "/api/servers/s1/channels") {
    const { name, kind, category_id } = body as CreateChannelInput;
    const made = channel("neu", {
      name,
      kind,
      category_id: category_id || null,
    });
    detail = { ...detail, channels: [...detail.channels, made] };
    return made;
  }
  if (method === "PATCH" && path === "/api/channels/neu") {
    const made = {
      ...detail.channels.find((ch) => ch.id === "neu")!,
      ...(body as Partial<Channel>),
    };
    detail = {
      ...detail,
      channels: detail.channels.map((ch) => (ch.id === "neu" ? made : ch)),
    };
    return made;
  }
  return path === "/api/servers/s1" ? detail : [];
}

function Sidebar() {
  const { data: server } = useServer("s1");
  const drawer = useNavigationDrawer();
  return (
    <WorkspaceDrawer
      id="navigation"
      title="Navigation"
      breakpoint={800}
      className="workspace-navigation"
      open={drawer.open}
      onClose={() => void drawer.hide()}
    >
      {server ? (
        <ChannelSidebar server={server} activeChannelId={undefined} />
      ) : null}
    </WorkspaceDrawer>
  );
}

async function mount(client = new QueryClient()) {
  const root = createRootRoute({
    component: () => (
      <div className="workspace" style={{ height: "100vh" }}>
        <Sidebar />
        <Outlet />
      </div>
    ),
  });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({ getParentRoute: () => root, path: "/s/$serverId" }),
      createRoute({
        getParentRoute: () => root,
        path: "/s/$serverId/c/$channelId",
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/s/s1"] }),
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

/** A row by its channel's name, which a voice channel's seats follow. */
const row = (name: string) =>
  page.getByRole("link", { name: new RegExp(`^${name}(?! 2)`) });
const dialog = page.getByRole("dialog", { name: "Kanal erstellen" });

async function duplicate(name: string) {
  await row(name).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Kanal verwalten" }).click();
  await page.getByRole("menuitem", { name: "Duplizieren" }).click();
  await expect.element(dialog).toBeVisible();
}

it("opens the copy of a text channel", async () => {
  const router = await mount();
  await duplicate("plan");
  await expect.element(dialog.getByLabelText("Name")).toHaveValue("plan-2");
  await dialog.getByRole("button", { name: "Erstellen" }).click();
  await vi.waitFor(() =>
    expect(router.state.location.pathname).toBe("/s/s1/c/neu"),
  );
});

it("shows the copy of a voice channel in the list, its category open", async () => {
  const router = await mount();
  const lastRow = () => {
    const list = document.querySelector(".sidebar-list-scroll")!;
    list.scrollTop = list.scrollHeight;
  };
  await expect.element(row("plan")).toBeVisible();
  lastRow();
  await duplicate("Lounge");
  // Folded and scrolled away by the time the server answers.
  toggleCategory("lena", "s1", "cat", detail.categories);
  document.querySelector(".sidebar-list-scroll")!.scrollTop = 0;
  await dialog.getByRole("button", { name: "Erstellen" }).click();

  await expect.element(row("Lounge 2")).toHaveFocus();
  await expect.element(row("Lounge 2")).toBeInViewport();
  const highlighted = () =>
    row("Lounge 2").element().closest(".channel-row")!.className;
  expect(highlighted()).toContain("is-shown");
  expect(router.state.location.pathname).toBe("/s/s1");
  expect(useVoice.getState().channelId).toBeNull();
  expect(requests).toEqual([
    {
      call: "POST /api/servers/s1/channels",
      body: {
        name: "Lounge 2",
        kind: "voice",
        category_id: "cat",
        limited: false,
        role_ids: [],
        member_ids: [],
        send_limited: false,
        send_role_ids: [],
      },
    },
    {
      call: "PATCH /api/channels/neu",
      body: { user_limit: 5, audio_quality: "high" },
    },
  ]);
  // The highlight goes with the focus.
  await userEvent.keyboard("{ArrowUp}");
  await expect.poll(highlighted).not.toContain("is-shown");
});

it("opens the drawer for a new voice channel on a phone", async () => {
  await page.viewport(390, 700);
  detail = { ...detail, channels: [channel("plan"), lounge] };
  const router = await mount();
  const { href, state } = router.history.location;
  router.history.push(href, { ...state, navigationDrawer: href });
  await duplicate("Lounge");
  await expect.element(row("Lounge")).not.toBeInTheDocument();
  await dialog.getByRole("button", { name: "Erstellen" }).click();
  await expect.element(row("Lounge 2")).toHaveFocus();
  await expect.element(row("Lounge 2")).toBeInViewport();
});

it("offers duplicating to who manages channels only", async () => {
  detail = { ...detail, role: "member", permissions: ["view_channels"] };
  await mount();
  await row("plan").click({ button: "right" });
  await expect
    .element(page.getByRole("menuitem", { name: "Link kopieren" }))
    .toBeVisible();
  expect(
    page.getByRole("menuitem", { name: "Kanal verwalten" }).query(),
  ).toBeNull();
});

it("opens the dialog once all members are there, whose access it may save (GEL-1013)", async () => {
  detail = { ...detail, members_left_out: true };
  const client = new QueryClient();
  await mount(client);
  await row("plan").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Kanal verwalten" }).click();
  await page.getByRole("menuitem", { name: "Duplizieren" }).click();
  await expect.element(page.getByRole("menuitem")).not.toBeInTheDocument();
  expect(dialog.query()).toBeNull();
  delete detail.members_left_out;
  detail = { ...detail };
  await client.invalidateQueries();
  await expect.element(dialog).toBeVisible();
});
