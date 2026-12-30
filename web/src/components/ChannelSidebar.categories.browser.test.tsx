// GEL-171: a category folds its channels, keeps those someone still looks
// for, and has a menu for every member.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import type { Badge } from "../messages/notifyLevel.ts";
import type { NotificationSetting } from "../messages/notificationSettings.ts";
import { useCollapsedCategories } from "../servers/collapsedCategories.ts";
import type { Channel } from "../servers/types.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";

const fixture = vi.hoisted(() => ({
  badges: {} as Record<string, Badge>,
  settings: [] as NotificationSetting[],
  markRead: vi.fn(() => Promise.resolve(() => Promise.resolve())),
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  ...(await import("./plainLink.testing.ts")),
}));
vi.mock("../messages/useBadge.ts", () => ({
  useBadge: ({ channelId }: { channelId?: string }) =>
    fixture.badges[channelId ?? ""] ?? { count: 0, dot: false },
  useBadges: () => new Map(Object.entries(fixture.badges)),
}));
vi.mock("../messages/readState.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/readState.ts")>()),
  useReadState: () => ({
    data: [{ channel_id: "termine", server_id: "s1", unread_count: 1 }],
  }),
  useMarkManyRead: () => fixture.markRead,
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useRawServer: () => ({ data: server }),
}));

import { settingsKey } from "../messages/notificationSettings.ts";
import { ChannelList } from "./ChannelSidebar.tsx";
import { useSidebarRows } from "./voiceRows.ts";
import { fakeChannel, fakeServerDetail } from "../servers/fixtures.testing.ts";
import { quietList } from "./channelList.testing.tsx";

const created_at = "2026-12-22T00:00:00Z";
const channel = (id: string, kind: Channel["kind"] = "text"): Channel =>
  fakeChannel(id, { category_id: "cat", kind, created_at });
const server = fakeServerDetail({
  id: "s1",
  name: "Spieleabend",
  owner_id: "u1",
  created_at,
  role: "member",
  permissions: [],
  categories: [
    {
      id: "cat",
      server_id: "s1",
      name: "Planung",
      created_at,
      limited: false,
      role_ids: [],
      send_limited: false,
      send_role_ids: [],
    },
  ],
  channels: [
    channel("notizen"),
    channel("termine"),
    channel("ideen"),
    channel("lounge", "voice"),
    channel("werkstatt", "voice"),
  ],
});

const onCategoryNotifications = vi.fn();
function Sidebar({ active }: { active?: string }) {
  return (
    <ChannelList
      server={server}
      rows={useSidebarRows(server, active)}
      activeChannelId={active}
      voiceChannelId={null}
      {...quietList}
      onCategoryNotifications={onCategoryNotifications}
    />
  );
}
function show(active?: string) {
  const client = new QueryClient();
  const nobody = { userId: "", generation: scopeGeneration() };
  client.setQueryData(settingsKey(nobody), fixture.settings);
  return render(
    <QueryClientProvider client={client}>
      <Sidebar active={active} />
    </QueryClientProvider>,
  );
}
const category = () =>
  page.getByRole("button", { name: "Planung", exact: true });
/** The channels in the list. */
const channels = () =>
  [...document.querySelectorAll(".channel-row-name")].map(
    (name) => name.textContent,
  );
const ALL = ["notizen", "termine", "ideen", "lounge", "werkstatt"];

beforeEach(() => {
  fixture.badges = {};
  fixture.settings = [];
  fixture.markRead.mockClear();
  onCategoryNotifications.mockClear();
  useVoice.setState({ ...IDLE_VOICE });
  useVoiceRoster.setState({ byServer: {}, live: {}, watches: {}, calls: {} });
  useCollapsedCategories.setState({ byUser: {} });
});

describe("folding a category", () => {
  it("toggles with a click, Enter and Space, and says so", async () => {
    await show();
    await expect.element(category()).toHaveAttribute("aria-expanded", "true");
    expect(channels()).toEqual(ALL);
    await category().click();
    await expect.element(category()).toHaveAttribute("aria-expanded", "false");
    expect(channels()).toEqual([]);
    await userEvent.keyboard("{Enter}");
    await expect.element(category()).toHaveAttribute("aria-expanded", "true");
    expect(channels()).toEqual(ALL);
    await userEvent.keyboard(" ");
    await expect.element(category()).toHaveAttribute("aria-expanded", "false");
  });

  it("keeps unread channels, the open one and voice channels with people", async () => {
    fixture.badges = {
      termine: { count: 0, dot: true },
      ideen: { count: 0, dot: false },
    };
    useVoiceRoster.setState({
      byServer: {
        s1: { u2: { channelId: "lounge", muted: false, deafened: false } },
      },
    });
    await show("notizen");
    await category().click();
    await expect.element(category()).toHaveAttribute("aria-expanded", "false");
    expect(channels()).toEqual(["notizen", "termine", "lounge"]);
  });

  it("keeps the voice channel of the own call", async () => {
    useVoice.setState({
      ...IDLE_VOICE,
      serverId: "s1",
      channelId: "werkstatt",
    });
    await show();
    await category().click();
    await expect.element(category()).toHaveAttribute("aria-expanded", "false");
    expect(channels()).toEqual(["werkstatt"]);
  });
});

describe("a category's menu", () => {
  const items = () =>
    page
      .getByRole("menuitem")
      .elements()
      .map((item) => item.textContent);

  it("opens for a member and marks the category read", async () => {
    await show();
    await category().click({ button: "right" });
    await expect
      .element(page.getByRole("menuitem", { name: "Als gelesen markieren" }))
      .toBeInTheDocument();
    expect(items()).toEqual(["Als gelesen markieren", "Benachrichtigungen"]);
    // The right click opened the menu and folded nothing.
    expect(channels()).toEqual(ALL);
    await page.getByRole("menuitem", { name: "Als gelesen markieren" }).click();
    expect(fixture.markRead).toHaveBeenCalledExactlyOnceWith({
      category: "cat",
    });
  });

  it("opens with the menu key and leads to the settings dialog", async () => {
    await show();
    category().element().focus();
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    await page.getByRole("menuitem", { name: "Benachrichtigungen" }).click();
    await page.getByRole("menuitem", { name: "Mehr", exact: true }).click();
    expect(onCategoryNotifications).toHaveBeenCalledExactlyOnceWith(
      server.categories[0],
    );
  });

  it("shows a muted category's bell", async () => {
    fixture.settings = [
      {
        scope: "category",
        id: "cat",
        level: null,
        muted: true,
        muted_until: null,
        voice: false,
        live: null,
        suppress_everyone: false,
      },
    ];
    await show();
    await expect
      .element(category())
      .toHaveAccessibleDescription(/Stumm, bis du es aufhebst/);
  });
});
