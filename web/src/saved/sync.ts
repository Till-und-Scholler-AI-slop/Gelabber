// Keeps the conversations opened last on this device (GEL-339), and shows
// them after a start before the server has answered and while it cannot.
//
// The query cache stays the one place the app reads: what is stored goes in
// with `dataUpdatedAt` 0, which makes it stale, so every read that would run
// anyway still runs and replaces it. Whatever the cache then holds and the
// account may still see goes back into the store.
//
// Whose store it is follows the session: only the account the server just
// confirmed is read. The accounts that wait here keep theirs, as they keep
// their drafts; every other one is deleted.

import { hashKey, type Query, type QueryClient } from "@tanstack/react-query";

import { ApiError } from "../api/client.ts";
import { noteAccountInUse, waitingAccounts } from "../auth/accountsHere.ts";
import { stampHolds, takeStamp, type ScopeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { blockKeys } from "../blocks/queries.ts";
import type { BlockedUser } from "../blocks/types.ts";
import { dmKeys } from "../dms/queries.ts";
import type { Conversation } from "../dms/types.ts";
import { messageKeys, showSavedCopy } from "../messages/queries.ts";
import { readKey, type ReadState } from "../messages/readState.ts";
import type { MessagePage } from "../messages/types.ts";
import { useInstallation } from "../pwa/install.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import { isSavedCopy } from "./copy.ts";
import { savesConversations, useSavingChoice } from "./preference.ts";
import {
  asDetail,
  asDms,
  asMessages,
  asServers,
  mayKeepMessages,
  savedDetail,
  savedDms,
  savedMessages,
  visibleTo,
  withoutWarning,
} from "./rows.ts";
import {
  clearSaved,
  keepAccounts,
  keepVisible,
  openAccount,
  openedLast,
  saveAccount,
  type SavedMessages,
  type Visible,
} from "./store.ts";

/** Changes are stored at most this often. */
export const STORE_EVERY_MS = 1_000;

/**
 * Deletes what is kept of accounts that are neither in use nor waiting
 * here, once the server said who is signed in.
 */
export async function forgetEndedAccounts(): Promise<void> {
  const { status, user } = useSession.getState();
  if (status === "unknown") return;
  const waiting = waitingAccounts();
  if (user) noteAccountInUse(user.id);
  await keepAccounts(user ? [user.id, ...waiting] : waiting);
}

/** Follows the session and the device's choice for the life of the page. */
export function followSavedConversations(client: QueryClient): () => void {
  let keeper: { stamp: ScopeStamp; stop: () => void } | null = null;
  let stopped = false;
  const settle = () => {
    if (stopped) return;
    if (keeper && !(stampHolds(keeper.stamp) && savesConversations())) {
      keeper.stop();
      keeper = null;
    }
    // Only a switch someone turned off: a tab that never chose shares the
    // database with the installed app.
    if (useSavingChoice.getState().choice === "off") void clearSaved();
    void forgetEndedAccounts();
    const stamp = takeStamp();
    if (!stamp || keeper || !savesConversations()) return;
    keeper = { stamp, stop: keepAccount(client, stamp) };
  };
  // After the change is through: a sign-out also ends the scope the cache
  // belongs to (auth/release.ts).
  const later = () => queueMicrotask(settle);
  const stops = [
    useSession.subscribe((now, before) => {
      if (now.status !== before.status || now.user?.id !== before.user?.id)
        later();
    }),
    useSavingChoice.subscribe(later),
    useInstallation.subscribe((now, before) => {
      if (now.standalone !== before.standalone) later();
    }),
  ];
  later();
  return () => {
    stopped = true;
    for (const stop of stops) stop();
    keeper?.stop();
  };
}

type Pages = { pages: MessagePage[] };

/** Shows what is stored for the account and stores what changes. */
function keepAccount(client: QueryClient, stamp: ScopeStamp): () => void {
  const { userId, generation } = stamp;
  const cache = client.getQueryCache();
  const keys = {
    servers: serverKeys.list(userId, generation),
    dms: dmKeys.list(userId, generation),
    blocks: blockKeys.list(userId, generation),
    readState: readKey(stamp),
  };
  const historyKey = (id: string) =>
    messageKeys.channel(userId, generation, id);
  const detailKey = (id: string) => serverKeys.detail(userId, generation, id);

  // As stored, by channel and by server.
  const messages = new Map<string, SavedMessages>();
  const details = new Map<string, ServerDetail>();
  const opened = new Map<string, number>();
  // What changed since it was stored.
  const changed = {
    servers: false,
    dms: false,
    details: new Set<string>(),
    messages: new Set<string>(),
  };
  let visibleStored = "";
  let writes = Promise.resolve();
  let blocksStored: BlockedUser[] | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  const alive = () => !stopped && stampHolds(stamp);

  const showHistory = (id: string) => {
    const saved = messages.get(id);
    if (saved) showSavedCopy(client, stamp, id, saved);
  };
  // The lists that show what is stored.
  const savedLists = new Set<string>();
  const showList = (queryKey: readonly unknown[], rows: unknown) => {
    if (rows === undefined || client.getQueryData(queryKey) !== undefined)
      return;
    client.setQueryData(queryKey, rows, { updatedAt: 0 });
    savedLists.add(hashKey(queryKey));
  };
  /** A change written into a saved list, say a new message, does not make
   * the server's answer of it. */
  const keepSaved = (query: Query, manual: boolean) => {
    if (!savedLists.has(query.queryHash)) return;
    if (!manual) savedLists.delete(query.queryHash);
    else if (!isSavedCopy(query.state))
      query.setData(query.state.data, { updatedAt: 0, manual: true });
  };

  /** The answer of the server; not what this device kept, nor nothing. */
  const confirmed = <T>(queryKey: readonly unknown[]): T | undefined => {
    const state = client.getQueryState<T>(queryKey);
    return state && !isSavedCopy(state) ? state.data : undefined;
  };

  const forget = (id: string) => {
    messages.delete(id);
    opened.delete(id);
    const query = cache.find({ queryKey: historyKey(id), exact: true });
    if (!query || !isSavedCopy(query.state)) return;
    if (query.getObserversCount() === 0) cache.remove(query);
    else
      query.setState({
        data: undefined,
        status: query.state.error ? "error" : "pending",
      });
  };

  const store = () => {
    clearTimeout(timer);
    timer = undefined;
    if (!alive()) return;
    const servers = confirmed<Server[]>(keys.servers);
    const dms = confirmed<Conversation[]>(keys.dms);
    const readState = confirmed<ReadState[]>(keys.readState);
    const blocks = confirmed<BlockedUser[]>(keys.blocks);
    // Not known yet what the account may keep: their answers come back here.
    if (!servers || !dms || !readState || !blocks) return;
    // The page's, which live changes reach, before the stored one.
    const detailOf = (id: string) =>
      client.getQueryData<ServerDetail>(detailKey(id)) ?? details.get(id);
    const visible = visibleTo(
      servers,
      readState.filter((row) => mayKeepMessages(row, servers, detailOf)),
      [...dms, ...unlistedDms(client, stamp, dms)],
    );

    for (const id of [...messages.keys()])
      if (!visible.channels.has(id)) forget(id);
    for (const id of [...details.keys()])
      if (!visible.servers.has(id)) details.delete(id);

    if (blocksStored !== blocks) {
      blocksStored = blocks;
      changed.dms = true;
      for (const id of messages.keys()) changed.messages.add(id);
    }
    const blocked = new Set(blocks.map((row) => row.id));
    const change = {
      details: new Map<string, ServerDetail>(),
      messages: new Map<string, SavedMessages>(),
      opened: new Map<string, number>(),
    };
    for (const id of changed.messages) {
      // Stays noted: its server's channels may still be on their way.
      if (!visible.channels.has(id)) continue;
      changed.messages.delete(id);
      const state = client.getQueryState<Pages>(historyKey(id));
      const at = opened.get(id);
      if (!state?.data || at === undefined) continue;
      const saved = savedMessages(
        state.data.pages,
        !isSavedCopy(state) && !state.isInvalidated,
        messages.get(id),
        blocked,
      );
      if (!saved) continue;
      messages.set(id, saved);
      change.messages.set(id, saved);
      change.opened.set(id, at);
    }
    const stored = new Map([...opened].filter(([id]) => messages.has(id)));
    const kept = openedLast(stored);
    for (const id of stored.keys()) if (!kept.has(id)) forget(id);

    for (const id of visible.servers) {
      const detail = confirmed<ServerDetail>(detailKey(id));
      if (!detail || detail.saved) continue;
      if (
        !changed.details.has(id) &&
        !detail.channels.some((channel) => change.messages.has(channel.id))
      )
        continue;
      const saved = savedDetail(detail, messages, userId);
      details.set(id, saved);
      change.details.set(id, saved);
    }

    const pruned = visibleKey(visible) !== visibleStored;
    visibleStored = visibleKey(visible);
    const write = {
      ...change,
      servers: changed.servers ? servers : undefined,
      dms:
        changed.dms || change.messages.size > 0
          ? savedDms(dms, messages, blocked)
          : undefined,
    };
    changed.servers = false;
    changed.dms = false;
    changed.details.clear();
    // One after the other: a write from before must not bring back what the
    // next deletes.
    writes = writes.then(async () => {
      if (pruned) await keepVisible(userId, visible);
      if (
        write.servers ||
        write.dms ||
        write.details.size > 0 ||
        write.messages.size > 0
      )
        await saveAccount(userId, write);
    });
  };
  const storeSoon = () => {
    timer ??= setTimeout(store, STORE_EVERY_MS);
  };
  const storeNow = () => {
    if (timer !== undefined && document.visibilityState === "hidden") store();
  };

  /** Notes a change of `query`, if it is one that is stored. */
  const note = (query: Query) => {
    const [, , , area, first, second] = query.queryKey as string[];
    if (area === "messages") changed.messages.add(first!);
    else if (area === "servers" && first === "detail")
      changed.details.add(second!);
    else if (area === "servers" && first === "list") changed.servers = true;
    else if (area === "dms") changed.dms = true;
    else if (area !== "unread" && area !== "blocks") return;
    storeSoon();
  };

  /** Someone opened what `query` reads. */
  const open = (query: Query) => {
    const [, , , area, first, second] = query.queryKey as string[];
    if (area === "messages") {
      opened.set(first!, Date.now());
      showHistory(first!);
      note(query);
    } else if (area === "servers" && first === "detail")
      showList(query.queryKey, details.get(second!));
  };

  let unsubscribe = () => {};
  void openAccount(userId).then((account) => {
    if (!account || !alive()) return;
    for (const [id, value] of account.details) {
      const detail = asDetail(value);
      if (detail) details.set(id, detail);
    }
    const warned = (id: string) =>
      [...details.values()].some((row) => withoutWarning(row, id) === false);
    for (const [id, value] of account.messages) {
      const saved = asMessages(value);
      if (!saved || warned(id)) continue;
      messages.set(id, saved);
      opened.set(id, account.opened.get(id) ?? 0);
      showHistory(id);
    }
    showList(keys.servers, asServers(account.servers));
    showList(keys.dms, asDms(account.dms));

    const mine = (query: Query) =>
      query.queryKey[0] === "user" &&
      query.queryKey[1] === userId &&
      query.queryKey[2] === generation;
    unsubscribe = cache.subscribe((event) => {
      const { query } = event;
      if (!mine(query) || !alive()) return;
      if (event.type === "observerAdded") {
        if (event.observer.options.enabled !== false) open(query);
      } else if (event.type === "updated") {
        if (event.action.type === "success") {
          keepSaved(query, event.action.manual === true);
          note(query);
        } else if (event.action.type === "error" && isHistory(query))
          dropRefused(query);
      } else if (event.type === "removed" && isHistory(query)) {
        // Unused for a while: the stored copy takes its place, so that edits
        // and deletions go on reaching it.
        queueMicrotask(() => {
          if (alive()) showHistory(String(query.queryKey[4]));
        });
      }
    });
    // What the page read while the database opened.
    for (const query of cache.findAll({ predicate: mine })) {
      if (query.isActive()) open(query);
      if (query.state.data !== undefined) note(query);
    }
  });

  /** The server says the conversation is not there for this account. */
  const dropRefused = (query: Query) => {
    const { error } = query.state;
    if (
      error instanceof ApiError &&
      ["not_found", "forbidden", "server_blocked"].includes(error.code)
    ) {
      forget(String(query.queryKey[4]));
      visibleStored = "";
      storeSoon();
    }
  };

  document.addEventListener("visibilitychange", storeNow);
  return () => {
    stopped = true;
    clearTimeout(timer);
    unsubscribe();
    document.removeEventListener("visibilitychange", storeNow);
  };
}

const isHistory = (query: Query) => query.queryKey[3] === "messages";

/** The open direct messages the list leaves out: closed ones. */
function unlistedDms(
  client: QueryClient,
  { userId, generation }: ScopeStamp,
  listed: readonly Conversation[],
): Conversation[] {
  return client
    .getQueriesData<Conversation>({
      queryKey: [...dmKeys.all(userId, generation), "detail"],
    })
    .flatMap(([, dm]) => (dm ? [dm] : []))
    .filter((dm) => !listed.some((row) => row.id === dm.id));
}

const visibleKey = ({ servers, channels }: Visible) =>
  JSON.stringify([[...servers].sort(), [...channels].sort()]);
