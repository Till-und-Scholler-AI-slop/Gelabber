// GEL-339: what this device keeps of an account's conversations, in the
// browser's own IndexedDB: how much, whose, until when, and that the cache
// shows it before the server answers.
import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { keepAccountsHere, noteAccountInUse } from "../auth/accountsHere.ts";
import { nextScopeGeneration, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { blockKeys } from "../blocks/queries.ts";
import { applyDmMessageCreated, dmKeys } from "../dms/queries.ts";
import type { Conversation } from "../dms/types.ts";
import {
  applyMessageDeleted,
  applyMessageEdited,
  messageKeys,
  messageQueryOptions,
} from "../messages/queries.ts";
import { readKey, type ReadState } from "../messages/readState.ts";
import type { Message } from "../messages/types.ts";
import { useInstallation } from "../pwa/install.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Channel, Server, ServerDetail } from "../servers/types.ts";
import { isSavedCopy } from "./copy.ts";
import {
  chooseSaving,
  savesConversations,
  useSavingChoice,
} from "./preference.ts";
import {
  clearSaved,
  keepAccounts,
  openAccount,
  saveAccount,
  SAVED_FOR_MS,
  type SavedMessages,
} from "./store.ts";
import { followSavedConversations } from "./sync.ts";

const message = (channel: string, n: number, by = "bea"): Message => ({
  id: `${channel}-m${n}`,
  channel_id: channel,
  author: { id: by, name: by, avatar_url: null },
  content: `Nachricht ${n}`,
  created_at: new Date(Date.UTC(2026, 10, 1, 8, n)).toISOString(),
  created_order: n,
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: n,
});
const history = (channel: string, count: number): SavedMessages => ({
  messages: Array.from({ length: count }, (_, n) => message(channel, n + 1)),
  has_more: false,
});
const saveHistories = (
  userId: string,
  histories: Record<string, { rows: SavedMessages; opened: number }>,
  now?: number,
) =>
  saveAccount(
    userId,
    {
      details: new Map(),
      messages: new Map(
        Object.entries(histories).map(([id, { rows }]) => [id, rows]),
      ),
      opened: new Map(
        Object.entries(histories).map(([id, { opened }]) => [id, opened]),
      ),
    },
    now,
  );
const stored = async (userId: string) => {
  const account = await openAccount(userId);
  return new Map(
    [...account!.messages].map(([id, saved]) => [
      id,
      (saved as SavedMessages).messages.map((row) => row.content),
    ]),
  );
};

beforeEach(async () => {
  localStorage.clear();
  await clearSaved();
});

describe("the store", () => {
  it("keeps the last 50 messages of the 20 conversations opened last", async () => {
    await openAccount("ada");
    for (let n = 1; n <= 21; n++)
      await saveHistories("ada", {
        [`c${n}`]: { rows: history(`c${n}`, 60), opened: n },
      });
    const conversations = await stored("ada");
    expect(conversations.size).toBe(20);
    expect(conversations.has("c1")).toBe(false);
    expect(conversations.get("c2")).toHaveLength(50);
    expect(conversations.get("c2")![0]).toBe("Nachricht 11");
  });

  it("gives an account only its own, and deletes the others", async () => {
    await openAccount("ada");
    await openAccount("ben");
    await saveHistories("ada", { c1: { rows: history("c1", 1), opened: 1 } });
    expect((await stored("ben")).size).toBe(0);
    await keepAccounts(["ben"]);
    expect((await stored("ada")).size).toBe(0);
  });

  it("deletes an account not used for 30 days", async () => {
    await openAccount("ada", 0);
    await saveHistories(
      "ada",
      { c1: { rows: history("c1", 1), opened: 1 } },
      0,
    );
    await keepAccounts(["ada"], SAVED_FOR_MS - 1);
    expect((await stored("ada")).size).toBe(1);
    await keepAccounts(["ada"], Date.now() + SAVED_FOR_MS);
    expect((await stored("ada")).size).toBe(0);
  });

  it("deletes the messages of a conversation not opened for 30 days", async () => {
    await openAccount("ada");
    await saveAccount("ada", {
      dms: [
        { id: "old", kind: "dm", last_message: { id: "m1" } },
        { id: "new", kind: "dm", last_message: { id: "m2" } },
      ] as unknown as Conversation[],
      details: new Map(),
      messages: new Map([
        ["old", history("old", 1)],
        ["new", history("new", 1)],
      ]),
      opened: new Map([
        ["old", Date.now() - SAVED_FOR_MS],
        ["new", Date.now() - SAVED_FOR_MS + 60_000],
      ]),
    });
    await keepAccounts(["ada"]);
    const account = (await openAccount("ada"))!;
    expect([...account.messages.keys()]).toEqual(["new"]);
    expect(account.dms).toEqual([
      { id: "old", kind: "dm" },
      { id: "new", kind: "dm", last_message: { id: "m2" } },
    ]);
  });

  it("drops a write that comes after the account was deleted", async () => {
    await openAccount("ada");
    await clearSaved();
    await saveHistories("ada", { c1: { rows: history("c1", 1), opened: 1 } });
    expect((await stored("ada")).size).toBe(0);
  });

  it("deletes what another version of the app stored, and goes on", async () => {
    await openAccount("ada");
    await saveHistories("ada", { c1: { rows: history("c1", 1), opened: 1 } });
    const newer = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open("gelabber-saved", 9);
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    newer.close();
    expect((await stored("ada")).size).toBe(0);
    await saveHistories("ada", { c2: { rows: history("c2", 1), opened: 1 } });
    expect([...(await stored("ada")).keys()]).toEqual(["c2"]);
  });
});

describe("an account's conversations", () => {
  const person = (id: string): User => ({
    id,
    email: `${id}@example.com`,
    name: id,
    username: id,
    username_chosen: true,
    avatar_url: null,
    created_at: "2026-01-01T00:00:00.000Z",
    locale: "de",
  });
  const read = (channel: string, server: string | null): ReadState => ({
    channel_id: channel,
    server_id: server,
    read_message_id: null,
    read_at: null,
    read_order: null,
    membership_at: "2026-01-01T00:00:00.000Z",
    latest_order: null,
    unread_count: 0,
    mention_count: 0,
    suppress_everyone: false,
    content_hidden: false,
  });
  const dm = (id: string, more: object = {}): Conversation => ({
    id,
    kind: "dm",
    callable: true,
    created_at: "2026-01-01T00:00:00.000Z",
    peer: { id: "bea", name: "Bea", avatar_url: null } as never,
    ...more,
  });
  const lounge = { id: "s1", name: "Lounge", blocked: false } as Server;

  /** The lounge with these channels, `more` over it. */
  const loungeWith = (
    channels: Partial<Channel>[],
    more: Partial<ServerDetail> = {},
  ): ServerDetail => ({
    ...lounge,
    owner_id: "bea",
    icon_url: null,
    banner_url: null,
    description: "",
    created_at: "2026-01-01T00:00:00.000Z",
    role: "member",
    permissions: [],
    member_permissions: [],
    timeout_until: null,
    waiting_until: null,
    joins_pause: null,
    default_notify_level: "all",
    afk_channel_id: null,
    afk_timeout_s: 300,
    system_channel_id: null,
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
    categories: [],
    channels: channels.map((channel) => ({
      id: "c1",
      server_id: "s1",
      category_id: null,
      name: "allgemein",
      kind: "text",
      created_at: "2026-01-01T00:00:00.000Z",
      limited: false,
      role_ids: [],
      user_limit: null,
      audio_quality: "standard",
      topic: null,
      content_warning: null,
      ...channel,
    })),
    members: [],
    roles: [],
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    channel_notices: [],
    forums: true,
    rules: null,
    ...more,
  });

  let client: QueryClient;
  let stop = () => {};
  /** What the server answers for a history; none: it never does. */
  let answers: Record<string, SavedMessages>;
  /** What it answers for the lounge, in the list and on its own. */
  let detail: ServerDetail;

  /** As auth/session.ts: the answer of the server about the session. */
  const session = (id: string | null) => {
    useSession.setState(
      id
        ? { status: "authenticated", user: person(id) }
        : { status: "anonymous", user: null },
    );
    nextScopeGeneration();
  };
  const start = () => {
    client = new QueryClient();
    stop = followSavedConversations(client);
  };
  /** The page is loaded again: nothing is known, the device's data stays. */
  const reload = () => {
    stop();
    client.clear();
    useSession.setState({ status: "unknown", user: null });
    start();
  };
  /** The server answers the lists the shell reads after a start. */
  const lists = async (
    readState: ReadState[],
    dms: Conversation[] = [],
    blocked: string[] = [],
  ) => {
    const { userId, generation } = takeStamp()!;
    const answer = (queryKey: readonly unknown[], rows: unknown[]) =>
      client.fetchQuery({ queryKey, queryFn: () => rows });
    await Promise.all([
      answer(serverKeys.list(userId, generation), [
        { ...lounge, adult: detail.adult },
      ]),
      client.fetchQuery({
        queryKey: serverKeys.detail(userId, generation, "s1"),
        queryFn: () => detail,
      }),
      answer(dmKeys.list(userId, generation), dms),
      answer(
        blockKeys.list(userId, generation),
        blocked.map((id) => ({ id })),
      ),
      answer(readKey({ userId, generation }), readState),
    ]);
  };
  const open = (channel: string) => {
    const { userId, generation } = takeStamp()!;
    const query = client.getQueryCache().build(client, {
      ...messageQueryOptions(client, userId, generation, channel),
    } as never);
    const observer = { options: {}, onQueryUpdate: () => {} } as never;
    query.addObserver(observer);
    const rows = answers[channel];
    if (rows)
      client.setQueryData(messageKeys.channel(userId, generation, channel), {
        pages: [rows],
        pageParams: [undefined],
      });
  };
  const shown = (channel: string) => {
    const { userId, generation } = takeStamp()!;
    const state = client.getQueryState<{ pages: SavedMessages[] }>(
      messageKeys.channel(userId, generation, channel),
    );
    return state?.data
      ? {
          saved: isSavedCopy(state),
          rows: state.data.pages.flatMap((page) =>
            page.messages.map((row) => row.content),
          ),
        }
      : null;
  };

  beforeEach(() => {
    answers = { c1: history("c1", 2), d1: history("d1", 2) };
    detail = loungeWith([{ id: "c1" }]);
    useSavingChoice.setState({ choice: "on" });
    start();
  });
  afterEach(() => {
    stop();
    client.clear();
    useSession.setState({ status: "unknown", user: null });
    useSavingChoice.setState({ choice: null });
  });

  /** What is stored once the app went to the background, which stores at once
   * what waits. */
  const storedNow = (userId: string) => {
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    vi.restoreAllMocks();
    return stored(userId);
  };

  /** Ada read c1 (a channel) and d1 (a direct message), and both are kept. */
  const adaRead = async () => {
    session("ada");
    await lists([read("c1", "s1"), read("d1", null)], [dm("d1")]);
    open("c1");
    open("d1");
    await expect
      .poll(async () => [...(await storedNow("ada")).keys()].sort(), {})
      .toEqual(["c1", "d1"]);
  };

  it("shows them after a start before the server answers", async () => {
    await adaRead();
    reload();
    expect(takeStamp()).toBeUndefined();
    session("ada");
    await expect
      .poll(() => shown("c1"))
      .toEqual({ saved: true, rows: ["Nachricht 1", "Nachricht 2"] });
    const { userId, generation } = takeStamp()!;
    expect(
      client.getQueryData<Conversation[]>(dmKeys.list(userId, generation)),
    ).toMatchObject([{ id: "d1" }]);
  });

  // Taken for the server's, a list without the rows left out would say they
  // are gone.
  it("still counts a list as saved after a live change to it", async () => {
    await adaRead();
    reload();
    session("ada");
    await expect.poll(() => shown("c1")).not.toBeNull();
    const { userId, generation } = takeStamp()!;
    const key = dmKeys.list(userId, generation);
    applyDmMessageCreated(client, userId, generation, "d1", message("d1", 3));
    const changed = client.getQueryState<Conversation[]>(key)!;
    expect(changed.data?.[0]?.last_message?.id).toBe("d1-m3");
    expect(isSavedCopy(changed)).toBe(true);
    await lists([read("d1", null)], [dm("d1")]);
    applyDmMessageCreated(client, userId, generation, "d1", message("d1", 3));
    expect(isSavedCopy(client.getQueryState(key)!)).toBe(false);
  });

  it("takes over an edit and a deletion of a conversation nobody opened", async () => {
    await adaRead();
    reload();
    session("ada");
    await expect.poll(() => shown("c1")).not.toBeNull();
    await lists([read("c1", "s1"), read("d1", null)], [dm("d1")]);
    const { userId, generation } = takeStamp()!;
    applyMessageDeleted(client, userId, generation, "c1", "c1-m1");
    applyMessageEdited(client, userId, generation, "c1", {
      ...message("c1", 2),
      content: "Geändert",
      revision: 9,
    });
    await expect
      .poll(async () => (await storedNow("ada")).get("c1"))
      .toEqual(["Geändert"]);
  });

  it("deletes what the server no longer lists, and a newly blocked person's", async () => {
    await adaRead();
    reload();
    session("ada");
    await expect.poll(() => shown("c1")).not.toBeNull();
    await lists([read("d1", null)], [dm("d1", { blocked: true })], ["bea"]);
    await expect.poll(async () => (await storedNow("ada")).size).toBe(0);
    expect(shown("c1")).toBeNull();
  });

  it("stores no message request and nothing a blocked person wrote", async () => {
    answers["c1"] = {
      messages: [message("c1", 1, "cem"), message("c1", 2)],
      has_more: false,
    };
    session("ada");
    await lists(
      [read("c1", "s1"), read("d1", null)],
      [dm("d1", { request: { incoming: false, remaining: 1 } })],
      ["cem"],
    );
    open("d1");
    open("c1");
    await expect
      .poll(async () => [...(await storedNow("ada"))])
      .toEqual([["c1", ["Nachricht 2"]]]);
  });

  // Confirmed notices: none is left in `channel_notices` or `adult_notice`.
  const warnings: [string, () => ServerDetail][] = [
    [
      "a channel marked as Spoiler",
      () => loungeWith([{ id: "c1", content_warning: "spoiler" }]),
    ],
    [
      "an 18+ channel",
      () => loungeWith([{ id: "c1", content_warning: "adult" }]),
    ],
    [
      "a channel of an 18+ server",
      () => loungeWith([{ id: "c1" }], { adult: true }),
    ],
  ];

  it.each(warnings)("stores no message of %s", async (_what, marked) => {
    detail = marked();
    session("ada");
    await lists([read("c1", "s1"), read("d1", null)], [dm("d1")]);
    open("c1");
    open("d1");
    await expect
      .poll(async () => [...(await storedNow("ada")).keys()])
      .toEqual(["d1"]);
    expect(shown("c1")?.rows).toHaveLength(2);
  });

  it("stores no message of a post in a marked forum", async () => {
    answers = { p1: history("p1", 1), p2: history("p2", 1) };
    detail = loungeWith([
      { id: "f1", kind: "forum", content_warning: "spoiler" },
      { id: "f2", kind: "forum" },
    ]);
    session("ada");
    await lists([
      { ...read("p1", "s1"), forum_id: "f1" },
      { ...read("p2", "s1"), forum_id: "f2" },
    ]);
    open("p1");
    open("p2");
    await expect
      .poll(async () => [...(await storedNow("ada")).keys()])
      .toEqual(["p2"]);
  });

  it("stores a channel only once its server's channels are known", async () => {
    session("ada");
    const rows = [read("c1", "s1"), read("d1", null)];
    await lists(rows, [dm("d1")]);
    const { userId, generation } = takeStamp()!;
    client.removeQueries({
      queryKey: serverKeys.detail(userId, generation, "s1"),
    });
    open("c1");
    open("d1");
    await expect
      .poll(async () => [...(await storedNow("ada")).keys()])
      .toEqual(["d1"]);
    await lists(rows, [dm("d1")]);
    await expect
      .poll(async () => [...(await storedNow("ada")).keys()].sort())
      .toEqual(["c1", "d1"]);
  });

  it.each(warnings)(
    "deletes what it kept of what became %s",
    async (_what, marked) => {
      await adaRead();
      reload();
      session("ada");
      await expect.poll(() => shown("c1")).not.toBeNull();
      detail = marked();
      await lists([read("c1", "s1"), read("d1", null)], [dm("d1")]);
      await expect
        .poll(async () => [...(await storedNow("ada")).keys()])
        .toEqual(["d1"]);
      expect(shown("c1")).toBeNull();
    },
  );

  // The app may not read the server's channels in this run.
  it("deletes them when only the read state tells of the warning", async () => {
    await adaRead();
    reload();
    session("ada");
    await expect.poll(() => shown("c1")).not.toBeNull();
    await lists(
      [{ ...read("c1", "s1"), content_hidden: true }, read("d1", null)],
      [dm("d1")],
    );
    await expect
      .poll(async () => [...(await storedNow("ada")).keys()])
      .toEqual(["d1"]);
  });

  it.each(warnings)(
    "shows no stored message of %s after a start",
    async (_what, marked) => {
      await openAccount("ada");
      await saveAccount("ada", {
        details: new Map([["s1", marked()]]),
        messages: new Map([
          ["c1", history("c1", 1)],
          ["d1", history("d1", 1)],
        ]),
        opened: new Map([
          ["c1", Date.now()],
          ["d1", Date.now()],
        ]),
      });
      answers = {};
      session("ada");
      open("c1");
      await expect.poll(() => shown("d1")).not.toBeNull();
      expect(shown("c1")).toBeNull();
    },
  );

  it("deletes at the start what nobody opened for 30 days", async () => {
    await openAccount("ada");
    await saveHistories("ada", {
      c1: { rows: history("c1", 1), opened: Date.now() - SAVED_FOR_MS },
      d1: { rows: history("d1", 1), opened: Date.now() - SAVED_FOR_MS / 2 },
    });
    session("ada");
    await expect.poll(() => shown("d1")).not.toBeNull();
    expect(shown("c1")).toBeNull();
    expect([...(await stored("ada")).keys()]).toEqual(["d1"]);
  });

  it.each([
    ["signs out", () => keepAccountsHere([])],
    // `accountsHere` lists the account in use too.
    ["loses its session", () => keepAccountsHere(["ada"])],
  ])("deletes them when the account %s", async (_how, before) => {
    await adaRead();
    before();
    session(null);
    await expect.poll(async () => (await storedNow("ada")).size).toBe(0);
  });

  it("deletes them when the session ended while the app was closed", async () => {
    await adaRead();
    keepAccountsHere(["ada"]);
    reload();
    session(null);
    await expect.poll(async () => (await storedNow("ada")).size).toBe(0);
  });

  it("keeps a waiting account's, and shows them to nobody else", async () => {
    await adaRead();
    keepAccountsHere(["ada"]);
    noteAccountInUse(null);
    session("ben");
    await vi.waitFor(async () =>
      expect(localStorage.getItem("gelabber:account-in-use")).toBe("ben"),
    );
    expect((await stored("ben")).size).toBe(0);
    expect(shown("c1")).toBeNull();
    expect((await storedNow("ada")).size).toBe(2);
  });

  it("deletes everything at once when the switch goes off", async () => {
    await adaRead();
    chooseSaving(false);
    await expect.poll(async () => (await storedNow("ada")).size).toBe(0);
  });

  it("is on in the installed app and off in a tab until someone chooses", () => {
    useSavingChoice.setState({ choice: null });
    useInstallation.setState({ standalone: false });
    expect(savesConversations()).toBe(false);
    useInstallation.setState({ standalone: true });
    expect(savesConversations()).toBe(true);
    chooseSaving(false);
    expect(savesConversations()).toBe(false);
    useInstallation.setState({ standalone: false });
  });
});
