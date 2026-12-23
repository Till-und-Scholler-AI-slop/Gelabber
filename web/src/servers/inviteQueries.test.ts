import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

import type { Invite } from "./types.ts";

const listInvites = vi.hoisted(() => vi.fn());
vi.mock("./api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api.ts")>()),
  listInvites,
}));

import { invitesQuery, serverKeys } from "./queries.ts";

const link = (uses: number): Invite => ({
  code: "abcdefghjkmn",
  server_id: "s1",
  created_by: "u1",
  created_at: "2026-12-01T12:00:00Z",
  expires_at: null,
  max_uses: null,
  uses,
  creator_name: "Lena",
  creator_avatar_url: null,
  role_ids: [],
  admits_directly: false,
});

describe("the invite list", () => {
  it("reads the list again when the section opens", async () => {
    const client = new QueryClient();
    // Fetched a moment ago: fresh for the cache's staleTime.
    client.setQueryData(serverKeys.invites("u1", 1, "s1"), [link(0)]);
    listInvites.mockResolvedValue([link(1)]);
    const observer = new QueryObserver(client, invitesQuery("u1", 1, "s1"));
    const stop = observer.subscribe(() => {});
    try {
      await vi.waitFor(() => {
        expect(listInvites).toHaveBeenCalledOnce();
        expect(observer.getCurrentResult().data).toEqual([link(1)]);
      });
    } finally {
      stop();
      client.clear();
    }
  });
});
