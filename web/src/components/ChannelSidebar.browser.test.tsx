import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { Badge, NotifyLevel } from "../messages/notifyLevel.ts";
import { sidebarRows } from "../servers/rows.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  badges: {} as Record<string, Badge>,
  drafts: [] as string[],
  speaking: [] as string[],
  /** Muted conversations, with the end of their mute. */
  mutes: {} as Record<string, string | null>,
  levels: {} as Record<string, NotifyLevel>,
}));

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
vi.mock("../voice/speaking.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../voice/speaking.ts")>()),
  useSpeaking: (_server: string, _channel: string, userId: string) =>
    fixture.speaking.includes(userId),
}));
vi.mock("../messages/notificationSettings.ts", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("../messages/notificationSettings.ts")
  >()),
  useChannelMute: (channelId: string) =>
    channelId in fixture.mutes
      ? { muted_until: fixture.mutes[channelId] ?? null }
      : null,
  useOwnLevel: (channelId: string) => fixture.levels[channelId] ?? null,
}));
vi.mock("../messages/drafts.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/drafts.ts")>()),
  useHasDraft: (_userId: string | null, channelId: string) =>
    fixture.drafts.includes(channelId),
}));

import {
  ChannelList,
  ChannelRow,
  ParticipantRowView,
} from "./ChannelSidebar.tsx";

beforeEach(() => {
  fixture.badges = {};
  fixture.drafts = [];
  fixture.speaking = [];
  fixture.mutes = {};
  fixture.levels = {};
});

const created_at = "2026-09-13T00:00:00Z";
const channel = (
  id: string,
  category_id: string | null,
  kind: Channel["kind"] = "text",
): Channel => ({
  id,
  server_id: "s1",
  category_id,
  name: id,
  kind,
  created_at,
  limited: false,
  role_ids: [],
});
const server: ServerDetail = {
  id: "s1",
  name: "Spieleabend",
  owner_id: "u1",
  created_at,
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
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
  // In the list: allgemein, "Sprachkanäle", wohnzimmer, "Planung", termine.
  channels: [
    channel("allgemein", null),
    channel("wohnzimmer", null, "voice"),
    channel("termine", "cat"),
  ],
  members: [],
  roles: [],
};

const wrap = (node: ReactNode) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      {node}
    </QueryClientProvider>,
  );

async function renderList() {
  const noop = () => {};
  const screen = await wrap(
    <>
      <button type="button">davor</button>
      <ChannelList
        server={server}
        rows={sidebarRows(server)}
        activeChannelId="wohnzimmer"
        voiceChannelId={null}
        liveChannels={{}}
        manageChannels={false}
        onEditChannel={noop}
        onCreateChannel={noop}
        onEditCategory={noop}
        onOpenProfile={noop}
        onChannelNotifications={noop}
      />
    </>,
  );
  await userEvent.click(screen.getByRole("button", { name: "davor" }));
  return (name: string) =>
    screen.getByRole("link", { name: new RegExp(`^${name}`) }).element();
}

describe("channel list keyboard", () => {
  it("is one Tab stop, on the open channel, and ↑ ↓ move between channels", async () => {
    const link = await renderList();
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement).toBe(link("wohnzimmer"));

    // The heading "Sprachkanäle" is passed over; the first row keeps focus.
    await userEvent.keyboard("{ArrowUp}");
    expect(document.activeElement).toBe(link("allgemein"));
    await userEvent.keyboard("{ArrowUp}");
    expect(document.activeElement).toBe(link("allgemein"));
    // One row per key, past "Planung"; the last row keeps focus.
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(link("wohnzimmer"));
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(link("termine"));
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(link("termine"));
  });

  it("returns Tab to the row left last", async () => {
    const link = await renderList();
    await userEvent.keyboard("{Tab}{ArrowUp}");
    expect(document.activeElement).toBe(link("allgemein"));
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(link("wohnzimmer"));
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(link("termine"));
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    expect(document.activeElement).not.toBe(link("termine"));
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement).toBe(link("termine"));
  });

  it("leaves ↓ with a modifier to the shell", async () => {
    const link = await renderList();
    await userEvent.keyboard("{Tab}{Alt>}{ArrowDown}{/Alt}");
    expect(document.activeElement).toBe(link("wohnzimmer"));
  });
});

describe("channel list, as read out", () => {
  it("marks categories and the voice group up as headings", async () => {
    await renderList();
    for (const name of ["Sprachkanäle", "Planung"])
      await expect
        .element(page.getByRole("heading", { level: 3, name }))
        .toBeInTheDocument();
  });
});

describe("unread channels outside the visible part of the list (GEL-213)", () => {
  // 30 text channels, 36 px each, in a list 180 px high.
  const long: ServerDetail = {
    ...server,
    categories: [],
    channels: Array.from({ length: 30 }, (_, index) =>
      channel(`kanal-${index}`, null),
    ),
  };
  const LAYOUT = `
    .sidebar-list-frame { position: relative; display: flex; flex-direction: column; height: 180px; }
    .sidebar-list-scroll { flex: 1; min-height: 0; overflow-y: auto; }
    .sidebar-virtual-row { position: absolute; inset-inline: 0; }
    .sidebar-edge-bar { position: absolute; inset-inline: 0; height: 26px; }
    .sidebar-edge-bar.is-above { top: 0; }
    .sidebar-edge-bar.is-below { bottom: 0; }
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
    await wrap(
      <>
        <style>{LAYOUT}</style>
        <ChannelList
          server={long}
          rows={sidebarRows(long)}
          activeChannelId="kanal-0"
          voiceChannelId={null}
          liveChannels={{}}
          manageChannels={false}
          onEditChannel={noop}
          onCreateChannel={noop}
          onEditCategory={noop}
          onOpenProfile={noop}
          onChannelNotifications={noop}
        />
      </>,
    );
  }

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
});

describe("empty channel list", () => {
  // A member who may see channels (GEL-103), of which there are none.
  const empty: ServerDetail = {
    ...server,
    permissions: ["view_channels"],
    member_permissions: ["view_channels"],
    categories: [],
    channels: [],
  };

  async function renderEmpty(manageChannels: boolean) {
    const noop = () => {};
    const onCreateChannel = vi.fn();
    const screen = await wrap(
      <ChannelList
        server={empty}
        rows={sidebarRows(empty)}
        activeChannelId={undefined}
        voiceChannelId={null}
        liveChannels={{}}
        manageChannels={manageChannels}
        onEditChannel={noop}
        onCreateChannel={onCreateChannel}
        onEditCategory={noop}
        onOpenProfile={noop}
        onChannelNotifications={noop}
      />,
    );
    return { screen, onCreateChannel };
  }

  it("offers who may manage channels to create the first one", async () => {
    const { screen, onCreateChannel } = await renderEmpty(true);
    await expect
      .element(screen.getByText("Noch keine Kanäle."))
      .toBeInTheDocument();
    await screen.getByRole("button", { name: "Kanal erstellen" }).click();
    // Outside any category.
    expect(onCreateChannel).toHaveBeenCalledExactlyOnceWith(null);
  });

  it("tells a member there is nothing for them, without the button", async () => {
    const { screen } = await renderEmpty(false);
    await expect
      .element(screen.getByText("Für dich gibt es hier noch keine Kanäle."))
      .toBeInTheDocument();
    expect(screen.getByRole("button").query()).toBeNull();
  });
});

function renderRow(
  overrides: Partial<Channel> = {},
  { live = [] as string[], manage = true } = {},
) {
  const noop = () => {};
  return wrap(
    <ChannelRow
      channel={{ ...channel("termine", "cat"), ...overrides }}
      active={false}
      inVoice={false}
      live={live}
      manage={manage}
      coarse={false}
      stop
      hintId={undefined}
      onEdit={noop}
      onMenu={noop}
    />,
  );
}

describe("channel row, as read out", () => {
  it("names a draft in the link", async () => {
    fixture.drafts = ["termine"];
    const screen = await renderRow();
    await expect
      .element(screen.getByRole("link"))
      .toHaveAccessibleName(/^termine.*Entwurf$/);
  });

  it("names who is live in a voice channel in the link", async () => {
    const screen = await renderRow(
      { kind: "voice" },
      { live: ["Mia", "Lena"] },
    );
    await expect
      .element(screen.getByRole("link"))
      .toHaveAccessibleName(/^termine.*Mia und Lena sind live$/);
  });

  it("shows a lock on a channel limited to roles, before the actions", async () => {
    for (const kind of ["text", "voice"] as const) {
      const screen = await renderRow({
        kind,
        limited: true,
        role_ids: ["r-mod"],
      });
      const lock = screen
        .getByRole("link")
        .getByRole("img", { name: "Nur für bestimmte Rollen" });
      await expect.element(lock).toBeInTheDocument();
      // The hover actions follow the link and lie over the lock.
      const actions = screen.getByRole("button", { name: /^Aktionen für / });
      expect(
        lock.element().compareDocumentPosition(actions.element()) &
          Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeTruthy();
      await screen.unmount();
    }
    const plain = await renderRow();
    await expect
      .element(plain.getByRole("img", { name: "Nur für bestimmte Rollen" }))
      .not.toBeInTheDocument();
  });

  // Design review F25 (GEL-512): at most two marks after the name, so a
  // long one keeps its room; the others are still read out.
  it("shows two marks after the name at most and reads out the rest", async () => {
    fixture.badges = { termine: { count: 1, dot: false } };
    fixture.drafts = ["termine"];
    const screen = await renderRow(
      { kind: "voice", limited: true, role_ids: ["r-mod"] },
      { live: ["Mia"] },
    );
    const row = screen.getByRole("link").element();
    expect(row.querySelector(".channel-row-live")).not.toBeNull();
    expect(row.querySelector(".channel-row-draft")).toBeNull();
    expect(row.querySelector(".channel-row-lock")).toBeNull();
    const lock = screen
      .getByRole("link")
      .getByRole("img", { name: "Nur für bestimmte Rollen" });
    await expect.element(lock).toBeInTheDocument();
    // Hidden but read out.
    expect(lock.element().classList.contains("sr-only")).toBe(true);
    await expect
      .element(screen.getByRole("link"))
      .toHaveAccessibleName(/Entwurf/);
  });
});

// GEL-195: why a row stays quiet, in sight beside its name.
describe("channel row's crossed bell", () => {
  const tooltip = () => document.querySelector(".ui-tooltip")?.textContent;
  const bell = () => document.querySelector(".row-bell");

  it("says until when a muted channel is muted, on hover and to a screen reader", async () => {
    fixture.mutes = { termine: null };
    const screen = await renderRow();
    await expect
      .element(screen.getByRole("link"))
      .toHaveAccessibleDescription("Stumm, bis du es aufhebst");
    await userEvent.hover(bell()!);
    await expect.poll(tooltip).toBe("Stumm, bis du es aufhebst");
  });

  it("marks a channel's own level Nichts, shown on the row's keyboard focus", async () => {
    fixture.levels = { termine: "none" };
    const screen = await renderRow({}, { manage: false });
    await expect
      .element(screen.getByRole("link"))
      .toHaveAccessibleDescription("Benachrichtigungen: Nichts");
    await userEvent.keyboard("{Tab}");
    await expect.element(screen.getByRole("link")).toHaveFocus();
    await expect.poll(tooltip).toBe("Benachrichtigungen: Nichts");
  });

  it("lets the mute win over Nichts, and leaves other rows without a bell", async () => {
    fixture.mutes = { termine: null };
    fixture.levels = { termine: "none" };
    const muted = await renderRow();
    await expect
      .element(muted.getByRole("link"))
      .toHaveAccessibleDescription("Stumm, bis du es aufhebst");
    await muted.unmount();
    fixture.mutes = {};
    fixture.levels = { termine: "mentions" };
    await renderRow();
    expect(bell()).toBeNull();
  });
});

const participant = {
  kind: "participant" as const,
  key: "p-u-bob",
  member: { user_id: "u-bob", name: "Bob", avatar_url: null },
  flags: { channelId: "voice", muted: true, deafened: false },
  live: false,
};

function renderParticipant(flags: Partial<typeof participant.flags> = {}) {
  return wrap(
    <ParticipantRowView
      row={{ ...participant, flags: { ...participant.flags, ...flags } }}
      serverId="srv"
      onOpenProfile={() => {}}
    />,
  );
}

// The row is a button so a tap, the keyboard and iOS (no contextmenu on
// long-press) all open the profile with its volume controls.
describe("sidebar voice participant, as read out", () => {
  it("is a button that says what it opens and keeps the voice state", async () => {
    const screen = await renderParticipant();
    const button = screen.getByRole("button", { name: /^Bob.*stumm$/ });
    await expect
      .element(button)
      .toHaveAccessibleDescription("Profil und Lautstärke");
  });

  it("says speaking in words, not by the ring alone", async () => {
    fixture.speaking = ["u-bob"];
    const screen = await renderParticipant({ muted: false });
    await expect
      .element(screen.getByRole("button"))
      .toHaveAccessibleName(/^Bob.*spricht$/);
  });

  it("says nobody speaks who is muted or deafened", async () => {
    fixture.speaking = ["u-bob"];
    for (const flags of [{ muted: true }, { muted: false, deafened: true }]) {
      const screen = await renderParticipant(flags);
      await expect
        .element(screen.getByRole("button"))
        .not.toHaveAccessibleName(/spricht/);
      await screen.unmount();
    }
  });
});
