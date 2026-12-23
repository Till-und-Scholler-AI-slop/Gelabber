import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { Server } from "../servers/types.ts";

const mocks = vi.hoisted(() => ({
  servers: [] as unknown[],
  notify: vi.fn(),
  holds: true,
}));

vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  listServers: vi.fn(async () => mocks.servers),
}));
vi.mock("../components/toasts.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../components/toasts.ts")>()),
  notify: mocks.notify,
}));
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  stampHolds: () => mocks.holds,
}));

import { readKey } from "../messages/readState.ts";
import { serverKeys } from "../servers/queries.ts";
import { declineNotice, joinNotice, joinNoticeText } from "./joinNotices.ts";
import {
  applyDirectoryFrame,
  directoryKeys,
  settleJoinRequest,
} from "./queries.ts";

const stamp = { userId: "lena", generation: 1 };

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
  owner_id: "owner",
  created_at: "2026-01-01T00:00:00Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
});

function client() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: Infinity } },
  });
}

beforeEach(() => {
  mocks.servers = [];
  mocks.notify.mockClear();
  mocks.holds = true;
});
afterEach(() => setLocale("de", { persist: false }));

// GEL-264
describe("ca: a content warning was confirmed on another device", () => {
  const detail = {
    ...server("home", "Wohnzimmer"),
    adult: true,
    adult_notice: true,
    channel_notices: ["serien", "spaet"],
  };
  const heard = async (frame: { c?: string }) => {
    const queryClient = client();
    const { userId, generation } = stamp;
    const key = serverKeys.detail(userId, generation, "home");
    queryClient.setQueryData(key, detail);
    queryClient.setQueryData(readKey(stamp), []);
    await applyDirectoryFrame(queryClient, stamp, {
      op: "ca",
      s: "home",
      ...frame,
    });
    // Whether previews show the messages comes with the unread rows.
    await vi.waitFor(() =>
      expect(queryClient.getQueryState(readKey(stamp))?.isInvalidated).toBe(
        true,
      ),
    );
    return queryClient.getQueryData(key);
  };

  it("takes the channel's notice away, or the server's own", async () => {
    expect(await heard({ c: "serien" })).toMatchObject({
      adult_notice: true,
      channel_notices: ["spaet"],
    });
    expect(await heard({})).toMatchObject({
      adult_notice: false,
      channel_notices: ["serien", "spaet"],
    });
  });
});

describe("jn: a request was accepted", () => {
  it("reads the server list again and names the new server", async () => {
    const queryClient = client();
    const list = serverKeys.list(stamp.userId, stamp.generation);
    queryClient.setQueryData(list, [server("home", "Wohnzimmer")]);
    mocks.servers = [
      server("home", "Wohnzimmer"),
      server("keller", "Modellbau-Keller"),
    ];
    await applyDirectoryFrame(queryClient, stamp, { op: "jn", s: "keller" });
    expect(queryClient.getQueryData<Server[]>(list)?.map((s) => s.id)).toEqual([
      "home",
      "keller",
    ]);
    expect(mocks.notify).toHaveBeenCalledWith(
      "Du bist jetzt Mitglied von Modellbau-Keller.",
    );
  });

  it("speaks English", async () => {
    setLocale("en", { persist: false });
    mocks.servers = [server("keller", "Modellbau-Keller")];
    await applyDirectoryFrame(client(), stamp, { op: "jn", s: "keller" });
    expect(mocks.notify).toHaveBeenCalledWith(
      "You are now a member of Modellbau-Keller.",
    );
  });

  it("marks the directory stale, so the row turns into Öffnen", async () => {
    const queryClient = client();
    const search = directoryKeys.search(stamp.userId, stamp.generation, {});
    queryClient.setQueryData(search, { pages: [], pageParams: [] });
    await applyDirectoryFrame(queryClient, stamp, { op: "jn", s: "keller" });
    expect(queryClient.getQueryState(search)?.isInvalidated).toBe(true);
  });

  it("says nothing for a server the list does not hold, or another account", async () => {
    mocks.servers = [server("home", "Wohnzimmer")];
    await applyDirectoryFrame(client(), stamp, { op: "jn", s: "keller" });
    mocks.servers = [server("keller", "Modellbau-Keller")];
    mocks.holds = false;
    await applyDirectoryFrame(client(), stamp, { op: "jn", s: "keller" });
    expect(mocks.notify).not.toHaveBeenCalled();
  });
});

describe("jq: a queue changed", () => {
  it("sets the count and marks the queue stale", async () => {
    const queryClient = client();
    const requests = directoryKeys.requests(
      stamp.userId,
      stamp.generation,
      "home",
    );
    const other = directoryKeys.requests(
      stamp.userId,
      stamp.generation,
      "other",
    );
    queryClient.setQueryData(requests, []);
    queryClient.setQueryData(other, []);
    await applyDirectoryFrame(queryClient, stamp, {
      op: "jq",
      s: "home",
      n: 3,
    });
    expect(
      queryClient.getQueryData(
        directoryKeys.requestCount(stamp.userId, stamp.generation, "home"),
      ),
    ).toBe(3);
    expect(queryClient.getQueryState(requests)?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(other)?.isInvalidated).toBe(false);
    expect(mocks.notify).not.toHaveBeenCalled();
  });

  it("leaves the other account frames alone", async () => {
    const queryClient = client();
    await applyDirectoryFrame(queryClient, stamp, { op: "ns" });
    expect(queryClient.getQueryCache().getAll()).toHaveLength(0);
  });
});

// GEL-160: accepted in the browser, the desktop app writes too.
it("ra: the rules accepted on another device ask nothing here", async () => {
  const queryClient = client();
  const { userId, generation } = stamp;
  const list = serverKeys.list(userId, generation);
  const detail = serverKeys.detail(userId, generation, "home");
  const asks = { ...server("home", "Wohnzimmer"), needs_rules: true };
  queryClient.setQueryData(list, [asks, { ...asks, id: "keller" }]);
  queryClient.setQueryData(detail, asks);
  await applyDirectoryFrame(queryClient, stamp, { op: "ra", s: "home" });
  expect(
    queryClient.getQueryData<Server[]>(list)?.map((s) => s.needs_rules),
  ).toEqual([false, true]);
  expect(queryClient.getQueryData<Server>(detail)?.needs_rules).toBe(false);
});

describe("jq: new requests are announced", () => {
  const lena = { id: "lena", name: "Lena", username: "lena", avatar_url: null };

  it("reads who asked, or how many did", () => {
    const one = joinNotice({ op: "jq", s: "home", n: 1, w: { n: 1, u: lena } });
    expect(one).toEqual({ serverId: "home", count: 1, user: lena });
    expect(joinNoticeText(one!)).toBe("Lena möchte beitreten");
    const more = joinNotice({ op: "jq", s: "home", n: 5, w: { n: 3 } });
    expect(more).toEqual({ serverId: "home", count: 3, user: null });
    expect(joinNoticeText(more!)).toBe("3 neue Beitrittsanfragen");
  });

  it("is none for a count alone, nor for a malformed notice", () => {
    expect(joinNotice({ op: "jq", s: "home", n: 3 })).toBeNull();
    for (const w of [null, "new", {}, { n: 0 }, { n: "3" }])
      expect(joinNotice({ op: "jq", s: "home", n: 3, w })).toBeNull();
  });
});

describe("jd: the own request was declined (GEL-150)", () => {
  const frame = {
    op: "jd" as const,
    s: "keller",
    n: "Modellbau-Keller",
    u: "2026-12-29T10:00:00Z",
  };

  it("reads the directory and the own requests again", async () => {
    const queryClient = client();
    const { userId, generation } = stamp;
    const search = directoryKeys.search(userId, generation, {});
    const own = directoryKeys.ownRequests(userId, generation);
    queryClient.setQueryData(search, { pages: [], pageParams: [] });
    queryClient.setQueryData(own, []);
    await applyDirectoryFrame(queryClient, stamp, frame);
    expect(queryClient.getQueryState(search)?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(own)?.isInvalidated).toBe(true);
  });

  it("names the server and when to ask again, or is no notice", () => {
    expect(declineNotice(frame)).toEqual({
      serverId: "keller",
      server: "Modellbau-Keller",
      icon: null,
      retryAt: frame.u,
    });
    for (const broken of [{ n: 3 }, { u: "bald" }, { u: null }])
      expect(declineNotice({ ...frame, ...broken })).toBeNull();
  });
});

describe("an answered join request", () => {
  const keys = (queryClient: QueryClient) => {
    const queue = directoryKeys.requests(
      stamp.userId,
      stamp.generation,
      "home",
    );
    const detail = serverKeys.detail(stamp.userId, stamp.generation, "home");
    queryClient.setQueryData(queue, []);
    queryClient.setQueryData(detail, {});
    return { queue, detail };
  };

  it("Annehmen reads the queue and the server's members again", () => {
    const queryClient = client();
    const { queue, detail } = keys(queryClient);
    settleJoinRequest(queryClient, stamp, "home", true);
    expect(queryClient.getQueryState(queue)?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(detail)?.isInvalidated).toBe(true);
  });

  it("Ablehnen reads only the queue again", () => {
    const queryClient = client();
    const { queue, detail } = keys(queryClient);
    settleJoinRequest(queryClient, stamp, "home", false);
    expect(queryClient.getQueryState(queue)?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(detail)?.isInvalidated).toBe(false);
  });
});
