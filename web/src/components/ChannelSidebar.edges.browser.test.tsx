// The bars at the channel list's edges that point at unread channels out
// of view (GEL-213), with the app's stylesheet: the list sits in a column
// of fixed height, as in the sidebar, and scrolls inside it.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import type { Badge } from "../messages/notifyLevel.ts";
import { sidebarRows } from "../servers/rows.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({ badges: {} as Record<string, Badge> }));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  // A plain link with the row's attributes, without the router.
  Link: (props: Record<string, unknown>) => (
    <a
      href="#channel"
      {...Object.fromEntries(
        Object.entries(props).filter(
          ([name]) => name !== "to" && name !== "params",
        ),
      )}
    />
  ),
  useNavigate: () => () => Promise.resolve(),
}));
vi.mock("../messages/useBadge.ts", () => ({
  useBadge: ({ channelId }: { channelId?: string }) =>
    fixture.badges[channelId ?? ""] ?? { count: 0, dot: false },
  useBadges: () => new Map(Object.entries(fixture.badges)),
}));

import { ChannelList } from "./ChannelSidebar.tsx";

beforeEach(() => {
  fixture.badges = {};
});

const created_at = "2026-09-13T00:00:00Z";
const channel = (id: string): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind: "text",
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});
// 30 text channels, far more than the 300 px column holds.
const long: ServerDetail = {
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
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: Array.from({ length: 30 }, (_, index) => channel(`kanal-${index}`)),
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

const TAILWIND = `
  .relative { position: relative; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
`;

const bar = (edge: "above" | "below") =>
  document.querySelector<HTMLButtonElement>(`.sidebar-edge-bar.is-${edge}`);
const inView = (name: string) => {
  const row = [...document.querySelectorAll(".channel-row-name")].find(
    (element) => element.textContent === name,
  );
  const frame = document
    .querySelector(".sidebar-list-scroll")!
    .getBoundingClientRect();
  const box = row?.getBoundingClientRect();
  return Boolean(box && box.top >= frame.top && box.bottom <= frame.bottom);
};

async function renderLong() {
  const noop = () => {};
  await render(
    <QueryClientProvider client={new QueryClient()}>
      {/* The tests run without Tailwind: the two utilities the list uses. */}
      <style>{TAILWIND}</style>
      <aside className="channel-sidebar" style={{ height: 300 }}>
        <ChannelList
          server={long}
          rows={sidebarRows(long)}
          activeChannelId="kanal-0"
          voiceChannelId={null}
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
      </aside>
    </QueryClientProvider>,
  );
}

it("keeps the list inside the sidebar's height, scrolling", async () => {
  await renderLong();
  const scroller = document.querySelector(".sidebar-list-scroll")!;
  const sidebar = document.querySelector(".channel-sidebar")!;
  await expect
    .poll(() => scroller.scrollHeight)
    .toBeGreaterThan(scroller.clientHeight);
  expect(scroller.getBoundingClientRect().bottom).toBeLessThanOrEqual(
    sidebar.getBoundingClientRect().bottom,
  );
});

it("points at new mentions below, and a click scrolls to the nearest", async () => {
  fixture.badges = {
    "kanal-12": { count: 0, dot: true },
    "kanal-20": { count: 3, dot: true },
    "kanal-25": { count: 1, dot: false },
  };
  await renderLong();
  await expect.poll(() => bar("below")?.textContent).toBe("Neue Erwähnungen");
  expect(bar("above")).toBeNull();
  expect(inView("kanal-20")).toBe(false);

  await userEvent.click(bar("below")!);
  await expect.poll(() => inView("kanal-20")).toBe(true);
  // kanal-12 went out of view above, unread without a mention.
  await expect.poll(() => bar("above")?.textContent).toBe("Neue Nachrichten");
  expect(bar("below")?.textContent).toBe("Neue Erwähnungen");
});
