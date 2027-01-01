import type { QueryClient, QueryKey } from "@tanstack/react-query";

import type { Gateway } from "./client.ts";
import type { AccountFrame } from "./protocol.ts";

export type RefreshGateway = Pick<
  Gateway,
  "onAccount" | "onCaughtUp" | "onResync"
>;

/** Reads `queryKey` again on the account frame `op`, and after every
 * (re)connect or resync, which may have missed one. The returned function
 * ends it. */
export function refreshOnFrame(
  client: QueryClient,
  queryKey: QueryKey,
  op: AccountFrame["op"],
  gateway: RefreshGateway,
): () => void {
  const refresh = () => void client.invalidateQueries({ queryKey });
  const off = [
    gateway.onAccount((frame) => {
      if (frame.op === op) refresh();
    }),
    gateway.onCaughtUp(refresh),
    gateway.onResync(refresh),
  ];
  return () => {
    for (const stop of off) stop();
  };
}
