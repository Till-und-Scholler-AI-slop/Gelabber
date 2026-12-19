import { QueryClient, type InfiniteData } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { takeStamp } from "../auth/scope.ts";
import { login, resetSessionForTests } from "../auth/session.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { displayedPoll, vote } from "./polls.ts";
import { applyChannelEvent, messageQueryOptions } from "./queries.ts";
import type { Message, MessagePage, Poll } from "./types.ts";

const user = {
  id: "me",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  email: "ada@test.invalid",
  locale: "de",
  avatar_url: null,
  created_at: "2026-10-05T00:00:00Z",
};
type PollMessage = Message & { poll: Poll };

/** The poll at `revision`, where Bob chose `bob` and the reader `mine`;
 *  without `mine`, as an event for everyone has it. */
function at(revision: number, bob: number, mine?: number[]): PollMessage {
  return {
    id: "one",
    channel_id: "chat",
    revision,
    content: "Pizza?",
    reactions: [],
    author: { id: "bob", name: "Bob", avatar_url: null },
    created_at: "2026-10-05T00:00:00Z",
    edited_at: null,
    mentions: [],
    mention_everyone: false,
    attachments: [],
    poll: {
      answers: ["Ja", "Nein", "Egal"].map((text, index) => ({
        text,
        votes: (index === bob ? 1 : 0) + ((mine ?? []).includes(index) ? 1 : 0),
      })),
      multiple: false,
      voters: 1 + Math.sign(mine?.length ?? 0),
      ends_at: "2999-01-01T00:00:00Z",
      ended_at: null,
      ...(mine ? { mine } : {}),
    },
  };
}
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

let client: QueryClient;
/** The requests for a vote, each waiting for its answer. */
let votes: { what: string; answer: (response: Response) => void }[];
let page: PollMessage;

function options() {
  const stamp = takeStamp()!;
  return messageQueryOptions(client, stamp.userId, stamp.generation, "chat");
}
const cached = () =>
  client.getQueryData<InfiniteData<MessagePage>>(options().queryKey)!.pages[0]!
    .messages[0] as PollMessage;
function edited(message: Message) {
  const stamp = takeStamp()!;
  applyChannelEvent(client, stamp.userId, stamp.generation, {
    t: "e",
    c: "chat",
    i: message.id,
    r: message.revision,
    d: message,
  });
}
const requests = () => votes.map(({ what }) => what);
const asked = (count: number) =>
  vi.waitFor(() => expect(votes).toHaveLength(count));

beforeEach(async () => {
  resetSessionForTests();
  clearToasts();
  votes = [];
  page = at(1, 0, []);
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const url = String(input);
      if (url.includes("/auth/login"))
        return Promise.resolve(json({ user, csrf_token: "csrf" }));
      const index = /\/poll\/votes\/(\d+)$/.exec(url)?.[1];
      if (index === undefined)
        return Promise.resolve(json({ messages: [page], has_more: false }));
      return new Promise<Response>((answer) => {
        votes.push({ what: `${init.method} ${index}`, answer });
      });
    }),
  );
  await login(user.email, "password");
  await client.fetchInfiniteQuery(options());
});
afterEach(() => {
  client.clear();
  resetSessionForTests();
  vi.unstubAllGlobals();
});

describe("the reader's own votes in what the server sends", () => {
  it("stay when an event does not say them, whichever comes first", () => {
    edited(at(2, 0, [1]));
    edited(at(3, 2));
    expect(cached().revision).toBe(3);
    expect(cached().poll.mine).toEqual([1]);
    // The answer to my last vote comes after a newer event for everyone.
    edited(at(5, 0));
    edited(at(4, 0, [2]));
    expect(cached().revision).toBe(5);
    expect(cached().poll.mine).toEqual([2]);
    // What was known before it does not come back.
    edited(at(3, 2, [1]));
    expect(cached().poll.mine).toEqual([2]);
    edited(at(6, 0, []));
    expect(cached().poll.mine).toEqual([]);
  });
});

describe("voting", () => {
  it("sends what the last click wants, one request at a time", async () => {
    vote(client, cached(), 0);
    vote(client, cached(), 1);
    vote(client, cached(), 2);
    expect(requests()).toEqual(["PUT 0"]);
    votes[0]!.answer(json(at(2, 0, [0])));
    await asked(2);
    expect(votes[1]!.what).toBe("PUT 2");
    // The same answer again takes the vote back.
    vote(client, cached(), 2);
    votes[1]!.answer(json(at(3, 0, [2])));
    await asked(3);
    expect(votes[2]!.what).toBe("DELETE 2");
    votes[2]!.answer(json(at(4, 0, [])));
    await vi.waitFor(() => expect(cached().revision).toBe(4));
    expect(cached().poll.mine).toEqual([]);
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("keeps the server's counts and says so when a vote fails", async () => {
    vote(client, cached(), 1);
    votes[0]!.answer(
      json({ error: "validation_failed", fields: { poll: "ended" } }, 422),
    );
    await vi.waitFor(() =>
      expect(useToasts.getState().toasts.map(({ message }) => message)).toEqual(
        ["Deine Stimme wurde nicht gespeichert. Diese Umfrage ist beendet."],
      ),
    );
    expect(cached().poll).toEqual(page.poll);
    // Nothing is left over: the next click is a vote of its own.
    vote(client, cached(), 1);
    await asked(2);
    expect(votes[1]!.what).toBe("PUT 1");
  });

  it("counts people, not votes, in what it shows at once", () => {
    const { poll } = at(1, 0, [1]);
    const shown = (mine: number[]) => {
      const { voters, answers } = displayedPoll(poll, mine);
      return [voters, ...answers.map(({ votes }) => votes)];
    };
    expect(shown([1])).toEqual([2, 1, 1, 0]);
    expect(shown([1, 2])).toEqual([2, 1, 1, 1]);
    expect(shown([])).toEqual([1, 1, 0, 0]);
  });
});
