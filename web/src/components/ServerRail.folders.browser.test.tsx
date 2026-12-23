// Folders of servers on the rail (GEL-192): how a person makes, fills, closes
// and dissolves them, with the menus and dialogs as they are.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { ReadState } from "../messages/readState.ts";
import type { RailLayout } from "../servers/railLayout.ts";
import type { RailFolder, Server } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  rows: [] as unknown[],
  servers: [] as unknown[],
  /** The layouts `PUT /users/me/rail` got. */
  layouts: [] as RailLayout[],
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  // A plain link, without the router.
  Link: ({ to, params, ...rest }: Record<string, unknown>) => {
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
  useRouter: () => ({}),
}));
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "me",
}));
vi.mock("../messages/readState.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/readState.ts")>()),
  useReadState: () => ({ data: fixture.rows }),
  useReadingChannel: () => null,
}));
vi.mock("./navigationDrawer.ts", () => ({
  useNavigationDrawer: () => ({ open: false, keepOpen: undefined }),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  getServer: () => new Promise(() => {}),
  listServers: () => Promise.resolve(fixture.servers),
  putRail: (layout: RailLayout) => {
    fixture.layouts.push(layout);
    fixture.servers = arranged(fixture.servers as Server[], layout);
    return Promise.resolve(null);
  },
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { useClosedFolders } from "../servers/closedFolders.ts";
import { serverKeys, useServers } from "../servers/queries.ts";
import { arranged } from "../servers/railLayout.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { ServerList } from "./ServerRail.tsx";
import { isMac } from "./shellShortcuts.ts";
import "../index.css";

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
  id,
  name,
  owner_id: "ada",
  created_at: "2026-12-01T00:00:00Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
});
const wohnzimmer = server("s-wohn", "Wohnzimmer");
const spieleabend = server("s-spiel", "Spieleabend");
const lesekreis = server("s-lese", "Lesekreis");
const werkbank = server("s-werk", "Werkbank");
const three = [wohnzimmer, spieleabend, lesekreis];

let client: QueryClient;
let activeId: string | undefined;
const Rail = () => (
  <ServerList servers={useServers().data ?? []} activeId={activeId} />
);
const mountRail = async (servers: Server[]) => {
  fixture.servers = servers;
  client.setQueryData(serverKeys.list("me", scopeGeneration()), servers);
  await render(
    <QueryClientProvider client={client}>
      {/* Tailwind's, which the tests run without. */}
      <style>{`.sr-only { position: absolute; width: 1px; height: 1px;
        overflow: hidden; clip-path: inset(50%); }
        .relative { position: relative; } .w-full { width: 100%; }`}</style>
      <div className="server-rail" style={{ height: 600, width: 72 }}>
        <Rail />
      </div>
    </QueryClientProvider>,
  );
  await expect.poll(names).not.toHaveLength(0);
};
const tile = (name: string) =>
  document.querySelector<HTMLElement>(`a[aria-label="${name}"]`);
/** The rail's tiles, top to bottom. */
const names = () =>
  [...document.querySelectorAll('[role="listitem"]')]
    .sort(
      (a, b) =>
        Number(a.getAttribute("aria-posinset")) -
        Number(b.getAttribute("aria-posinset")),
    )
    .map((row) =>
      row.querySelector("[data-row-item]")?.getAttribute("aria-label"),
    );
const said = () => document.querySelector('[role="status"]')?.textContent;
const alone = (...ids: string[]): RailLayout =>
  ids.map((server) => ({ server }));
const mod = isMac() ? "Meta" : "Control";
const press = (arrow: "ArrowUp" | "ArrowDown") =>
  userEvent.keyboard(`{${mod}>}{Shift>}{${arrow}}{/Shift}{/${mod}}`);

beforeEach(() => {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  activeId = undefined;
  fixture.rows = [];
  fixture.layouts = [];
  useClosedFolders.setState({ byUser: {} });
  useSession.setState({
    user: { id: "me" } as ReturnType<typeof useSession.getState>["user"],
  });
});
afterEach(() => {
  useSession.setState({ user: null });
  useVoice.setState(IDLE_VOICE);
  client.clear();
});

const spiele: RailFolder = { id: "f-1", name: "Spiele", color: "teal" };
const inFolder = (of: Server, folder = spiele): Server => ({
  ...of,
  rail_folder: folder,
});
/** Wohnzimmer, then "Spiele" with Spieleabend and Lesekreis. */
const foldered = [wohnzimmer, inFolder(spieleabend), inFolder(lesekreis)];
const folderTile = () =>
  document.querySelector<HTMLElement>(".server-folder-tile")!;
const menuEntry = (label: string) =>
  [...document.querySelectorAll<HTMLElement>('[role^="menuitem"]')].find(
    (entry) => entry.textContent === label,
  )!;
const choose = async (of: HTMLElement, ...labels: string[]) => {
  await userEvent.click(of, { button: "right" });
  for (const label of labels) {
    await expect.poll(() => menuEntry(label)).toBeDefined();
    await userEvent.click(menuEntry(label));
  }
};
const unread = (server_id: string, mention_count: number) =>
  ({
    channel_id: `c-${server_id}`,
    server_id,
    unread_count: mention_count,
    mention_count,
    suppress_everyone: false,
    content_hidden: false,
  }) as ReadState;

it("makes a folder of a tile dropped on another, open, and says so", async () => {
  await mountRail(three);
  await userEvent.dragAndDrop(tile("Lesekreis")!, tile("Wohnzimmer")!, {
    targetPosition: { x: 22, y: 22 },
  });
  await expect
    .poll(names)
    .toEqual([
      "Wohnzimmer und Lesekreis",
      "Wohnzimmer",
      "Lesekreis",
      "Spieleabend",
    ]);
  expect(folderTile().getAttribute("aria-expanded")).toBe("true");
  expect(said()).toBe("Ordner Wohnzimmer und Lesekreis: Position 2 von 2");
  expect(document.querySelector(".is-target")).toBeNull();
  expect(fixture.layouts).toMatchObject([
    [
      { folder: { name: null, servers: ["s-wohn", "s-lese"] } },
      { server: "s-spiel" },
    ],
  ]);
});

it("puts a tile dropped on a folder into it, and one dragged out of it back on the rail", async () => {
  await mountRail(foldered);
  await userEvent.dragAndDrop(tile("Wohnzimmer")!, folderTile(), {
    targetPosition: { x: 22, y: 22 },
  });
  await expect
    .poll(names)
    .toEqual(["Spiele", "Spieleabend", "Lesekreis", "Wohnzimmer"]);

  // Under the last one's lower edge: past the folder, not in it.
  await userEvent.dragAndDrop(
    tile("Spieleabend")!,
    document.querySelector<HTMLElement>(".server-rail-scroll")!,
    { targetPosition: { x: 40, y: 8 + 4 * 60 + 4 } },
  );
  await expect
    .poll(names)
    .toEqual(["Spiele", "Lesekreis", "Wohnzimmer", "Spieleabend"]);
  expect(said()).toBe("Position 2 von 2");
});

it("dissolves a folder left with one server", async () => {
  await mountRail(foldered);
  tile("Lesekreis")!.focus();
  await userEvent.dragAndDrop(tile("Lesekreis")!, tile("Wohnzimmer")!, {
    targetPosition: { x: 22, y: 2 },
  });
  await expect.poll(names).toEqual(["Lesekreis", "Wohnzimmer", "Spieleabend"]);
  expect(fixture.layouts).toEqual([alone("s-lese", "s-wohn", "s-spiel")]);
});

it("closes to its servers' pictures and the sum of their badges, and stays closed on this device", async () => {
  fixture.rows = [unread("s-spiel", 2), unread("s-lese", 3)];
  await mountRail(foldered);
  expect(folderTile().querySelector(".unread-count")).toBeNull();
  folderTile().focus();
  await userEvent.keyboard("{Enter}");
  await expect.poll(names).toEqual(["Wohnzimmer", "Spiele"]);
  expect(document.activeElement).toBe(folderTile());
  expect(folderTile().getAttribute("aria-expanded")).toBe("false");
  expect(folderTile().querySelectorAll(".server-folder-face").length).toBe(2);
  expect(folderTile().querySelector(".unread-count")?.textContent).toBe("5");
  expect(useClosedFolders.getState().byUser).toEqual({ me: ["f-1"] });
  expect(fixture.layouts).toEqual([]);

  await userEvent.keyboard(" ");
  await expect
    .poll(names)
    .toEqual(["Wohnzimmer", "Spiele", "Spieleabend", "Lesekreis"]);
});

it("marks a closed folder with the open server and the own call in it", async () => {
  useClosedFolders.setState({ byUser: { me: ["f-1"] } });
  useVoice.setState({ ...IDLE_VOICE, serverId: "s-spiel", channelId: "v" });
  activeId = "s-lese";
  await mountRail(foldered);
  expect(folderTile().className).toContain("is-active");
  expect(folderTile().querySelector('[data-call="own"]')).not.toBeNull();
  // The list's one Tab stop, as the open server's tile is.
  expect(folderTile().tabIndex).toBe(0);
  await userEvent.click(folderTile());
  await expect.poll(() => tile("Lesekreis")).not.toBeNull();
  expect(folderTile().className).not.toContain("is-active");
  expect(folderTile().querySelector("[data-call]")).toBeNull();
});

it("moves with the keyboard as one tile, and its servers inside it", async () => {
  await mountRail(foldered);
  tile("Lesekreis")!.focus();
  await press("ArrowUp");
  await expect
    .poll(names)
    .toEqual(["Wohnzimmer", "Spiele", "Lesekreis", "Spieleabend"]);
  expect(said()).toBe("Ordner Spiele: Position 1 von 2");
  // First in its folder: no further.
  await press("ArrowUp");
  expect(said()).toBe("Ordner Spiele: Position 1 von 2");

  await userEvent.keyboard("{ArrowUp}");
  expect(document.activeElement).toBe(folderTile());
  await press("ArrowUp");
  await expect
    .poll(names)
    .toEqual(["Spiele", "Lesekreis", "Spieleabend", "Wohnzimmer"]);
  expect(document.activeElement).toBe(folderTile());
  expect(said()).toBe("Position 1 von 2");
});

it("gets a new folder from a server's menu, with a name and servers", async () => {
  await mountRail(three);
  await choose(tile("Spieleabend")!, "Zu Ordner hinzufügen…", "Neuer Ordner");
  const dialog = () =>
    document.querySelector<HTMLDialogElement>("dialog[open]")!;
  await expect.poll(dialog).not.toBeNull();
  const submit = dialog().querySelector<HTMLButtonElement>("[type=submit]")!;
  expect(submit.disabled).toBe(true);
  await userEvent.fill(dialog().querySelector("input[type=text]")!, " Abend ");
  await userEvent.click(
    [...dialog().querySelectorAll("label")].find(
      (label) => label.textContent === "Wohnzimmer",
    )!,
  );
  await userEvent.click(submit);
  await expect
    .poll(names)
    .toEqual(["Abend", "Spieleabend", "Wohnzimmer", "Lesekreis"]);
  expect(document.querySelector("dialog[open]")).toBeNull();
});

it("puts a server into a closed folder from its menu and keeps the focus on the rail", async () => {
  useClosedFolders.setState({ byUser: { me: ["f-1"] } });
  await mountRail(foldered);
  tile("Wohnzimmer")!.focus();
  await choose(tile("Wohnzimmer")!, "Zu Ordner hinzufügen…", "Spiele");
  await expect.poll(names).toEqual(["Spiele"]);
  await expect.poll(() => document.activeElement).toBe(folderTile());
});

it("takes a server out from its menu", async () => {
  await mountRail([...foldered, inFolder(werkbank)]);
  await choose(tile("Spieleabend")!, "Aus Ordner entfernen");
  await expect
    .poll(names)
    .toEqual(["Wohnzimmer", "Spiele", "Lesekreis", "Werkbank", "Spieleabend"]);
});

it("renames, colours and ungroups a folder from its menu", async () => {
  await mountRail(foldered);
  await choose(folderTile(), "Umbenennen");
  const name = () =>
    document.querySelector<HTMLInputElement>("dialog[open] input")!;
  await expect.poll(name).not.toBeNull();
  expect(name().value).toBe("Spiele");
  await userEvent.fill(name(), "");
  await userEvent.keyboard("{Enter}");
  // Without a name it is called after its servers.
  await expect.poll(() => names()[1]).toBe("Spieleabend und Lesekreis");

  await choose(folderTile(), "Farbe", "Rot");
  await expect
    .poll(() => fixture.layouts.at(-1))
    .toMatchObject([{}, { folder: { name: null, color: "red" } }]);

  await choose(folderTile(), "Ordner auflösen");
  await expect.poll(names).toEqual(["Wohnzimmer", "Spieleabend", "Lesekreis"]);
  expect(document.activeElement).toBe(tile("Spieleabend"));
});
