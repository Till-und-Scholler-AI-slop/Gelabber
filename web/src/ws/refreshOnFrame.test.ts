import { QueryClient } from "@tanstack/react-query";
import { expect, it, vi } from "vitest";

import { attachBookmarksRefresh } from "../bookmarks/queries.ts";
import { attachNoticeRefresh } from "../notice/queries.ts";
import { attachOperatorRefresh } from "../operator/queries.ts";
import { attachScheduledRefresh } from "../scheduled/queries.ts";

it.each([
  ["saved messages", attachBookmarksRefresh],
  ["the notice", attachNoticeRefresh],
  ["the operator overview", attachOperatorRefresh],
  ["scheduled messages", attachScheduledRefresh],
])("%s: leaves nothing listening once ended", (_name, attach) => {
  const off = { account: vi.fn(), ready: vi.fn(), resync: vi.fn() };
  const stop = attach(
    new QueryClient(),
    { userId: "u1", generation: 1 },
    {
      onAccount: () => off.account,
      onCaughtUp: () => off.ready,
      onResync: () => off.resync,
    },
  );
  stop();
  for (const ended of Object.values(off)) expect(ended).toHaveBeenCalledOnce();
});
