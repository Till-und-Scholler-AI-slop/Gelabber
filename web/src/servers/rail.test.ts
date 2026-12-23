import { MutationObserver, QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { takeStamp } from "../auth/scope.ts";
import { login, resetSessionForTests } from "../auth/session.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { applyRailFrame, arrangeRailOptions } from "./rail.ts";
import { layoutOf, type RailLayout } from "./railLayout.ts";
import { serverKeys } from "./queries.ts";
import type { Server } from "./types.ts";

const created_at = "2026-12-01T00:00:00Z";
const me = {
  id: "jonas",
  name: "Jonas",
  username: "jonas",
  username_chosen: true,
  email: "jonas@test.invalid",
  locale: "de",
  avatar_url: null,
  created_at,
};
const server = (id: string): Server => ({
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
  name: id,
  owner_id: "lena",
  created_at,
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
const json = (body: unknown, status = 200) =>
  new Response(body === null ? null : JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

let client: QueryClient;
/** The layouts written, each answered by the test. */
let writes: { items: RailLayout; answer: (response: Response) => void }[];

const list = () => {
  const { userId, generation } = takeStamp()!;
  return serverKeys.list(userId, generation);
};
const shown = () => layoutOf(client.getQueryData<Server[]>(list())!);
/** Servers in no folder. */
const alone = (...ids: string[]): RailLayout =>
  ids.map((server) => ({ server }));
const isStale = () => client.getQueryState(list())!.isInvalidated;
const arrange = (layout: RailLayout) =>
  new MutationObserver(client, arrangeRailOptions(client, me.id))
    .mutate(layout)
    .catch(() => null);

beforeEach(async () => {
  resetSessionForTests();
  clearToasts();
  writes = [];
  client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const { pathname } = new URL(String(input), "https://test.invalid");
      if (pathname === "/api/auth/login")
        return Promise.resolve(json({ user: me, csrf_token: "csrf" }));
      expect(`${init.method} ${pathname}`).toBe("PUT /api/users/me/rail");
      return new Promise<Response>((answer) => {
        const { items } = JSON.parse(init.body as string) as {
          items: RailLayout;
        };
        writes.push({ items, answer });
      });
    }),
  );
  await login(me.email, "password");
  client.setQueryData(list(), ["a", "b", "c"].map(server));
});
afterEach(() => {
  client.clear();
  resetSessionForTests();
  vi.unstubAllGlobals();
});

describe("arranging the rail (GEL-189, GEL-192)", () => {
  it("shows the order before the server answers, and reads the list after", async () => {
    const done = arrange(alone("c", "a", "b"));
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    expect(writes[0]!.items).toEqual(alone("c", "a", "b"));
    expect(shown()).toEqual(alone("c", "a", "b"));
    expect(isStale()).toBe(false);

    writes[0]!.answer(json(null));
    await done;
    expect(shown()).toEqual(alone("c", "a", "b"));
    expect(isStale()).toBe(true);
  });

  it("writes only the newest of the moves made while one is written", async () => {
    const all = [arrange(alone("b", "a", "c"))];
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    all.push(arrange(alone("b", "c", "a")), arrange(alone("c", "b", "a")));
    await vi.waitFor(() => expect(shown()).toEqual(alone("c", "b", "a")));

    writes[0]!.answer(json(null));
    await vi.waitFor(() => expect(writes).toHaveLength(2));
    expect(writes[1]!.items).toEqual(alone("c", "b", "a"));
    // The list is not read in between: it would bring an older order.
    expect(isStale()).toBe(false);
    writes[1]!.answer(json(null));
    await Promise.all(all);
    expect(writes).toHaveLength(2);
    expect(shown()).toEqual(alone("c", "b", "a"));
    expect(isStale()).toBe(true);
  });

  it("shows and writes a new folder, and takes it back when refused", async () => {
    const layout: RailLayout = [
      { server: "b" },
      { folder: { id: "f", name: "Spiele", color: null, servers: ["c", "a"] } },
    ];
    const done = arrange(layout);
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    expect(writes[0]!.items).toEqual(layout);
    expect(shown()).toEqual(layout);
    writes[0]!.answer(json({ error: "forbidden" }, 403));
    await done;
    expect(shown()).toEqual(alone("a", "b", "c"));
  });

  it("goes back and says so when the server refuses", async () => {
    const done = arrange(alone("c", "a", "b"));
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    writes[0]!.answer(json({ error: "forbidden" }, 403));
    await done;
    expect(shown()).toEqual(alone("a", "b", "c"));
    expect(isStale()).toBe(true);
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
      expect.stringContaining("Anordnung nicht gespeichert."),
    ]);
  });

  it("reads the list on `so`, but not before the own moves are written", async () => {
    const done = arrange(alone("c", "a", "b"));
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    applyRailFrame(client, takeStamp()!, { op: "so" });
    expect(isStale()).toBe(false);
    writes[0]!.answer(json(null));
    await done;

    client.setQueryData(list(), ["a", "b", "c"].map(server));
    expect(isStale()).toBe(false);
    applyRailFrame(client, takeStamp()!, { op: "so" });
    expect(isStale()).toBe(true);
  });
});
