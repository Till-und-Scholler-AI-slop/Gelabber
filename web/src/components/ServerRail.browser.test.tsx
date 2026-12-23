import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { DirectMessage } from "../dms/types.ts";
import type { ReadState } from "../messages/readState.ts";
import type { RailLayout } from "../servers/railLayout.ts";
import type { Server, ServerDetail } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  rows: [] as unknown[],
  /** The rail's servers, for the whole rail. */
  servers: [] as unknown[],
  /** What `GET /servers/{id}` answers, and which servers were asked for. */
  details: {} as Record<string, unknown>,
  asked: [] as string[],
  markMany: vi.fn(),
  /** The layouts `PUT /users/me/rail` got. */
  layouts: [] as RailLayout[],
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  // A plain link that says where it leads, without the router.
  Link: ({ to, params, ...rest }: Record<string, unknown>) => {
    // The router's own, which an anchor does not take.
    delete rest.state;
    delete rest.replace;
    return (
      <a
        href="#rail"
        data-to={to as string}
        data-params={JSON.stringify(params ?? {})}
        {...rest}
      />
    );
  },
  useRouterState: ({
    select,
  }: {
    select: (state: { location: { pathname: string } }) => unknown;
  }) => select({ location: { pathname: "/" } }),
}));
vi.mock("../discover/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/queries.ts")>()),
  useDirectoryStatus: () => ({ data: { enabled: true } }),
}));
vi.mock("../dms/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/queries.ts")>()),
  useDms: () => ({ data: [] }),
  prefetchDms: () => undefined,
}));
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "me",
}));
vi.mock("../messages/readState.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/readState.ts")>()),
  useReadState: () => ({ data: fixture.rows }),
  useReadingChannel: () => null,
  useMarkManyRead: () => fixture.markMany,
}));
vi.mock("../messages/notificationSettings.ts", async (importOriginal) => ({
  ...(await importOriginal<
    typeof import("../messages/notificationSettings.ts")
  >()),
  useMuteClock: () => 0,
  useServerMuted: () => false,
}));
vi.mock("./navigationDrawer.ts", () => ({
  useNavigationDrawer: () => ({ open: false, keepOpen: undefined }),
}));
// A menu shows only whose it is, what heads it (`intro`) and the server's
// own entries (`extra`).
vi.mock("./RowMenu.tsx", () => ({
  NotificationRowMenu: ({
    target,
    intro,
    extra = [],
  }: {
    target: { id: string };
    intro?: ReactNode;
    extra?: { label?: string; disabled?: boolean; onSelect?: () => void }[];
  }) => (
    <div className="menu" data-for={target.id}>
      {intro ? <div className="menu-intro">{intro}</div> : null}
      {extra.map((entry, index) =>
        entry.label ? (
          <button
            key={index}
            type="button"
            className="menu-extra"
            disabled={entry.disabled}
            onClick={entry.onSelect}
          >
            {entry.label}
          </button>
        ) : null,
      )}
    </div>
  ),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  getServer: (id: string) => {
    fixture.asked.push(id);
    // A server without a detail answers later than the test looks.
    return id in fixture.details
      ? Promise.resolve(fixture.details[id])
      : new Promise(() => {});
  },
  listServers: () => Promise.resolve(fixture.servers),
  putRail: (layout: RailLayout) => {
    fixture.layouts.push(layout);
    fixture.servers = arranged(fixture.servers as Server[], layout);
    return Promise.resolve(null);
  },
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { applyDirectoryFrame } from "../discover/queries.ts";
import { friendKeys } from "../friends/queries.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { endPreview, startPreview } from "../servers/preview.ts";
import { serverKeys, useServers } from "../servers/queries.ts";
import { arranged } from "../servers/railLayout.ts";
import { applyVoiceSnap, resetVoiceRoster } from "../voice/roster.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { closeInbox, useInboxView } from "./inboxView.ts";
import { ServerList, ServerRail, UnreadDms } from "./ServerRail.tsx";
import { isMac } from "./shellShortcuts.ts";
import { clearToasts, useToasts } from "./toasts.ts";
import { WorkspaceDrawer } from "./WorkspaceNavigation.tsx";

const created_at = "2026-11-23T00:00:00Z";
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
  owner_id: "ada",
  created_at,
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
});
const PEOPLE = ["Ada", "Bo", "Cy", "Dee", "Eve"];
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
  members: PEOPLE.map((name) => ({
    user_id: name.toLowerCase(),
    name,
    username: name.toLowerCase(),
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

const wohnzimmer = server("s-wohn", "Wohnzimmer");
const spieleabend = server("s-spiel", "Spieleabend");
const lesekreis = server("s-lese", "Lesekreis");
const werkbank = server("s-werk", "Werkbank");

/** The rules of index.css (and Tailwind's `sr-only`) the rail's layout
 * needs: the tests run without the Tailwind build. */
const LAYOUT = `
  .rail-frame { display: flex; flex-direction: column; width: 64px; }
  .server-rail-list { position: relative; display: flex; flex-direction: column; min-height: 0; }
  .server-rail-scroll { overflow: hidden auto; min-height: 0; padding: 8px 0; }
  .server-rail-row { position: absolute; left: 0; right: 0; display: flex; align-items: center; justify-content: center; }
  .server-tile { position: relative; display: inline-flex; width: 44px; height: 44px; }
  .relative { position: relative; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .server-rail-edge { display: flex; flex-direction: column; flex-shrink: 0; align-items: center; gap: 4px; padding-block: 4px; }
  .server-rail-jump-face { display: inline-flex; height: 18px; }
`;

let client: QueryClient;
const cache = (of: ServerDetail) =>
  client.setQueryData(serverKeys.detail("me", scopeGeneration(), of.id), of);

const mount = (node: ReactNode, height = 600) =>
  render(
    <QueryClientProvider client={client}>
      <style>{LAYOUT}</style>
      <button type="button">davor</button>
      <div className="rail-frame" style={{ height }}>
        {node}
      </div>
    </QueryClientProvider>,
  );

const tile = (name: string) =>
  document.querySelector<HTMLElement>(`a[aria-label="${name}"]`);
const marker = (name: string) =>
  tile(name)?.querySelector("[data-call]")?.getAttribute("data-call") ?? null;
/** The tooltip's lines, top to bottom; none while it is not shown. A
 * call's line says what leads it: "[Live]" or "[Sprecher]". */
const tipLines = () =>
  [...(document.querySelector(".server-tile-tip")?.children ?? [])].map(
    (line) =>
      line.classList.contains("server-tile-tip-call")
        ? `${line.querySelector(".server-tile-tip-live") ? "[Live]" : line.querySelector("svg") ? "[Sprecher]" : "[?]"} ${line.lastElementChild?.textContent}`
        : line.textContent,
  );
/** What a screen reader is told about a tile beyond its name. */
const described = (name: string) =>
  (tile(name)?.getAttribute("aria-describedby") ?? "")
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent ?? "")
    .filter(Boolean)
    .join(" ");

beforeEach(() => {
  client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  fixture.rows = [];
  fixture.servers = [];
  fixture.details = {};
  fixture.asked = [];
  resetVoiceRoster();
  useVoice.setState({ ...IDLE_VOICE });
  useLastChannel.setState({ byUser: {} });
});
afterEach(() => {
  vi.useRealTimers();
  endPreview();
});

describe("a server tile on the rail", () => {
  it("shows a speaker while someone is in a voice channel, the on-air sign while someone is live, and nothing otherwise", async () => {
    cache(detail(wohnzimmer, [["sofa", "Sofa", "voice"]]));
    cache(detail(spieleabend, [["kino", "Kino", "voice"]]));
    applyVoiceSnap(wohnzimmer.id, [{ u: "ada", c: "sofa" }]);
    applyVoiceSnap(spieleabend.id, [{ u: "bo", c: "kino", s: true, ls: 1 }]);
    await mount(
      <ServerList
        servers={[wohnzimmer, spieleabend, lesekreis]}
        activeId={lesekreis.id}
      />,
    );
    await expect.poll(() => marker("Wohnzimmer")).toBe("voice");
    expect(marker("Spieleabend")).toBe("live");
    expect(marker("Lesekreis")).toBeNull();

    // The call ends: the marker goes with it.
    applyVoiceSnap(wohnzimmer.id, []);
    await expect.poll(() => marker("Wohnzimmer")).toBeNull();
  });

  it("marks unread in the open server's other channels beside its active bar (GEL-213)", async () => {
    const unread = (serverId: string): ReadState =>
      ({
        channel_id: `c-${serverId}`,
        server_id: serverId,
        unread_count: 2,
        mention_count: 0,
      }) as ReadState;
    const news = (name: string) =>
      tile(name)?.querySelector(".server-tile-news") ?? null;
    fixture.rows = [unread(wohnzimmer.id), unread(spieleabend.id)];
    await mount(
      <ServerList
        servers={[wohnzimmer, spieleabend, lesekreis]}
        activeId={wohnzimmer.id}
      />,
    );
    await expect.poll(() => news("Wohnzimmer")).not.toBeNull();
    // Others show unread with the pill they always had; nothing unread,
    // nothing to show.
    expect(news("Spieleabend")).toBeNull();
    expect(news("Lesekreis")).toBeNull();
  });

  it("counts the join requests that wait apart from the mentions, for who answers them (GEL-146)", async () => {
    const answers = { ...wohnzimmer, permissions: ["moderate_members"] };
    fixture.rows = [
      {
        channel_id: "c1",
        server_id: wohnzimmer.id,
        unread_count: 5,
        mention_count: 2,
      } as ReadState,
    ];
    const count = (id: string, n: number) =>
      applyDirectoryFrame(
        client,
        { userId: "me", generation: scopeGeneration() },
        { op: "jq", s: id, n },
      );
    const badges = (name: string) => [
      tile(name)?.querySelector(".unread-count")?.textContent,
      tile(name)?.querySelector(".server-tile-requests")?.textContent,
    ];
    await count(wohnzimmer.id, 3);
    // A count of when the account still answered there.
    await count(spieleabend.id, 4);
    await mount(
      <ServerList
        servers={[answers as Server, spieleabend]}
        activeId={undefined}
      />,
    );
    await expect.poll(() => badges("Wohnzimmer")).toEqual(["2", "3"]);
    expect(described("Wohnzimmer")).toContain("3 offene Beitrittsanfragen");
    expect(badges("Spieleabend")).toEqual([undefined, undefined]);
    // On connecting the server says every count, 0 included.
    await count(wohnzimmer.id, 0);
    await expect.poll(() => badges("Wohnzimmer")).toEqual(["2", undefined]);
  });

  it("marks the own call apart from others' calls, and a Live above both", async () => {
    cache(detail(wohnzimmer, [["sofa", "Sofa", "voice"]]));
    applyVoiceSnap(wohnzimmer.id, [
      { u: "me", c: "sofa" },
      { u: "ada", c: "sofa" },
    ]);
    applyVoiceSnap(spieleabend.id, [{ u: "bo", c: "kino" }]);
    useVoice.setState({
      status: "joined",
      serverId: wohnzimmer.id,
      channelId: "sofa",
    });
    await mount(
      <ServerList servers={[wohnzimmer, spieleabend]} activeId={undefined} />,
    );
    await expect.poll(() => marker("Wohnzimmer")).toBe("own");
    expect(marker("Spieleabend")).toBe("voice");
    expect(described("Wohnzimmer")).toMatch(/^Du bist hier im Sprachkanal\. /);
    // Someone there goes live: the Live outranks the own call.
    applyVoiceSnap(wohnzimmer.id, [
      { u: "me", c: "sofa" },
      { u: "ada", c: "sofa", s: true, ls: 1 },
    ]);
    await expect.poll(() => marker("Wohnzimmer")).toBe("live");
  });

  it("names the channel with up to three people in its tooltip, and where the click leads", async () => {
    cache(
      detail(wohnzimmer, [
        ["allgemein", "allgemein", "text"],
        ["sofa", "Sofa", "voice"],
      ]),
    );
    cache(detail(spieleabend, [["kino", "Kino", "voice"]]));
    cache(detail(lesekreis, [["buecher", "bücher", "text"]]));
    applyVoiceSnap(
      wohnzimmer.id,
      PEOPLE.map((name) => ({ u: name.toLowerCase(), c: "sofa" })),
    );
    applyVoiceSnap(spieleabend.id, [
      { u: "bo", c: "kino" },
      { u: "ada", c: "kino", s: true, ls: 1 },
    ]);
    const last = useLastChannel.getState().remember;
    // Remembered, but someone is in voice there: the overview shows who.
    last("me", wohnzimmer.id, "allgemein");
    last("me", lesekreis.id, "buecher");
    const screen = await mount(
      <ServerList
        servers={[wohnzimmer, spieleabend, lesekreis]}
        activeId={undefined}
      />,
    );
    await userEvent.click(screen.getByRole("button", { name: "davor" }));
    expect(tipLines()).toEqual([]);

    await userEvent.keyboard("{Tab}");
    expect(document.activeElement).toBe(tile("Wohnzimmer"));
    // Where the click leads, short: it shows on every hover (GEL-508).
    expect(tipLines()).toEqual([
      "Wohnzimmer",
      "[Sprecher] Sofa: Ada, Bo, Cy +2",
      "→ Übersicht",
    ]);
    // The call in the text colour, where the click leads the quietest
    // (index.css; the rail's tests run without it).
    expect(
      document.querySelector(".server-tile-tip")?.lastElementChild?.className,
    ).toBe("server-tile-tip-target");
    expect(tile("Wohnzimmer")?.dataset.to).toBe("/s/$serverId");
    // The call line says who is there: no label before it (GEL-508).
    expect(described("Wohnzimmer")).toBe(
      "Sofa: Ada, Bo, Cy +2. Öffnet die Übersicht",
    );

    await userEvent.keyboard("{ArrowDown}");
    // Who is live comes first.
    expect(tipLines()).toEqual([
      "Spieleabend",
      "[Live] Ada ist live in Kino, mit Bo",
      "→ Übersicht",
    ]);
    expect(described("Spieleabend")).toBe(
      "Ada ist live in Kino, mit Bo. Öffnet die Übersicht",
    );

    await userEvent.keyboard("{ArrowDown}");
    expect(tipLines()).toEqual(["Lesekreis", "→ #bücher"]);
    expect(tile("Lesekreis")?.dataset.to).toBe("/s/$serverId/c/$channelId");
    expect(described("Lesekreis")).toBe("Öffnet #bücher");
  });

  it("reads a server's names once someone is in voice there, and a quiet server's only when asked", async () => {
    fixture.details[wohnzimmer.id] = detail(wohnzimmer, [
      ["sofa", "Sofa", "voice"],
    ]);
    fixture.details[werkbank.id] = detail(werkbank, [
      ["werkzeug", "werkzeug", "text"],
    ]);
    useLastChannel.getState().remember("me", werkbank.id, "werkzeug");
    applyVoiceSnap(wohnzimmer.id, [{ u: "ada", c: "sofa" }]);
    const screen = await mount(
      <ServerList servers={[wohnzimmer, werkbank]} activeId={undefined} />,
    );
    await expect
      .poll(() => described("Wohnzimmer"))
      .toBe("Sofa: Ada. Öffnet die Übersicht");
    // The quiet server was not read: its channel has no name yet.
    expect(fixture.asked).toEqual([wohnzimmer.id]);
    expect(described("Werkbank")).toBe("Öffnet den zuletzt geöffneten Kanal");

    // Focus reads it (the tile's prefetch), and the tooltip follows.
    await userEvent.click(screen.getByRole("button", { name: "davor" }));
    await userEvent.keyboard("{Tab}{ArrowDown}");
    await expect.poll(() => tipLines()).toEqual(["Werkbank", "→ #werkzeug"]);
  });

  it("shows no call on a blocked server, and does not read its names", async () => {
    // Blocked while someone was live there: no frame ends that call for
    // this client, and the server's detail answers `server_blocked`.
    applyVoiceSnap(wohnzimmer.id, [{ u: "ada", c: "sofa", s: true, ls: 1 }]);
    applyVoiceSnap(spieleabend.id, [{ u: "bo", c: "kino" }]);
    fixture.details[spieleabend.id] = detail(spieleabend, [
      ["kino", "Kino", "voice"],
    ]);
    await mount(
      <ServerList
        servers={[{ ...wohnzimmer, blocked: true }, spieleabend]}
        activeId={undefined}
      />,
    );
    // The other server's names are there: the rail has read what it reads.
    await expect
      .poll(() => described("Spieleabend"))
      .toBe("Kino: Bo. Öffnet die Übersicht");
    expect(marker("Wohnzimmer")).toBeNull();
    expect(described("Wohnzimmer")).toBe("Öffnet die Übersicht");
    expect(fixture.asked).toEqual([spieleabend.id]);
  });

  // GEL-508 (F15): "belegt" read as taken; the label stands in only while
  // the call's lines are not known.
  it("says Im Sprachkanal while who is there is not known yet", async () => {
    applyVoiceSnap(wohnzimmer.id, [{ u: "ada", c: "sofa" }]);
    applyVoiceSnap(spieleabend.id, [{ u: "bo", c: "kino", s: true, ls: 1 }]);
    await mount(
      <ServerList servers={[wohnzimmer, spieleabend]} activeId={undefined} />,
    );
    await expect.poll(() => marker("Wohnzimmer")).toBe("voice");
    expect(described("Wohnzimmer")).toBe(
      "Im Sprachkanal. Öffnet die Übersicht",
    );
    expect(described("Spieleabend")).toBe(
      "Live im Sprachkanal. Öffnet die Übersicht",
    );
  });

  // GEL-508 (F14): a voice channel as the target, short.
  it("names a voice channel it leads to in a short line", async () => {
    cache(detail(werkbank, [["werkstatt", "Werkstatt", "voice"]]));
    useLastChannel.getState().remember("me", werkbank.id, "werkstatt");
    const screen = await mount(
      <ServerList servers={[werkbank]} activeId={undefined} />,
    );
    await userEvent.click(screen.getByRole("button", { name: "davor" }));
    await userEvent.keyboard("{Tab}");
    expect(tipLines()).toEqual(["Werkbank", "→ Sprachkanal Werkstatt"]);
    expect(described("Werkbank")).toBe("Öffnet den Sprachkanal Werkstatt");
  });

  // GEL-508 (F19): as a count does, a marker that comes while the rail is
  // on screen scales in once; one that was there, or came with the first
  // snapshot, does not.
  it("lets a new call's marker scale in once", async () => {
    applyVoiceSnap(wohnzimmer.id, [{ u: "ada", c: "sofa" }]);
    applyVoiceSnap(lesekreis.id, []);
    await mount(
      <ServerList
        servers={[wohnzimmer, lesekreis, spieleabend]}
        activeId={undefined}
      />,
    );
    const face = (name: string) =>
      tile(name)?.querySelector<HTMLElement>("[data-call]") ?? null;
    await expect.poll(() => marker("Wohnzimmer")).toBe("voice");
    expect(face("Wohnzimmer")?.classList.contains("is-fresh")).toBe(false);

    applyVoiceSnap(lesekreis.id, [{ u: "bo", c: "kino" }]);
    applyVoiceSnap(spieleabend.id, [{ u: "cy", c: "kino" }]);
    await expect.poll(() => marker("Lesekreis")).toBe("voice");
    expect(face("Lesekreis")?.classList.contains("is-fresh")).toBe(true);
    // Its first snapshot: the rail did not know it was quiet.
    expect(face("Spieleabend")?.classList.contains("is-fresh")).toBe(false);
  });

  // GEL-508 (F24): a touch screen has no tooltip; who is in voice heads
  // the menu a held finger opens.
  it("puts who is in voice at the top of the tile's menu", async () => {
    cache(detail(wohnzimmer, [["sofa", "Sofa", "voice"]]));
    cache(detail(lesekreis, [["buecher", "bücher", "text"]]));
    applyVoiceSnap(wohnzimmer.id, [
      { u: "ada", c: "sofa" },
      { u: "bo", c: "sofa", s: true, ls: 1 },
    ]);
    await mount(
      <ServerList
        servers={[wohnzimmer, lesekreis, spieleabend]}
        activeId={undefined}
      />,
    );
    await expect.poll(() => marker("Wohnzimmer")).toBe("live");
    await userEvent.click(tile("Wohnzimmer")!, { button: "right" });
    const menu = (id: string) =>
      document.querySelector(`.menu[data-for="${id}"]`);
    await expect
      .poll(() =>
        [
          ...(menu(wohnzimmer.id)?.querySelectorAll(
            ".menu-intro .server-tile-tip-call",
          ) ?? []),
        ].map((line) => line.textContent),
      )
      .toEqual(["LiveBo ist live in Sofa, mit Ada"]);

    // While the names are not read yet, the marker's label stands in.
    applyVoiceSnap(spieleabend.id, [{ u: "cy", c: "kino" }]);
    await expect.poll(() => marker("Spieleabend")).toBe("voice");
    await userEvent.click(tile("Spieleabend")!, { button: "right" });
    await expect
      .poll(() => menu(spieleabend.id)?.querySelector(".menu-intro"))
      .not.toBeNull();
    expect(
      menu(spieleabend.id)?.querySelector(".menu-intro")?.textContent,
    ).toBe("Im Sprachkanal");
  });

  it("puts nothing above the entries of a quiet server's menu", async () => {
    await mount(<ServerList servers={[lesekreis]} activeId={undefined} />);
    await userEvent.click(tile("Lesekreis")!, { button: "right" });
    const menu = () =>
      document.querySelector(`.menu[data-for="${lesekreis.id}"]`);
    await expect.poll(menu).not.toBeNull();
    expect(menu()?.querySelector(".menu-intro")).toBeNull();
  });

  // GEL-110: a role preview changes nothing, from the rail neither.
  it("offers no invite and no leaving while the server is previewed", async () => {
    const manager = { ...wohnzimmer, permissions: ["create_invites" as const] };
    await mount(
      <ServerList servers={[manager, lesekreis]} activeId={undefined} />,
    );
    const extra = (id: string) =>
      [
        ...(document
          .querySelector(`.menu[data-for="${id}"]`)
          ?.querySelectorAll(".menu-extra") ?? []),
      ].map((entry) => entry.textContent);
    await userEvent.click(tile("Wohnzimmer")!, { button: "right" });
    await expect
      .poll(() => extra(manager.id))
      .toEqual([
        "Leute einladen",
        "Nach oben",
        "Nach unten",
        "Zu Ordner hinzufügen…",
        "Server verlassen",
      ]);

    startPreview({ server: manager.id, roles: [] });
    await expect.poll(() => extra(manager.id)).toEqual([]);
    // Another server's menu stays as it is.
    await userEvent.click(tile("Lesekreis")!, { button: "right" });
    await expect
      .poll(() => extra(lesekreis.id))
      .toEqual([
        "Nach oben",
        "Nach unten",
        "Zu Ordner hinzufügen…",
        "Server verlassen",
      ]);
  });

  it("leads to the overview once the channel it remembered is gone", async () => {
    cache(detail(lesekreis, [["buecher", "bücher", "text"]]));
    useLastChannel.getState().remember("me", lesekreis.id, "geloescht");
    await mount(<ServerList servers={[lesekreis]} activeId={undefined} />);
    expect(tile("Lesekreis")?.dataset.to).toBe("/s/$serverId");
    expect(described("Lesekreis")).toBe("Öffnet die Übersicht");
  });
});

describe("a mention or a Live on a server outside the visible part of the rail", () => {
  const many = Array.from({ length: 12 }, (_, index) =>
    server(`s-${index}`, `Server ${index}`),
  );
  const mention = (serverId: string, count = 1): ReadState =>
    ({
      channel_id: `c-${serverId}`,
      server_id: serverId,
      unread_count: count,
      mention_count: count,
    }) as ReadState;
  /** The edge's button for mentions, by its direction. */
  const pill = (edge: "oben" | "unten") =>
    document.querySelector<HTMLElement>(
      `.server-rail-jump.is-mention[data-edge="${edge === "oben" ? "above" : "below"}"]`,
    );
  const livePill = (edge: "oben" | "unten") =>
    document.querySelector<HTMLElement>(
      `button[aria-label="Live weiter ${edge}"]`,
    );
  const scroller = () =>
    document.querySelector<HTMLElement>(".server-rail-scroll")!;
  const inView = (name: string) => {
    const box = tile(name)?.getBoundingClientRect();
    const frame = scroller().getBoundingClientRect();
    return Boolean(
      box && frame && box.top >= frame.top && box.bottom <= frame.bottom,
    );
  };

  it("moves the focus to the server when the pill is activated with the keyboard", async () => {
    fixture.rows = [mention("s-10")];
    const screen = await mount(
      <ServerList servers={many} activeId={undefined} />,
      240,
    );
    await expect.poll(() => pill("unten")).not.toBeNull();
    // Tab: into the list, then on to the pill behind it.
    await userEvent.click(screen.getByRole("button", { name: "davor" }));
    await userEvent.keyboard("{Tab}{Tab}");
    expect(document.activeElement).toBe(pill("unten"));

    await userEvent.keyboard("{Enter}");
    // The pill goes once the server is in view; the focus is on its tile.
    await expect.poll(() => pill("unten")).toBeNull();
    await expect.poll(() => inView("Server 10")).toBe(true);
    expect(document.activeElement).toBe(tile("Server 10"));
    expect(document.activeElement).not.toBeNull();
  });

  it("shows a pill at the bottom edge, and a click scrolls to the server", async () => {
    fixture.rows = [mention("s-1"), mention("s-10", 2), mention("s-11")];
    await mount(<ServerList servers={many} activeId={undefined} />, 240);
    // Server 1 is in view: only those below are pointed at, by an arrow
    // and "@"; the name says how many and where.
    await expect.poll(() => pill("unten")?.textContent).toBe("@");
    expect(pill("unten")?.getAttribute("aria-label")).toBe(
      "3 Erwähnungen weiter unten",
    );
    expect(pill("unten")?.querySelector("svg")).not.toBeNull();
    expect(pill("oben")).toBeNull();
    expect(inView("Server 10")).toBe(false);

    await userEvent.click(pill("unten")!);
    await expect.poll(() => inView("Server 10")).toBe(true);
    // Server 1 scrolled away meanwhile: it is the one above now.
    await expect
      .poll(() => pill("oben")?.getAttribute("aria-label"))
      .toBe("1 Erwähnung weiter oben");

    await userEvent.click(pill("oben")!);
    await expect.poll(() => inView("Server 1")).toBe(true);
    await expect.poll(() => pill("oben")).toBeNull();
  });

  it("puts the pills in a band of their own, on no tile", async () => {
    fixture.rows = [mention("s-0"), mention("s-11")];
    applyVoiceSnap("s-10", [{ u: "ada", c: "sofa", s: true, ls: 1 }]);
    await mount(<ServerList servers={many} activeId={undefined} />, 240);
    await expect.poll(() => livePill("unten")).not.toBeNull();
    const below = document.querySelector(".server-rail-edge.is-below")!;
    // A Live first, then the mention.
    expect(
      [...below.querySelectorAll("button")].map((button) =>
        button.getAttribute("aria-label"),
      ),
    ).toEqual(["Live weiter unten", "1 Erwähnung weiter unten"]);
    expect(below.getBoundingClientRect().top).toBeGreaterThanOrEqual(
      scroller().getBoundingClientRect().bottom,
    );

    // Scrolled on: Server 0 leaves at the top, and its band comes there.
    const list = scroller();
    list.scrollTop = 90;
    await expect.poll(() => pill("oben")).not.toBeNull();
    const above = document.querySelector<HTMLElement>(
      ".server-rail-edge.is-above",
    )!;
    expect(above.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      list.getBoundingClientRect().top,
    );
    // The band took its room from the list's top, and the list scrolled
    // by as much: the tiles stayed where they were.
    expect(list.scrollTop).toBe(90 + above.offsetHeight);
  });

  it("points at a Live out of view in the Live colour, and leads there", async () => {
    applyVoiceSnap("s-11", [{ u: "ada", c: "sofa", s: true, ls: 1 }]);
    await mount(<ServerList servers={many} activeId={undefined} />, 240);
    await expect.poll(() => livePill("unten")).not.toBeNull();
    expect(pill("unten")).toBeNull();
    // A call without a Live gets none.
    applyVoiceSnap("s-11", [{ u: "ada", c: "sofa" }]);
    await expect.poll(() => livePill("unten")).toBeNull();
    applyVoiceSnap("s-11", [{ u: "ada", c: "sofa", s: true, ls: 1 }]);
    await expect.poll(() => livePill("unten")).not.toBeNull();

    await userEvent.click(livePill("unten")!);
    await expect.poll(() => inView("Server 11")).toBe(true);
    await expect.poll(() => livePill("unten")).toBeNull();
  });

  it("shows none for unread messages without a mention", async () => {
    fixture.rows = [{ ...mention("s-10"), mention_count: 0 }];
    await mount(<ServerList servers={many} activeId={undefined} />, 240);
    // The list is laid out once its rows are there.
    await expect.poll(() => tile("Server 0")).not.toBeNull();
    await expect
      .poll(() => document.querySelector(".server-rail-scroll")?.scrollHeight)
      .toBeGreaterThan(240);
    expect(pill("unten")).toBeNull();
  });
});

describe("ordering the servers on the rail (GEL-189)", () => {
  const three = [wohnzimmer, spieleabend, lesekreis];
  const Rail = () => (
    <ServerList servers={useServers().data ?? []} activeId={undefined} />
  );
  const names = () =>
    [...document.querySelectorAll('[role="listitem"]')]
      .sort(
        (a, b) =>
          Number(a.getAttribute("aria-posinset")) -
          Number(b.getAttribute("aria-posinset")),
      )
      .map((row) => row.querySelector("a")?.getAttribute("aria-label"));
  const alone = (...ids: string[]): RailLayout =>
    ids.map((server) => ({ server }));
  const said = () => document.querySelector('[role="status"]')?.textContent;
  const mod = isMac() ? "Meta" : "Control";
  const press = (arrow: "ArrowUp" | "ArrowDown") =>
    userEvent.keyboard(`{${mod}>}{Shift>}{${arrow}}{/Shift}{/${mod}}`);
  const mountRail = async (servers: Server[], height?: number) => {
    fixture.servers = servers;
    client.setQueryData(serverKeys.list("me", scopeGeneration()), servers);
    await mount(<Rail />, height);
    await expect.poll(names).toHaveLength(servers.length);
  };

  beforeEach(() => {
    fixture.layouts = [];
    useSession.setState({
      user: { id: "me" } as ReturnType<typeof useSession.getState>["user"],
    });
  });
  afterEach(() => useSession.setState({ user: null }));

  it("moves a focused tile with the keyboard, keeps its focus and says its place", async () => {
    await mountRail(three);
    tile("Wohnzimmer")!.focus();
    await press("ArrowDown");
    await expect
      .poll(names)
      .toEqual(["Spieleabend", "Wohnzimmer", "Lesekreis"]);
    expect(document.activeElement).toBe(tile("Wohnzimmer"));
    expect(said()).toBe("Position 2 von 3");

    await press("ArrowDown");
    await expect
      .poll(names)
      .toEqual(["Spieleabend", "Lesekreis", "Wohnzimmer"]);
    // It is last: nothing further down.
    await press("ArrowDown");
    expect(said()).toBe("Position 3 von 3");
    expect(document.activeElement).toBe(tile("Wohnzimmer"));
    await expect
      .poll(() => fixture.layouts.at(-1))
      .toEqual(alone("s-spiel", "s-lese", "s-wohn"));
  });

  it("counts every press of a held key, also before the page shows the last", async () => {
    await mountRail(three);
    for (let press = 0; press < 2; press++)
      tile("Wohnzimmer")!.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "ArrowDown",
          ctrlKey: true,
          shiftKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
    await expect
      .poll(names)
      .toEqual(["Spieleabend", "Lesekreis", "Wohnzimmer"]);
    expect(said()).toBe("Position 3 von 3");
  });

  it("moves a tile from its menu", async () => {
    await mountRail(three);
    await userEvent.click(tile("Lesekreis")!, { button: "right" });
    const entry = (label: string) =>
      [...document.querySelectorAll<HTMLButtonElement>(".menu-extra")].find(
        (button) => button.textContent === label,
      );
    await expect.poll(() => entry("Nach unten")?.disabled).toBe(true);
    await userEvent.click(entry("Nach oben")!);
    await expect
      .poll(names)
      .toEqual(["Wohnzimmer", "Lesekreis", "Spieleabend"]);
    expect(said()).toBe("Position 2 von 3");
  });

  it("drags a tile to a gap, which a line marks on the way", async () => {
    await mountRail(three);
    const lines: string[] = [];
    const watch = new MutationObserver(() => {
      const line = document.querySelector<HTMLElement>(".server-rail-drop");
      if (line && lines.at(-1) !== line.style.top) lines.push(line.style.top);
    });
    watch.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
    });
    await userEvent.dragAndDrop(tile("Wohnzimmer")!, tile("Lesekreis")!, {
      targetPosition: { x: 22, y: 40 },
    });
    watch.disconnect();
    await expect
      .poll(names)
      .toEqual(["Spieleabend", "Lesekreis", "Wohnzimmer"]);
    expect(lines.at(-1)).toBe("180px");
    expect(document.querySelector(".server-rail-drop")).toBeNull();
    expect(document.querySelector(".is-dragged")).toBeNull();
    expect(said()).toBe("Position 3 von 3");
    expect(fixture.layouts).toEqual([alone("s-spiel", "s-lese", "s-wohn")]);
  });

  it("leaves a tile dropped beside its own place where it is", async () => {
    await mountRail(three);
    await userEvent.dragAndDrop(tile("Spieleabend")!, tile("Lesekreis")!, {
      targetPosition: { x: 22, y: 4 },
    });
    expect(names()).toEqual(["Wohnzimmer", "Spieleabend", "Lesekreis"]);
    expect(fixture.layouts).toEqual([]);
  });
});

/** The inbox's shortcut as its tooltip names it on this platform. */
const INBOX_KEYS = isMac() ? "⌘I" : "Strg+I";

// GEL-221: the inbox's button, under the direct messages.
describe("the rail's inbox button", () => {
  it("opens the inbox on the mentions, as Strg/⌘+I does", async () => {
    const screen = await mount(
      <ServerRail activeId={undefined} dmActive={false} />,
    );
    const button = screen.getByRole("button", { name: "Posteingang" });
    await expect
      .element(button)
      .toHaveAttribute("aria-keyshortcuts", isMac() ? "Meta+I" : "Control+I");
    await userEvent.click(button);
    expect(useInboxView.getState().view).toEqual({ tab: "mentions" });
    closeInbox();
  });
});

// GEL-508 (F21): every control on the rail names itself in the rail's
// tooltip, none in the browser's.
describe("the rail's own buttons", () => {
  it("say their names in the rail's tooltip, at once on keyboard focus", async () => {
    const screen = await mount(
      <ServerRail activeId={undefined} dmActive={false} />,
    );
    await expect
      .poll(() => document.querySelector(".server-discover-tile"))
      .not.toBeNull();
    expect(document.querySelector(".server-rail [title]")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "davor" }));
    await expect.poll(() => tipLines()).toEqual([]);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Direktnachrichten",
    );
    expect(tipLines()).toEqual(["Direktnachrichten"]);
    await userEvent.keyboard("{Escape}");
    expect(tipLines()).toEqual([]);
    // The inbox (GEL-221) names its shortcut beneath.
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Posteingang",
    );
    expect(tipLines()).toEqual(["Posteingang", INBOX_KEYS]);
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Server hinzufügen",
    );
    expect(tipLines()).toEqual(["Server hinzufügen"]);
    await userEvent.keyboard("{Tab}");
    expect(tipLines()).toEqual(["Entdecken"]);
  });

  it("wait a moment on a hover, as the tiles do", async () => {
    const screen = await mount(
      <ServerRail activeId={undefined} dmActive={false} />,
    );
    await userEvent.hover(screen.getByRole("button", { name: "davor" }));
    await expect.poll(() => tipLines()).toEqual([]);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await userEvent.hover(
      screen.getByRole("button", { name: "Server hinzufügen" }),
    );
    expect(tipLines()).toEqual([]);
    vi.runAllTimers();
    await vi.waitFor(() => expect(tipLines()).toEqual(["Server hinzufügen"]));
    // Once one is up, the next shows at once.
    await userEvent.hover(screen.getByRole("link", { name: "Entdecken" }));
    expect(tipLines()).toEqual(["Entdecken"]);
  });

  /** How many tooltips the rail shows. */
  const tips = () => document.querySelectorAll(".server-tile-tip").length;

  it("take over from a server's tooltip at once, one at a time", async () => {
    fixture.servers = [wohnzimmer];
    const screen = await mount(
      <ServerRail activeId={undefined} dmActive={false} />,
    );
    await expect.poll(() => tile("Wohnzimmer")).not.toBeNull();
    await userEvent.hover(screen.getByRole("button", { name: "davor" }));
    await expect.poll(() => tipLines()).toEqual([]);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await userEvent.hover(tile("Wohnzimmer")!);
    vi.runAllTimers();
    await vi.waitFor(() => expect(tipLines()[0]).toBe("Wohnzimmer"));
    // From the last tile down to "Server hinzufügen": the tooltip moves.
    await userEvent.hover(
      screen.getByRole("button", { name: "Server hinzufügen" }),
    );
    expect(tipLines()).toEqual(["Server hinzufügen"]);
    expect(tips()).toBe(1);
  });

  it("show one at a time while the focus moves along the rail", async () => {
    fixture.servers = [wohnzimmer];
    const screen = await mount(
      <ServerRail activeId={undefined} dmActive={false} />,
    );
    await expect.poll(() => tile("Wohnzimmer")).not.toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "davor" }));
    await expect.poll(() => tipLines()).toEqual([]);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await userEvent.keyboard("{Tab}");
    expect(tipLines()).toEqual(["Direktnachrichten"]);
    await userEvent.keyboard("{Tab}");
    expect(tipLines()).toEqual(["Posteingang", INBOX_KEYS]);
    expect(tips()).toBe(1);
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Wohnzimmer",
    );
    expect(tipLines()[0]).toBe("Wohnzimmer");
    expect(tips()).toBe(1);
    await userEvent.keyboard("{Tab}");
    expect(tipLines()).toEqual(["Server hinzufügen"]);
    expect(tips()).toBe(1);
  });
});

// GEL-242: requests that wait for an answer count on the DM button, and a
// screen reader hears them apart from the unread messages.
describe("the rail's DM button with requests waiting", () => {
  const person = (id: string) => ({ id, name: id, avatar_url: null });
  /** One incoming friend request and one message request. */
  const twoRequests = () => {
    const generation = scopeGeneration();
    client.setQueryData(friendKeys.list("me", generation), {
      friends: [],
      incoming: [{ user: person("ada"), created_at }],
      outgoing: [],
    });
    client.setQueryData(friendKeys.requests("me", generation), [
      { id: "r1", kind: "dm", callable: true, created_at, peer: person("bo") },
    ]);
  };
  const pill = () =>
    tile("Direktnachrichten")?.querySelector(".unread-count")?.textContent;

  it("adds them to the unread messages, and says them on their own", async () => {
    twoRequests();
    fixture.rows = [
      {
        channel_id: "dm-cy",
        server_id: null,
        unread_count: 3,
        mention_count: 0,
      } as ReadState,
    ];
    const screen = await mount(
      <ServerRail activeId={undefined} dmActive={false} />,
    );
    await expect.poll(pill).toBe("5");
    await expect
      .element(screen.getByRole("link", { name: "Direktnachrichten" }))
      .toHaveAccessibleDescription(
        "3 ungelesene Benachrichtigungen 2 offene Anfragen",
      );
  });

  it("shows them with nothing unread", async () => {
    twoRequests();
    const screen = await mount(
      <ServerRail activeId={undefined} dmActive={false} />,
    );
    await expect.poll(pill).toBe("2");
    await expect
      .element(screen.getByRole("link", { name: "Direktnachrichten" }))
      .toHaveAccessibleDescription("2 offene Anfragen");
  });
});

describe("the direct messages' menu", () => {
  const unread = (count: number): ReadState => ({
    suppress_everyone: false,
    content_hidden: false,
    channel_id: "d1",
    server_id: null,
    read_message_id: null,
    read_at: null,
    read_order: null,
    membership_at: created_at,
    latest_order: 3,
    unread_count: count,
    mention_count: 0,
  });
  const everything = async () => {
    await mount(<ServerRail activeId={undefined} dmActive={false} />);
    await userEvent.click(tile("Direktnachrichten")!, { button: "right" });
    await expect
      .poll(() => document.querySelector('.menu[data-for="dms"] .menu-extra'))
      .not.toBeNull();
    return document.querySelector<HTMLButtonElement>(
      '.menu[data-for="dms"] .menu-extra',
    )!;
  };
  afterEach(() => clearToasts());

  it("marks everything read, and Rückgängig puts it back (GEL-225)", async () => {
    fixture.rows = [unread(2)];
    const undo = vi.fn(() => Promise.resolve());
    fixture.markMany = vi.fn(() => Promise.resolve(undo));
    const entry = await everything();
    expect(entry.textContent).toBe("Alles als gelesen markieren");
    await userEvent.click(entry);
    await expect
      .poll(() =>
        useToasts
          .getState()
          .toasts.map((toast) => [toast.message, toast.action?.label]),
      )
      .toEqual([["Alles als gelesen markiert", "Rückgängig"]]);
    expect(fixture.markMany).toHaveBeenCalledExactlyOnceWith({ all: "all" });
    useToasts.getState().toasts[0]!.action!.onClick();
    expect(undo).toHaveBeenCalledOnce();
  });

  it("waits for something unread", async () => {
    fixture.rows = [unread(0)];
    expect((await everything()).disabled).toBe(true);
  });
});

describe("an unread direct message on the rail", () => {
  const dm = {
    id: "d1",
    kind: "dm",
    callable: true,
    created_at,
    peer: { id: "silas", name: "Silas", avatar_url: null },
  } satisfies DirectMessage;

  it("shows the person's name at once on keyboard focus", async () => {
    const screen = await mount(<UnreadDms dms={[{ dm, count: 3 }]} />);
    await userEvent.click(screen.getByRole("button", { name: "davor" }));
    // The pointer is off the avatar; the tooltip a pointer left there by
    // the test before may have opened is gone.
    await expect.poll(() => tipLines()).toEqual([]);
    // No timer runs from here on: a tooltip that waited would not come.
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await userEvent.keyboard("{Tab}");
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Silas, 3 ungelesene Nachrichten",
    );
    expect(tipLines()).toEqual(["Silas"]);
    // Escape takes it away again.
    await userEvent.keyboard("{Escape}");
    expect(tipLines()).toEqual([]);
  });

  it("waits a moment before the tooltip on a hover", async () => {
    const screen = await mount(<UnreadDms dms={[{ dm, count: 3 }]} />);
    // From off the avatar, as above.
    await userEvent.hover(screen.getByRole("button", { name: "davor" }));
    await expect.poll(() => tipLines()).toEqual([]);
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await userEvent.hover(
      document.querySelector<HTMLElement>(".server-dm-tile")!,
    );
    expect(tipLines()).toEqual([]);
    vi.runAllTimers();
    await vi.waitFor(() => expect(tipLines()).toEqual(["Silas"]));
  });
});

// GEL-524: on a phone the rail sits in the navigation drawer, a modal
// dialog. Esc closes it from a rail control whose tooltip the focus shows,
// as from anywhere else in it, and the focus goes back to the opener.
describe("the rail in the phone's navigation drawer", () => {
  /** A phone at any window size; `wide` a desktop window at any size. */
  function Phone({ wide = false }: { wide?: boolean }) {
    const [open, setOpen] = useState(false);
    return (
      <>
        <button type="button" onClick={() => setOpen(true)}>
          Navigation öffnen
        </button>
        <WorkspaceDrawer
          open={open}
          onClose={() => setOpen(false)}
          title="Navigation"
          breakpoint={wide ? 0 : 100_000}
          className="workspace-navigation"
          id="navigation"
        >
          <ServerRail activeId={undefined} dmActive={false} />
        </WorkspaceDrawer>
      </>
    );
  }
  const drawer = () =>
    document.querySelector<HTMLDialogElement>("dialog.workspace-navigation");

  it.each([
    ["Direktnachrichten", 1],
    ["Posteingang", 2],
    ["Wohnzimmer", 3],
    ["Server hinzufügen", 4],
  ])("closes on Esc from %s, its tooltip shown", async (name, tabs) => {
    fixture.servers = [wohnzimmer];
    const screen = await mount(<Phone />);
    const opener = screen
      .getByRole("button", { name: "Navigation öffnen" })
      .element() as HTMLElement;
    opener.focus();
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => drawer()?.open).toBe(true);
    await expect.poll(() => tile("Wohnzimmer")).not.toBeNull();
    // From the drawer's close button along the rail.
    for (let i = 0; i < tabs; i++) await userEvent.keyboard("{Tab}");
    expect(document.activeElement?.getAttribute("aria-label")).toBe(name);
    await expect.poll(() => tipLines()[0]).toBe(name);
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => drawer()?.open).toBe(false);
    expect(tipLines()).toEqual([]);
    expect(document.activeElement).toBe(opener);
  });

  it("keeps the Esc for the tooltip on a desktop, where the drawer is no modal dialog", async () => {
    const screen = await mount(<Phone wide />);
    let usedUp: boolean | null = null;
    const record = (event: KeyboardEvent) => {
      usedUp = event.defaultPrevented;
    };
    window.addEventListener("keydown", record);
    try {
      screen
        .getByRole("button", { name: "Navigation öffnen" })
        .element()
        .focus();
      // Past the drawer's close button to the rail's first control.
      await userEvent.keyboard("{Tab}{Tab}");
      expect(document.activeElement?.getAttribute("aria-label")).toBe(
        "Direktnachrichten",
      );
      await expect.poll(() => tipLines()[0]).toBe("Direktnachrichten");
      await userEvent.keyboard("{Escape}");
      expect(tipLines()).toEqual([]);
      // Used up, so it does not go on to mark the chat read.
      expect(usedUp).toBe(true);
      expect(drawer()?.open).toBe(true);
    } finally {
      window.removeEventListener("keydown", record);
    }
  });
});
