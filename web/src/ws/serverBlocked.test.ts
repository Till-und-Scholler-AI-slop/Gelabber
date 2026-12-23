import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { serverKeys } from "../servers/queries.ts";
import type { Server } from "../servers/types.ts";

const voice = vi.hoisted(() => ({
  state: { status: "idle", serverId: null as string | null },
  leave: vi.fn(),
}));

vi.mock("../voice/session.ts", () => ({
  useVoice: { getState: () => voice.state },
  leaveVoice: voice.leave,
}));

import {
  applyVoiceSnap,
  applyVoiceWatches,
  resetVoiceRoster,
  useVoiceRoster,
} from "../voice/roster.ts";
import { applyServerBlocked } from "./useRealtime.ts";

const server = (id: string, extra: Partial<Server> = {}): Server => ({
  id,
  name: `Server ${id}`,
  owner_id: "owner",
  created_at: "2026-01-01T00:00:00Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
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
  ...extra,
});

function client() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: Infinity } },
  });
}

beforeEach(() => {
  voice.state = { status: "idle", serverId: null };
  voice.leave.mockClear();
  resetVoiceRoster();
});

describe("err server_blocked", () => {
  const list = serverKeys.list("user-a", 1);
  const detail = serverKeys.detail("user-a", 1, "s1");
  const invites = serverKeys.invites("user-a", 1, "s1");
  const other = serverKeys.detail("user-a", 1, "s2");

  it("keeps the server in the list, marked, and drops its cached details", () => {
    const queryClient = client();
    queryClient.setQueryData(list, [server("s1"), server("s2")]);
    for (const key of [detail, invites, other])
      queryClient.setQueryData(key, {});

    expect(applyServerBlocked(queryClient, "user-a", 1, "s1")).toBe(true);

    expect(queryClient.getQueryData<Server[]>(list)).toEqual([
      server("s1", { blocked: true }),
      server("s2"),
    ]);
    expect(queryClient.getQueryData(detail)).toBeUndefined();
    expect(queryClient.getQueryData(invites)).toBeUndefined();
    expect(queryClient.getQueryData(other)).toEqual({});
  });

  it("ends voice on that server only", () => {
    const queryClient = client();
    queryClient.setQueryData(list, [server("s1"), server("s2")]);
    voice.state = { status: "joined", serverId: "s2" };
    applyServerBlocked(queryClient, "user-a", 1, "s1");
    expect(voice.leave).not.toHaveBeenCalled();
    voice.state = { status: "joined", serverId: "s1" };
    applyServerBlocked(queryClient, "user-a", 1, "s1");
    expect(voice.leave).toHaveBeenCalledTimes(1);
  });

  it("forgets the calls it knew of there: no frame will end them", () => {
    const queryClient = client();
    queryClient.setQueryData(list, [server("s1"), server("s2")]);
    applyVoiceSnap("s1", [{ u: "ada", c: "lounge", s: true, ls: 1 }]);
    applyVoiceSnap("s2", [{ u: "bo", c: "bar" }]);
    applyVoiceWatches("s1", "lounge", "cy", ["ada"]);

    applyServerBlocked(queryClient, "user-a", 1, "s1");

    const roster = useVoiceRoster.getState();
    expect(Object.keys(roster.byServer)).toEqual(["s2"]);
    expect(roster.byServer.s2).toMatchObject({ bo: { channelId: "bar" } });
    expect(roster.live.s1).toBeUndefined();
    expect(roster.watches.s1).toBeUndefined();
  });

  it("is news only once: a later subscribe's error changes nothing more", () => {
    const queryClient = client();
    queryClient.setQueryData(list, [server("s1")]);
    expect(applyServerBlocked(queryClient, "user-a", 1, "s1")).toBe(true);
    queryClient.setQueryData(detail, {});
    expect(applyServerBlocked(queryClient, "user-a", 1, "s1")).toBe(false);
    // Nothing removed the second time.
    expect(queryClient.getQueryData(detail)).toEqual({});
    expect(queryClient.getQueryData<Server[]>(list)).toEqual([
      server("s1", { blocked: true }),
    ]);
  });
});
