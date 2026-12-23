// A send into the user's own message request counts down what may still
// go at once, not with the next poll; a failed send counts nothing (GEL-97).

import {
  MutationObserver,
  QueryClient,
  QueryObserver,
} from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { login, resetSessionForTests } from "../auth/session.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { listDms } from "../dms/api.ts";
import { dmKeys } from "../dms/queries.ts";
import type { DirectMessage } from "../dms/types.ts";
import { resetPendingMessages } from "./pending.ts";
import { sendMessageOptions } from "./queries.ts";
import type { Message } from "./types.ts";

const user = {
  id: "a",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  email: "a@example.test",
  locale: "de",
  avatar_url: null,
  created_at: "2026-09-28T00:00:00Z",
};
const author = { id: user.id, name: user.name, avatar_url: null };
const sent = (content: string): Message => ({
  id: `server-${content}`,
  content,
  channel_id: "d",
  author,
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
  attachments: [],
  created_at: "2026-09-28T00:00:00Z",
  edited_at: null,
});
const dm = (remaining: number): DirectMessage => ({
  id: "d",
  kind: "dm",
  callable: true,
  created_at: "2026-09-28T00:00:00Z",
  peer: { id: "b", name: "Bo", avatar_url: null },
  request: { incoming: false, remaining },
});
const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

/** The send answers with `send`, the list with `list` (by default never);
 *  the DM's own fetch never answers, so the cache shows what the send left
 *  there. */
function routes(
  send: () => Response,
  list: () => Promise<Response> = () => new Promise<Response>(() => {}),
) {
  vi.stubGlobal(
    "fetch",
    vi.fn((url: RequestInfo | URL, init: RequestInit = {}) => {
      const key = `${init.method ?? "GET"} ${String(url)}`;
      if (key === "POST /api/auth/login")
        return Promise.resolve(json(200, { user, csrf_token: "csrf" }));
      if (key === "POST /api/channels/d/messages")
        return Promise.resolve(send());
      if (key === "GET /api/dms") return list();
      return new Promise<Response>(() => {});
    }),
  );
}

async function signedIn(remaining: number) {
  await login(user.email, "password");
  const client = new QueryClient();
  const generation = scopeGeneration();
  client.setQueryData(dmKeys.detail(user.id, generation, "d"), dm(remaining));
  client.setQueryData(dmKeys.list(user.id, generation), [dm(remaining)]);
  const left = () => ({
    detail: client.getQueryData<DirectMessage>(
      dmKeys.detail(user.id, generation, "d"),
    )?.request?.remaining,
    list: client
      .getQueryData<DirectMessage[]>(dmKeys.list(user.id, generation))
      ?.find((row) => row.id === "d")?.request?.remaining,
  });
  const send = (content: string) =>
    new MutationObserver(client, sendMessageOptions(client, "d", author))
      .mutate({ content })
      .catch(() => undefined);
  /** The list as `useDms` shows it, fresh as of now. */
  const watchList = (rows: DirectMessage[]) => {
    client.setQueryData(dmKeys.list(user.id, generation), rows);
    return new QueryObserver(client, {
      queryKey: dmKeys.list(user.id, generation),
      queryFn: ({ signal }) => listDms(signal),
      staleTime: 60_000,
    }).subscribe(() => {});
  };
  return { left, send, watchList };
}

beforeEach(() => {
  resetSessionForTests();
  resetPendingMessages();
});
afterEach(() => {
  resetSessionForTests();
  resetPendingMessages();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("message request count", () => {
  it("drops by one as soon as the server took the message", async () => {
    routes(() => json(201, sent("hi")));
    const { left, send } = await signedIn(3);
    await send("hi");
    expect(left()).toEqual({ detail: 2, list: 2 });
  });

  it("reaches zero with the last allowed message", async () => {
    routes(() => json(201, sent("last")));
    const { left, send } = await signedIn(1);
    await send("last");
    expect(left()).toEqual({ detail: 0, list: 0 });
  });

  it("keeps the server's count in a list fetched before the answer", async () => {
    routes(
      () => json(201, sent("hi")),
      () => Promise.resolve(json(200, [dm(2)])),
    );
    const { left, send, watchList } = await signedIn(3);
    // The server saved the message, then the list was fetched (a
    // reconnect), then the send's answer came in.
    const stop = watchList([dm(2)]);
    await send("hi");
    await vi.waitFor(() => expect(left()).toEqual({ detail: 2, list: 2 }));
    stop();
  });

  it("stays when the send failed", async () => {
    routes(() => json(429, { error: "rate_limited" }));
    const { left, send } = await signedIn(3);
    await send("hi");
    expect(left()).toEqual({ detail: 3, list: 3 });
  });
});
