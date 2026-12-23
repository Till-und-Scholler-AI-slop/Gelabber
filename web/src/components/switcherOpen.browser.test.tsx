// GEL-196: "Springen zu …" in the header of the channel list and of the
// direct messages opens the quick switcher, also from the phone's drawer.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import type { ReactNode } from "react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../friends/queries.ts", () => ({
  usePendingRequests: () => ({ friends: 0, messages: 0 }),
}));
vi.mock("../operatorMessages/OperatorConversation.tsx", () => ({
  OperatorConversationEntry: () => null,
}));

import "../index.css";
import { useSession } from "../auth/store.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ChannelSidebar } from "./ChannelSidebar.tsx";
import { DmSidebar } from "./DmSidebar.tsx";
import { drawerOver, openedState } from "./navigationDrawer.ts";
import { closeSwitcher, useSwitcherOpen } from "./switcherOpen.ts";

// May nothing: the button does not depend on a right.
const SERVER: ServerDetail = {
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
  name: "Wohnzimmer",
  owner_id: "jonas",
  created_at: "2026-12-01T00:00:00Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.com" } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(() =>
      Promise.resolve(
        new Response("[]", { headers: { "Content-Type": "application/json" } }),
      ),
    ),
  );
});
afterEach(() => {
  closeSwitcher();
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

async function mount(sidebar: ReactNode) {
  const history = createMemoryHistory({ initialEntries: ["/"] });
  const router = createRouter({
    routeTree: createRootRoute({ component: () => sidebar }),
    history,
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return history;
}

describe.each([
  [
    "channel list",
    () => <ChannelSidebar server={SERVER} activeChannelId={undefined} />,
  ],
  ["direct messages", () => <DmSidebar dms={[]} activeChannelId={undefined} />],
])("the header of the %s", (_, sidebar) => {
  it("opens the quick switcher", async () => {
    await mount(sidebar());
    await page.getByRole("button", { name: "Springen zu …" }).click();
    expect(useSwitcherOpen.getState().open).toBe(true);
  });

  it("closes the phone's drawer before it", async () => {
    const history = await mount(sidebar());
    const button = page.getByRole("button", { name: "Springen zu …" });
    await expect.element(button).toBeVisible();
    history.push("/", openedState(history.location.state, "/"));
    // Whether the drawer was still open as the switcher opened.
    const drawer: boolean[] = [];
    const stop = useSwitcherOpen.subscribe(() =>
      drawer.push(drawerOver(history.location.state) !== undefined),
    );
    await button.click();
    await expect.poll(() => drawer).toEqual([false]);
    stop();
    expect(useSwitcherOpen.getState().open).toBe(true);
  });
});

it("keeps both header buttons inside the narrowest DM sidebar", async () => {
  const root = document.documentElement.style;
  root.setProperty("--lr-sidebar-width", "200px");
  onTestFinished(() => void root.removeProperty("--lr-sidebar-width"));
  await mount(<DmSidebar dms={[]} activeChannelId={undefined} />);
  const heading = page.getByRole("link", { name: "Direktnachrichten" });
  await expect.element(heading).toBeVisible();
  const box = (element: Element) => element.getBoundingClientRect();
  const column = box(document.querySelector("aside")!);
  expect(column.width).toBeCloseTo(200, 0);
  const search = box(
    page.getByRole("button", { name: "Springen zu …" }).element(),
  );
  const add = box(
    document.querySelector(".dm-sidebar-heading > button:last-child")!,
  );
  expect(box(heading.element()).right).toBeLessThanOrEqual(search.left);
  expect(search.right).toBeLessThanOrEqual(add.left);
  expect(add.right).toBeLessThanOrEqual(column.right);
});
