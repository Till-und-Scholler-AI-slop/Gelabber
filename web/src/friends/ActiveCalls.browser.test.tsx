import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps, ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const navigate = vi.hoisted(() => vi.fn(() => Promise.resolve()));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => navigate,
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));
const joinVoice = vi.hoisted(() => vi.fn());
vi.mock("../voice/session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../voice/session.ts")>()),
  joinVoice,
}));
const api = vi.hoisted(() => ({
  listServers: vi.fn(),
  getServer: vi.fn(),
  listFriends: vi.fn(),
  listBlocks: vi.fn(),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  listServers: api.listServers,
  getServer: api.getServer,
}));
vi.mock("./api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api.ts")>()),
  listFriends: api.listFriends,
}));
vi.mock("../blocks/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/api.ts")>()),
  listBlocks: api.listBlocks,
}));
/** Whose friend row was drawn; only those hold a `PresenceAvatar` here. */
const drawn = vi.hoisted(() => [] as string[]);
vi.mock("../components/PresenceAvatar.tsx", async (importOriginal) => {
  const { PresenceAvatar } =
    await importOriginal<typeof import("../components/PresenceAvatar.tsx")>();
  return {
    PresenceAvatar: (props: ComponentProps<typeof PresenceAvatar>) => {
      drawn.push(props.name);
      return <PresenceAvatar {...props} />;
    },
  };
});

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import "../index.css";
import { queryClient, setQueryScope } from "../queryClient.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Permission } from "../servers/types.ts";
import { useVoiceRoster, type VoiceFlags } from "../voice/roster.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { FriendsPage } from "./FriendsPage.tsx";

const PEOPLE = ["Lena", "Jonas", "Mira", "Ada", "Bo", "Cy", "Dee"];
const id = (name: string) => name.toLowerCase();
type Fixture = {
  name: string;
  rooms: string[];
  permissions?: Permission[];
  blocked?: boolean;
};
let servers: Record<string, Fixture>;
const row = (serverId: string) => {
  const { name, permissions = ["join_voice"], blocked } = servers[serverId]!;
  return {
    id: serverId,
    name,
    role: "member",
    permissions,
    member_permissions: [],
    blocked: blocked ?? false,
  };
};
const detail = (serverId: string) => ({
  ...row(serverId),
  categories: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
  members: PEOPLE.map((name) => ({
    user_id: id(name),
    name,
    username: id(name),
    avatar_url: null,
    joined_at: "2026-09-13T00:00:00Z",
    deactivated: false,
    bot: false,
    role: "member",
    role_ids: [],
  })),
  channels: servers[serverId]!.rooms.map((name) => ({
    id: id(name),
    name,
    kind: "voice",
  })),
});

/** server → channel → who sits there, a name with "*" live. */
function roster(calls: Record<string, Record<string, string[]>>) {
  const byServer: Record<string, Record<string, VoiceFlags>> = {};
  const live: Record<string, Record<string, Record<string, { s: true }>>> = {};
  for (const [serverId, rooms] of Object.entries(calls)) {
    byServer[serverId] = {};
    live[serverId] = {};
    for (const [channel, people] of Object.entries(rooms))
      for (const person of people) {
        const userId = id(person.replace("*", ""));
        byServer[serverId][userId] = {
          channelId: id(channel),
          muted: false,
          deafened: false,
        };
        if (person.endsWith("*"))
          live[serverId][id(channel)] = {
            ...live[serverId][id(channel)],
            [userId]: { s: true },
          };
      }
  }
  useVoiceRoster.setState({ byServer, live });
}

const friend = (name: string) => ({
  user: { id: id(name), name, username: id(name), avatar_url: null },
  since: "2026-09-13T00:00:00Z",
  status: "o",
});

let client: QueryClient;
const wrap = (node: ReactNode) =>
  render(<QueryClientProvider client={client}>{node}</QueryClientProvider>);

const section = () => page.getByRole("region", { name: "Gerade aktiv" });
/** Each row's channel and its button's word. */
const rows = () =>
  [...document.querySelectorAll<HTMLElement>(".active-call")].map((item) => [
    item.querySelector(".active-call__channel > span")!.textContent,
    item.querySelector("button")!.textContent,
  ]);
const opened = (serverId: string, channelId: string) =>
  expect(navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/s/$serverId/c/$channelId",
    params: { serverId, channelId },
  });

beforeEach(() => {
  servers = {
    s1: { name: "Wohnzimmer", rooms: ["Lounge", "Garten"] },
    s2: { name: "Spieleabend", rooms: ["Kino"] },
  };
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  // A join looks in the app's own cache for what stands before the call.
  setQueryScope("lena", scopeGeneration());
  for (const serverId of Object.keys(servers))
    queryClient.setQueryData(
      serverKeys.detail("lena", scopeGeneration(), serverId),
      detail(serverId),
    );
  api.listServers.mockImplementation(async () => Object.keys(servers).map(row));
  api.getServer.mockImplementation(async (serverId: string) =>
    detail(serverId),
  );
  api.listFriends.mockResolvedValue({
    friends: [friend("Mira")],
    incoming: [],
    outgoing: [],
  });
  api.listBlocks.mockResolvedValue([]);
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena" } as never,
  });
});
afterEach(() => {
  vi.clearAllMocks();
  queryClient.clear();
  setQueryScope(null, scopeGeneration());
  useSession.setState({ status: "unknown", user: null });
  useVoice.setState({ ...IDLE_VOICE });
  useVoiceRoster.setState({ byServer: {}, live: {} });
});

describe("Gerade aktiv on the friends page (GEL-241)", () => {
  it("lists the calls of every server, and is gone without one", async () => {
    await wrap(<FriendsPage tab="all" />);
    await expect
      .element(page.getByText("@mira", { exact: false }))
      .toBeVisible();
    expect(section().query()).toBeNull();

    roster({ s1: { Lounge: ["Jonas", "Ada"] }, s2: { Kino: ["Bo*"] } });
    await expect.element(section()).toBeVisible();
    await expect.poll(rows).toEqual([
      ["Kino", "Zuschauen"],
      ["Lounge", "Beitreten"],
    ]);
    await expect
      .element(section().getByText("Spieleabend · 1 Person"))
      .toBeVisible();
    await expect
      .element(section().getByText("Wohnzimmer · 2 Personen"))
      .toBeVisible();

    roster({ s1: {}, s2: {} });
    await expect.poll(() => section().query()).toBeNull();
  });

  it("stands on Online too, not on Ausstehend (GEL-285)", async () => {
    roster({ s1: { Lounge: ["Jonas"] } });
    const shown = await wrap(<FriendsPage tab="online" />);
    await expect.element(section()).toBeVisible();
    await shown.rerender(
      <QueryClientProvider client={client}>
        <FriendsPage tab="pending" />
      </QueryClientProvider>,
    );
    await expect.poll(() => section().query()).toBeNull();
  });

  it("joins from Beitreten and watches muted from Zuschauen", async () => {
    roster({ s1: { Lounge: ["Jonas"] }, s2: { Kino: ["Bo*", "Cy*"] } });
    await wrap(<FriendsPage tab="all" />);
    await userEvent.click(page.getByRole("button", { name: "Beitreten" }));
    opened("s1", "lounge");
    expect(joinVoice).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ serverId: "s1", channelId: "lounge" }),
    );
    navigate.mockClear();
    joinVoice.mockClear();
    await userEvent.click(page.getByRole("button", { name: "Zuschauen" }));
    opened("s2", "kino");
    expect(joinVoice).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({
        serverId: "s2",
        channelId: "kino",
        watch: ["bo", "cy"],
        muted: true,
      }),
    );
  });

  it("only opens the own call, and a channel one may not join", async () => {
    servers.s2!.permissions = [];
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      serverId: "s1",
      channelId: "lounge",
    });
    roster({ s1: { Lounge: ["Lena", "Jonas*"] }, s2: { Kino: ["Bo"] } });
    await wrap(<FriendsPage tab="all" />);
    await expect.poll(rows).toEqual([
      ["Lounge", "Zum Anruf"],
      ["Kino", "Öffnen"],
    ]);
    await userEvent.click(page.getByRole("button", { name: "Öffnen" }));
    opened("s2", "kino");
    expect(joinVoice).not.toHaveBeenCalled();
  });

  it("leaves out a server the operator blocked", async () => {
    servers.s2!.blocked = true;
    roster({ s1: { Lounge: ["Jonas"] }, s2: { Kino: ["Bo"] } });
    await wrap(<FriendsPage tab="all" />);
    await expect.poll(rows).toEqual([["Lounge", "Beitreten"]]);
    expect(api.getServer.mock.calls.map(([server]) => server)).toEqual(["s1"]);
  });

  it("does not name blocked people, but counts them", async () => {
    api.listBlocks.mockResolvedValue([{ id: "jonas", name: "Jonas" }]);
    roster({ s1: { Lounge: ["Jonas", "Ada"] } });
    await wrap(<FriendsPage tab="all" />);
    await expect
      .poll(() =>
        [...document.querySelectorAll(".active-call__people li")].map(
          (person) => person.getAttribute("title"),
        ),
      )
      .toEqual(["Ada"]);
    await expect
      .element(section().getByText("Wohnzimmer · 2 Personen"))
      .toBeVisible();
  });

  it("shows five calls, and the others with Alle anzeigen", async () => {
    const rooms = ["A", "B", "C", "D", "E", "F"];
    servers.s1!.rooms = rooms;
    roster({
      s1: Object.fromEntries(
        rooms.map((room, index) => [room, [PEOPLE[index + 1]!]]),
      ),
    });
    await wrap(<FriendsPage tab="all" />);
    await expect.poll(() => rows().length).toBe(5);
    await userEvent.click(page.getByRole("button", { name: "Alle anzeigen" }));
    expect(rows()).toHaveLength(6);
    await userEvent.click(
      page.getByRole("button", { name: "Weniger anzeigen" }),
    );
    expect(rows()).toHaveLength(5);
  });

  it("keeps the rows in place under the pointer", async () => {
    roster({ s1: { Lounge: ["Jonas", "Ada"], Garten: ["Cy"] } });
    await wrap(<FriendsPage tab="all" />);
    const lounge = page.getByRole("button", { name: "Beitreten" }).first();
    await userEvent.hover(lounge);
    roster({ s1: { Garten: ["Cy"] }, s2: { Kino: ["Bo*"] } });
    await expect.poll(rows).toEqual([
      ["Lounge", "Öffnen"],
      ["Garten", "Beitreten"],
      ["Kino", "Zuschauen"],
    ]);
    await userEvent.click(page.getByRole("button", { name: "Öffnen" }));
    expect(joinVoice).not.toHaveBeenCalled();
    (document.activeElement as HTMLElement).blur();
    await userEvent.hover(page.getByRole("heading", { level: 1 }));
    await expect.poll(rows).toEqual([
      ["Kino", "Zuschauen"],
      ["Garten", "Beitreten"],
    ]);
  });

  it("reads a server again for a call in a channel made since", async () => {
    roster({ s1: { Lounge: ["Jonas"] } });
    await wrap(<FriendsPage tab="all" />);
    await expect.poll(rows).toEqual([["Lounge", "Beitreten"]]);
    servers.s1!.rooms.push("Neu");
    roster({ s1: { Lounge: ["Jonas"], Neu: ["Ada", "Bo"] } });
    await expect.poll(rows).toEqual([
      ["Neu", "Beitreten"],
      ["Lounge", "Beitreten"],
    ]);
  });

  it("says in the friend's row where they are", async () => {
    roster({ s1: { Lounge: ["Mira"] }, s2: { Kino: ["Mira*"] } });
    await wrap(<FriendsPage tab="all" />);
    await expect
      .element(page.getByText("@mira", { exact: false }))
      .toHaveTextContent("@mira · Online · Live in Kino · Spieleabend");
  });
});

describe("the friend rows drawn again (GEL-886)", () => {
  const FRIENDS = ["Ada", "Bo", "Cy", "Dee", "Mira"];
  const list = (away?: string) => ({
    friends: FRIENDS.map((name) => ({
      ...friend(name),
      status: name === away ? "i" : "o",
    })),
    incoming: [],
    outgoing: [],
  });
  const detailOf = (name: string) =>
    page.getByText(`@${id(name)}`, { exact: false });

  beforeEach(async () => {
    api.listFriends.mockResolvedValue(list());
    roster({ s1: { Lounge: ["Mira", "Jonas"] } });
    await wrap(<FriendsPage tab="all" />);
    await expect
      .element(detailOf("Mira"))
      .toHaveTextContent("@mira · Online · In Lounge · Wohnzimmer");
    drawn.length = 0;
  });

  it("is only the one who changed the channel", async () => {
    roster({ s1: { Garten: ["Mira"], Lounge: ["Jonas"] } });
    await expect
      .element(detailOf("Mira"))
      .toHaveTextContent("@mira · Online · In Garten · Wohnzimmer");
    expect(new Set(drawn)).toEqual(new Set(["Mira"]));
  });

  it("is none when somebody else joins a call", async () => {
    roster({ s1: { Lounge: ["Mira", "Jonas"] }, s2: { Kino: ["Lena"] } });
    await expect.poll(rows).toContainEqual(["Kino", "Beitreten"]);
    expect(drawn).toEqual([]);
  });

  it("is only the one whose status the next list changes", async () => {
    api.listFriends.mockResolvedValue(list("Bo"));
    await client.invalidateQueries();
    await expect.element(detailOf("Bo")).toHaveTextContent("@bo · Abwesend");
    expect(new Set(drawn)).toEqual(new Set(["Bo"]));
  });

  it("is none while a search keeps them all", async () => {
    await page.getByRole("searchbox", { name: "Freunde suchen" }).fill("@");
    await expect.element(detailOf("Dee")).toBeVisible();
    expect(drawn).toEqual([]);
  });
});

describe("a profile outside a server (GEL-241)", () => {
  const profile = () => {
    const onClose = vi.fn();
    return wrap(
      <UserProfileDialog
        userId="jonas"
        known={{ name: "Jonas", avatar_url: null }}
        open
        onClose={onClose}
      />,
    ).then(() => onClose);
  };

  it("says In Lounge with Beitreten", async () => {
    roster({ s1: { Lounge: ["Jonas"] } });
    const onClose = await profile();
    await expect
      .element(page.getByText("In Lounge · Wohnzimmer"))
      .toBeVisible();
    await userEvent.click(page.getByRole("button", { name: "Beitreten" }));
    expect(onClose).toHaveBeenCalledOnce();
    opened("s1", "lounge");
    expect(joinVoice).toHaveBeenCalledOnce();
  });

  it("says Live in Kino with Zuschauen before a call elsewhere", async () => {
    roster({ s1: { Lounge: ["Jonas"] }, s2: { Kino: ["Jonas*"] } });
    await profile();
    await expect
      .element(page.getByText("Live in Kino · Spieleabend"))
      .toBeVisible();
    expect(page.getByText("In Lounge", { exact: false }).query()).toBeNull();
    await userEvent.click(page.getByRole("button", { name: "Zuschauen" }));
    expect(joinVoice).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ watch: ["jonas"], muted: true }),
    );
  });

  it("shows no channel of someone blocked", async () => {
    api.listBlocks.mockResolvedValue([{ id: "jonas", name: "Jonas" }]);
    roster({ s1: { Lounge: ["Jonas"] } });
    await profile();
    await expect
      .element(page.getByRole("button", { name: "Blockierung aufheben" }))
      .toBeVisible();
    expect(page.getByText("In Lounge", { exact: false }).query()).toBeNull();
  });
});
