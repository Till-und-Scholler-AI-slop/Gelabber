// How long a voice channel's call runs, and its status line (GEL-162): in the
// channel list and in the call header, fed by the gateway's frames.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import "./room.css";
import type { Member, ServerDetail } from "../servers/types.ts";
import type { CallEntry } from "../ws/protocol.ts";

const sent = vi.hoisted(() => vi.fn());
vi.mock("../ws/client.ts", async (original) => ({
  ...(await original<typeof import("../ws/client.ts")>()),
  getGateway: () => ({ status: "open", send: sent }),
}));
vi.mock("../auth/store.ts", () => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "ada", name: "Ada", avatar_url: null } }),
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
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

import { ChannelList } from "../components/ChannelSidebar.tsx";
import { useSidebarRows } from "../components/voiceRows.ts";
import { CallLine, CallStatusDialog } from "./CallStatus.tsx";
import { applyVoiceSig, applyVoiceStatus, resetVoiceRoster } from "./roster.ts";

const created_at = "2026-09-13T00:00:00Z";
const server: ServerDetail = {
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
  owner_id: "bob",
  created_at,
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [
    {
      id: "sofa",
      server_id: "s1",
      category_id: null,
      name: "Sofa",
      kind: "voice",
      created_at,
      limited: false,
      role_ids: [],
      user_limit: null,
      audio_quality: "standard",
      topic: null,
      content_warning: null,
    },
  ],
  members: ["ada", "bob"].map(
    (user_id) => ({ user_id, name: user_id, avatar_url: null }) as Member,
  ),
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

/** The gateway's snapshot: `people` sit in "Sofa". */
function seated(people: string[], calls?: CallEntry[]) {
  applyVoiceSig({
    op: "sig",
    t: "r",
    s: "s1",
    snap: people.map((u) => ({ u, c: "sofa" })),
    calls,
  });
}
const minutesAgo = (minutes: number) => Date.now() - minutes * 60_000;

const noop = () => {};
function Screen() {
  const [editing, setEditing] = useState(false);
  return (
    <>
      <header>
        <CallLine
          server={server}
          channelId="sofa"
          onSetStatus={() => setEditing(true)}
        />
      </header>
      <CallStatusDialog
        serverId="s1"
        channelId="sofa"
        open={editing}
        onClose={() => setEditing(false)}
      />
      <div className="channel-sidebar" style={{ width: 240, height: 400 }}>
        <ChannelList
          server={server}
          rows={useSidebarRows(server)}
          activeChannelId={undefined}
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
      </div>
    </>
  );
}
const mount = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Screen />
    </QueryClientProvider>,
  );
const row = () => page.getByRole("link", { name: /Sofa/ });
const line = () => document.querySelector(".sidebar-call-status");
const pencil = () =>
  page.getByRole("button", { name: "Kanalstatus festlegen" });

beforeEach(() => {
  resetVoiceRoster();
  sent.mockClear();
});

describe("a call's duration", () => {
  it("counts in the header, and in the channel's row while it is pointed at", async () => {
    seated(["ada"], [{ c: "sofa", since: minutesAgo(62) }]);
    await mount();
    const timer = page.getByRole("timer");
    const time = () => timer.element().textContent;
    await expect.poll(time).toMatch(/^1:02:\d\d$/);
    const first = time();
    await expect.poll(time, { timeout: 5_000 }).not.toBe(first);
    const title = () => row().element().getAttribute("title") ?? "";
    // The pointer may rest on the row from an earlier test.
    await userEvent.hover(timer);
    await expect.poll(title).not.toContain("Anrufdauer");
    await userEvent.hover(row());
    await expect.poll(title).toMatch(/Anrufdauer 1:02:\d\d$/);
    await userEvent.hover(timer);
    await expect.poll(title).not.toContain("Anrufdauer");
  });

  it("is not shown when the server lost the start", async () => {
    seated(["ada"], [{ c: "sofa", status: "Raid" }]);
    await mount();
    await expect.element(page.getByText("Raid")).toBeVisible();
    expect(page.getByRole("timer").elements()).toEqual([]);
  });
});

describe("a channel's status", () => {
  it("stands between the channel and its people, shortened, and goes with the last of them", async () => {
    const long = "Wir spielen heute bis Mitternacht 🎮 ".repeat(2).trim();
    seated(["bob"], [{ c: "sofa", since: minutesAgo(1) }]);
    await mount();
    await expect
      .element(page.getByRole("button", { name: /^bob/ }))
      .toBeVisible();
    expect(line()).toBeNull();
    applyVoiceStatus({ op: "vst", s: "s1", c: "sofa", text: long });
    await expect.poll(() => line()?.getAttribute("title")).toBe(long);
    expect(line()!.scrollWidth).toBeGreaterThan(line()!.clientWidth);
    const top = (element: Element) => element.getBoundingClientRect().top;
    expect(top(line()!)).toBeGreaterThan(top(row().element()));
    expect(top(line()!)).toBeLessThan(
      top(page.getByRole("button", { name: /^bob/ }).element()),
    );
    applyVoiceSig({ op: "sig", t: "l", s: "s1", c: "sofa", u: "bob" });
    await expect.poll(line).toBeNull();
  });

  it("is set from the header by someone in the channel", async () => {
    seated(["ada"], [{ c: "sofa", since: minutesAgo(1) }]);
    await mount();
    await pencil().click();
    const field = page.getByRole("textbox", { name: "Kanalstatus" });
    const save = page.getByRole("button", { name: "Speichern" });
    // 101 characters, each an emoji.
    await field.fill("🎮".repeat(101));
    await expect
      .element(page.getByText("Höchstens 100 Zeichen."))
      .toBeVisible();
    await save.click();
    expect(sent).not.toHaveBeenCalled();
    await field.fill("  Raid 🎮 ");
    await save.click();
    expect(sent.mock.calls).toEqual([
      [{ op: "vst", s: "s1", c: "sofa", text: "Raid 🎮" }],
    ]);
    await expect.element(field).not.toBeInTheDocument();
  });

  it("is cleared from the row's menu", async () => {
    seated(["ada"], [{ c: "sofa", since: minutesAgo(1), status: "Raid" }]);
    await mount();
    await row().click({ button: "right" });
    await page.getByRole("menuitem", { name: "Kanalstatus entfernen" }).click();
    expect(sent.mock.calls).toEqual([[{ op: "vst", s: "s1", c: "sofa" }]]);
  });
});
