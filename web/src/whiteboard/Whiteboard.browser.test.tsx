// The server's whiteboard (GEL-284) as its members use it: the real page and
// gateway in a router, over a small stand-in for the server's board.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { SocketLike } from "../ws/client.ts";

const wire = vi.hoisted(() => ({ gateway: null as unknown }));
vi.mock("../ws/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ws/client.ts")>()),
  getGateway: () => wire.gateway,
}));

import "../theme/startup.ts";
import "../index.css";
import { useSession } from "../auth/store.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { Toasts } from "../components/Toasts.tsx";
import { useToasts } from "../components/toasts.ts";
import { serverKeys } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { Gateway } from "../ws/client.ts";
import { WhiteboardPage } from "./WhiteboardPage.tsx";
import { signIn } from "../auth/session.testing.ts";

const LENA = "00000000-0000-4000-8000-00000000000a";
const MIRA = "01000000-0000-4000-8000-00000000000b";
const created_at = "2026-12-01T00:00:00Z";

type Row = {
  id: string;
  author_id: string;
  z: number;
  revision: number;
  kind: string;
  data: Record<string, unknown>;
};
type Request = { method: string; path: string; body: unknown };

/** The server's side of one board, for one connection. */
class BoardServer implements SocketLike {
  rows = new Map<string, Row>();
  revision = 0;
  limit = 5000;
  refuses = false;
  /** How many changes one read brings, and what it waits for. */
  page = Infinity;
  gate: (since: number) => Promise<void> = () => Promise.resolve();
  /** Every request that changes the board. */
  writes: Request[] = [];
  private listeners = new Map<
    string,
    Set<(event: { data?: string }) => void>
  >();

  addEventListener(type: string, handler: (event: { data?: string }) => void) {
    const listeners = this.listeners.get(type) ?? new Set();
    this.listeners.set(type, listeners.add(handler));
  }
  removeEventListener(
    type: string,
    handler: (event: { data?: string }) => void,
  ) {
    this.listeners.get(type)?.delete(handler);
  }
  emit(type: string, data?: string) {
    for (const handler of this.listeners.get(type) ?? []) handler({ data });
  }
  close() {
    this.emit("close");
  }
  frame(data: unknown) {
    this.emit("message", JSON.stringify(data));
  }
  send(text: string) {
    const frame = JSON.parse(text) as { op: string; on?: boolean };
    if (frame.op === "wb" && frame.on)
      this.frame({ op: "wb", s: "s1", n: this.revision, on: true });
  }

  /** Someone puts an element on the board or changes it; `heard`: the client
   * gets the frame. */
  put(
    author_id: string,
    id: string,
    shape: Pick<Row, "kind" | "data">,
    heard = true,
  ) {
    this.revision += 1;
    const before = this.rows.get(id);
    const row = {
      id,
      author_id,
      z: before?.z ?? this.rows.size + 1,
      revision: this.revision,
      ...shape,
    };
    this.rows.set(id, row);
    if (heard) this.frame({ op: "wb", s: "s1", n: this.revision, set: row });
    return row;
  }

  private async read(since: number): Promise<[number, unknown]> {
    await this.gate(since);
    const changed = [...this.rows.values()]
      .filter(({ revision }) => revision > since)
      .sort((a, b) => a.revision - b.revision);
    const elements = changed.slice(0, this.page);
    const more = changed.length > elements.length;
    return [
      200,
      {
        revision: more ? elements.at(-1)!.revision : this.revision,
        floor: 0,
        more,
        limit: this.limit,
        elements,
        removed: [],
      },
    ];
  }

  async answer(
    method: string,
    { pathname: path, searchParams }: URL,
    body: unknown,
  ): Promise<[number, unknown]> {
    if (method === "GET") return this.read(Number(searchParams.get("since")));
    this.writes.push({ method, path, body });
    if (this.refuses)
      return [429, { error: { code: "rate_limited", message: "slow down" } }];
    const id = path.split("/").at(-1)!;
    if (method !== "DELETE")
      return [200, this.put(LENA, id, body as Pick<Row, "kind" | "data">)];
    this.rows.delete(id);
    this.revision += 1;
    this.frame({ op: "wb", s: "s1", n: this.revision, del: id });
    return [204, null];
  }
}

const note = (text: string, x = 0, y = 0) => ({
  kind: "note",
  data: { color: "amber", x, y, text },
});

const person = (user_id: string, name: string) => ({
  user_id,
  name,
  avatar_url: null,
  role: "member" as const,
  role_ids: [],
  joined_at: created_at,
});
const server = {
  id: "s1",
  name: "Spieleabend",
  owner_id: "jonas",
  created_at,
  role: "member",
  permissions: ["send_messages"],
  member_permissions: ["send_messages"],
  whiteboard: true,
  categories: [],
  channels: [],
  members: [person(LENA, "Lena"), person(MIRA, "Mira")],
  roles: [],
  emoji: [],
} as unknown as ServerDetail;

let board: BoardServer;
/** The server as the signed-in person sees it. */
let shown = server;

beforeEach(() => {
  signIn(LENA, "Lena", { created_at });
  board = new BoardServer();
  shown = server;
  const gateway = new Gateway({ open: () => board });
  gateway.start();
  board.emit("open");
  wire.gateway = gateway;
  vi.stubGlobal(
    "fetch",
    async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = new URL(String(input), location.href);
      const path = url.pathname;
      const [status, body] = path.startsWith("/api/servers/s1/whiteboard")
        ? await board.answer(
            init?.method ?? "GET",
            url,
            init?.body ? JSON.parse(String(init.body)) : null,
          )
        : [200, path === "/api/servers/s1" ? shown : []];
      return new Response(status === 204 ? null : JSON.stringify(body), {
        status,
        headers: { "Content-Type": "application/json" },
      });
    },
  );
});

afterEach(() => {
  (wire.gateway as Gateway).stop();
  useToasts.setState({ toasts: [] });
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

const surface = () => page.getByRole("img", { name: /^Whiteboard, / });
const holds = (elements: string) =>
  expect
    .element(page.getByRole("img", { name: `Whiteboard, ${elements}` }))
    .toBeVisible();
const button = (name: string) =>
  page.getByRole("button", { name, exact: true });

/** Opens the board over the whole window, 0, 0 of an empty one in its
 * middle. */
async function open() {
  const root = createRootRoute();
  const workspace = createRoute({
    getParentRoute: () => root,
    id: "workspace",
  });
  const router = createRouter({
    routeTree: root.addChildren([
      workspace.addChildren([
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/whiteboard",
          component: WhiteboardPage,
        }),
      ]),
    ]),
    history: createMemoryHistory({ initialEntries: ["/s/s1/whiteboard"] }),
  });
  const client = new QueryClient();
  client.setQueryData(serverKeys.detail(LENA, scopeGeneration(), "s1"), shown);
  await router.load();
  await render(
    <QueryClientProvider client={client}>
      {/* The utility classes of the page: these tests run without Tailwind. */}
      <style>{`
        *, ::before { box-sizing: border-box; }
        .lr-channel-content { display: flex; flex: 1; flex-direction: column; }
      `}</style>
      <div style={{ display: "flex", height: "100vh" }}>
        <RouterProvider router={router} />
      </div>
      <Toasts />
    </QueryClientProvider>,
  );
  await expect.element(surface()).toBeVisible();
}

const drag = (from: [number, number], to: [number, number]) =>
  userEvent.dragAndDrop(surface(), surface(), {
    sourcePosition: { x: from[0], y: from[1] },
    targetPosition: { x: to[0], y: to[1] },
    force: true,
  });

it("sends a drawn stroke once, and undo takes it back", async () => {
  await open();
  await holds("0 Elemente");
  await button("Stift").click();
  await button("Rot").click();
  await drag([300, 200], [420, 260]);

  await holds("1 Element");
  await expect.poll(() => board.rows.size).toBe(1);
  expect(board.writes).toEqual([
    {
      method: "PUT",
      path: expect.stringMatching(
        /^\/api\/servers\/s1\/whiteboard\/elements\/[0-9a-f-]{36}$/,
      ),
      body: {
        kind: "pen",
        data: { color: "red", size: "m", points: expect.any(Array) },
      },
    },
  ]);
  const { points } = (board.writes[0]!.body as Row).data as {
    points: number[];
  };
  expect(points.at(-2)! - points[0]!).toBe(120);
  expect(points.at(-1)! - points[1]!).toBe(60);

  await userEvent.keyboard("{Control>}z{/Control}");
  await holds("0 Elemente");
  await expect.poll(() => board.rows.size).toBe(0);
});

it("shows what someone else draws, also when a frame got lost", async () => {
  await open();
  board.put(MIRA, "n1", note("Karten mischen"));
  await expect
    .element(page.getByRole("note", { name: "Notiz von Mira: Karten mischen" }))
    .toBeInTheDocument();

  board.put(MIRA, "n2", note("Verloren", 300), false);
  board.put(MIRA, "n3", note("Danach", 600));
  await holds("3 Elemente");

  board.frame({ op: "wbc", s: "s1", u: MIRA, x: 40, y: 40 });
  const pointers = page.getByRole("list", { name: "Zeiger der anderen" });
  await expect.element(pointers).toHaveTextContent("Mira");
  board.frame({ op: "wbc", s: "s1", u: MIRA });
  await expect.element(pointers).not.toBeInTheDocument();
});

it("takes nothing new on a full board, and says so", async () => {
  board.limit = 1;
  await open();
  await button("Stift").click();
  board.put(MIRA, "n1", note("Voll"));

  await expect
    .element(
      page.getByRole("status").filter({ hasText: "Das Whiteboard ist voll." }),
    )
    .toBeVisible();
  await expect.element(button("Stift")).toBeDisabled();
  await expect.element(button("Radierer")).toBeEnabled();
  await drag([100, 100], [200, 160]);
  expect(board.writes).toEqual([]);
});

it("adds, moves and removes a note by keyboard", async () => {
  await open();
  (button("Notiz").element() as HTMLElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect
    .element(page.getByRole("textbox", { name: "Text der Notiz" }))
    .toHaveFocus();
  await userEvent.keyboard("Snacks holen{Control>}{Enter}{/Control}");

  const stop = page.getByRole("note", { name: "Notiz von Lena: Snacks holen" });
  await expect.element(stop).toHaveFocus();
  await expect.poll(() => board.rows.size).toBe(1);
  const [{ id, data }] = [...board.rows.values()];
  await userEvent.keyboard("{ArrowRight}{Shift>}{ArrowDown}{/Shift}");
  await expect
    .poll(() => board.rows.get(id)?.data)
    .toEqual({ ...data, x: Number(data.x) + 10, y: Number(data.y) + 50 });
  await expect.element(stop).toHaveFocus();

  await userEvent.keyboard("{Delete}");
  await holds("0 Elemente");
  await expect.element(button("Notiz")).toHaveFocus();
});

it("takes back a change the server refuses, and says why", async () => {
  await open();
  board.refuses = true;
  await button("Rechteck").click();
  await drag([300, 200], [420, 260]);
  await expect.poll(() => board.writes.length).toBe(1);
  await expect.element(page.getByRole("alert")).toBeVisible();
  await holds("0 Elemente");
});

/** A board in pages of two, each of which comes when it is let go. */
function inPages(count: number) {
  for (let i = 0; i < count; i++)
    board.put(MIRA, `n${i}`, note(`Nummer ${i}`, 900 * i), false);
  board.page = 2;
  const waiting = new Map<number, () => void>();
  board.gate = (since) =>
    since === 0
      ? Promise.resolve()
      : new Promise((resolve) => waiting.set(since, resolve));
  return async (since: number) => {
    await expect.poll(() => waiting.has(since)).toBe(true);
    waiting.get(since)!();
  };
}
/** Where a note lies on the screen. */
const placeOf = (name: string) => {
  const { x, y, width } = page
    .getByRole("note", { name: `Notiz von Mira: ${name}` })
    .element()
    .getBoundingClientRect();
  return { x, y, width };
};
const rest = () => page.getByText("Der Rest des Whiteboards wird geladen …");

it("shows each page as it comes, all of it in view", async () => {
  shown = {
    ...server,
    permissions: ["send_messages", "manage_server"],
  } as ServerDetail;
  const letGo = inPages(5);
  await open();
  await holds("2 Elemente");
  await expect.element(rest()).toBeInTheDocument();
  // Nobody empties a board they have not seen.
  await button("Weitere Aktionen").click();
  const clear = page.getByRole("menuitem", { name: "Leeren" });
  await expect.element(clear).toBeDisabled();
  await userEvent.keyboard("{Escape}");

  await letGo(2);
  await holds("4 Elemente");
  await letGo(4);
  await holds("5 Elemente");
  await expect.element(rest()).not.toBeInTheDocument();
  const last = placeOf("Nummer 4");
  expect(last.x + last.width).toBeLessThanOrEqual(window.innerWidth);
  expect(placeOf("Nummer 0").x).toBeGreaterThanOrEqual(0);
  await button("Weitere Aktionen").click();
  await expect.element(clear).toBeEnabled();
});

it("leaves the view to a hand on the board while the rest comes", async () => {
  const letGo = inPages(5);
  await open();
  await holds("2 Elemente");
  await button("Stift").click();
  await drag([300, 200], [420, 260]);
  await expect.poll(() => board.writes.length).toBe(1);
  const before = placeOf("Nummer 0");

  await letGo(2);
  await letGo(4);
  await holds("6 Elemente");
  expect(placeOf("Nummer 0")).toEqual(before);

  await button("Alles zeigen").click();
  await expect
    .poll(() => placeOf("Nummer 4").x)
    .toBeLessThan(window.innerWidth);
});
