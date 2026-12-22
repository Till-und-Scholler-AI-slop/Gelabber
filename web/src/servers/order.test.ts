import { MutationObserver, QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { takeStamp } from "../auth/scope.ts";
import { login, resetSessionForTests } from "../auth/session.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { applyOrderFrame, moved, orderServersOptions } from "./order.ts";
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
  rail_position: null,
});
const json = (body: unknown, status = 200) =>
  new Response(body === null ? null : JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

let client: QueryClient;
/** The orders written, each answered by the test. */
let writes: { ids: string[]; answer: (response: Response) => void }[];

const list = () => {
  const { userId, generation } = takeStamp()!;
  return serverKeys.list(userId, generation);
};
const shown = () =>
  client.getQueryData<Server[]>(list())!.map((entry) => entry.id);
const isStale = () => client.getQueryState(list())!.isInvalidated;
const order = (ids: string[]) =>
  new MutationObserver(client, orderServersOptions(client, me.id))
    .mutate(ids)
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
      expect(`${init.method} ${pathname}`).toBe(
        "PUT /api/users/me/server-order",
      );
      return new Promise<Response>((answer) => {
        const body = JSON.parse(init.body as string) as {
          server_ids: string[];
        };
        writes.push({ ids: body.server_ids, answer });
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

describe("moving one of the ids", () => {
  it("goes up, down and to either end", () => {
    expect(moved(["a", "b", "c"], 2, 0)).toEqual(["c", "a", "b"]);
    expect(moved(["a", "b", "c"], 0, 1)).toEqual(["b", "a", "c"]);
    expect(moved(["a", "b", "c"], 0, 2)).toEqual(["b", "c", "a"]);
  });
});

describe("ordering the servers (GEL-189)", () => {
  it("shows the order before the server answers, and reads the list after", async () => {
    const done = order(["c", "a", "b"]);
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    expect(writes[0]!.ids).toEqual(["c", "a", "b"]);
    expect(shown()).toEqual(["c", "a", "b"]);
    expect(isStale()).toBe(false);

    writes[0]!.answer(json(null));
    await done;
    expect(shown()).toEqual(["c", "a", "b"]);
    expect(isStale()).toBe(true);
  });

  it("writes only the newest of the moves made while one is written", async () => {
    const all = [order(["b", "a", "c"])];
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    all.push(order(["b", "c", "a"]), order(["c", "b", "a"]));
    await vi.waitFor(() => expect(shown()).toEqual(["c", "b", "a"]));

    writes[0]!.answer(json(null));
    await vi.waitFor(() => expect(writes).toHaveLength(2));
    expect(writes[1]!.ids).toEqual(["c", "b", "a"]);
    // The list is not read in between: it would bring an older order.
    expect(isStale()).toBe(false);
    writes[1]!.answer(json(null));
    await Promise.all(all);
    expect(writes).toHaveLength(2);
    expect(shown()).toEqual(["c", "b", "a"]);
    expect(isStale()).toBe(true);
  });

  it("goes back and says so when the server refuses", async () => {
    const done = order(["c", "a", "b"]);
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    writes[0]!.answer(json({ error: "forbidden" }, 403));
    await done;
    expect(shown()).toEqual(["a", "b", "c"]);
    expect(isStale()).toBe(true);
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
      expect.stringContaining("Reihenfolge nicht gespeichert."),
    ]);
  });

  it("reads the list on `so`, but not before the own moves are written", async () => {
    const done = order(["c", "a", "b"]);
    await vi.waitFor(() => expect(writes).toHaveLength(1));
    applyOrderFrame(client, takeStamp()!, { op: "so" });
    expect(isStale()).toBe(false);
    writes[0]!.answer(json(null));
    await done;

    client.setQueryData(list(), ["a", "b", "c"].map(server));
    expect(isStale()).toBe(false);
    applyOrderFrame(client, takeStamp()!, { op: "so" });
    expect(isStale()).toBe(true);
  });
});
