// The database behind the conversations a device keeps (GEL-339): for each
// account its server list, conversation list, servers' channels and the
// newest messages of the conversations opened last. sync.ts fills and reads
// it.
//
// Clearing an account wins over a write that is still on its way, in this
// window or another: a write needs the account's row, which only
// `openAccount` makes. Without IndexedDB, or with a full or broken one,
// nothing is kept and nobody is told.

import type { Conversation } from "../dms/types.ts";
import { answer, deviceDatabase } from "../lib/database.ts";
import type { Message } from "../messages/types.ts";
import type { Server, ServerDetail } from "../servers/types.ts";

export const SAVED_CONVERSATIONS_MAX = 20;
export const SAVED_MESSAGES_MAX = 50;
/** An account not used on this device for this long is deleted from it, and
 * so are the messages of a conversation not opened for as long. */
export const SAVED_FOR_MS = 30 * 24 * 60 * 60 * 1000;

const inStore = deviceDatabase("gelabber-saved", 1, {
  accounts: { keyPath: "id" },
  records: undefined,
});

/** The newest messages of a conversation, oldest first. */
export type SavedMessages = { messages: Message[]; has_more: boolean };

/** An account as stored; sync.ts checks each part before it is shown. */
export type SavedAccount = {
  servers: unknown;
  dms: unknown;
  /** By server id. */
  details: Map<string, unknown>;
  /** By channel id. */
  messages: Map<string, unknown>;
  /** When each of `messages` was last opened. */
  opened: Map<string, number>;
};

export type SavedChange = {
  servers?: Server[];
  dms?: Conversation[];
  details: ReadonlyMap<string, ServerDetail>;
  messages: ReadonlyMap<string, SavedMessages>;
  opened: ReadonlyMap<string, number>;
};

/** What the account can still see, and of its channels only those whose
 * messages may be kept. */
export type Visible = {
  servers: ReadonlySet<string>;
  channels: ReadonlySet<string>;
};

type AccountRow = {
  id: string;
  usedAt: number;
  opened: Map<string, number>;
};
type Kind = "servers" | "dms" | "detail" | "messages";

/** The conversations to keep, of those opened at these times. */
export function openedLast(opened: ReadonlyMap<string, number>): Set<string> {
  return new Set(
    [...opened]
      .sort(([, a], [, b]) => b - a)
      .slice(0, SAVED_CONVERSATIONS_MAX)
      .map(([id]) => id),
  );
}

/** Deletes every account but `ids`, and any not used for `SAVED_FOR_MS`; of
 * the others the messages of conversations not opened for as long. */
export async function keepAccounts(
  ids: readonly string[],
  now = Date.now(),
): Promise<void> {
  await inStore(async ({ accounts, records }) => {
    const rows = (await answer(accounts.getAll())) as AccountRow[];
    for (const row of rows) {
      if (ids.includes(row.id) && now - row.usedAt < SAVED_FOR_MS) {
        await dropUnopened(row, now, accounts, records);
        continue;
      }
      accounts.delete(row.id);
      records.delete(ofAccount(row.id));
    }
  });
}

async function dropUnopened(
  row: AccountRow,
  now: number,
  accounts: IDBObjectStore,
  records: IDBObjectStore,
): Promise<void> {
  const opened = new Map(
    [...row.opened].filter(([, at]) => now - at < SAVED_FOR_MS),
  );
  if (opened.size === row.opened.size) return;
  accounts.put({ ...row, opened } satisfies AccountRow);
  for (const id of row.opened.keys())
    if (!opened.has(id)) records.delete([row.id, "messages", id]);
  // The conversation list repeats the newest message.
  const list = [row.id, "dms", ""];
  const dms = (await answer(records.get(list))) as Conversation[] | undefined;
  if (dms)
    records.put(
      dms.map(({ last_message, ...dm }) =>
        last_message && opened.has(dm.id) ? { ...dm, last_message } : dm,
      ),
      list,
    );
}

/** Deletes everything this device keeps, of every account. */
export async function clearSaved(): Promise<void> {
  await inStore(({ accounts, records }) => {
    accounts.clear();
    records.clear();
  });
}

/** What is stored for the account; from now on writes for it count. */
export async function openAccount(
  userId: string,
  now = Date.now(),
): Promise<SavedAccount | null> {
  return inStore(async ({ accounts, records }) => {
    const row = (await answer(accounts.get(userId))) as AccountRow | undefined;
    const opened = row?.opened ?? new Map<string, number>();
    accounts.put({ id: userId, usedAt: now, opened } satisfies AccountRow);
    const saved: SavedAccount = {
      servers: undefined,
      dms: undefined,
      details: new Map(),
      messages: new Map(),
      opened,
    };
    const keys = await answer(records.getAllKeys(ofAccount(userId)));
    const values: unknown[] = await answer(records.getAll(ofAccount(userId)));
    keys.forEach((key, index) => {
      const [, kind, id] = key as [string, Kind, string];
      if (kind === "detail" || kind === "messages")
        saved[kind === "detail" ? "details" : kind].set(id, values[index]);
      else saved[kind] = values[index];
    });
    return saved;
  });
}

/** Deletes what the account no longer sees. */
export async function keepVisible(
  userId: string,
  visible: Visible,
): Promise<void> {
  await inStore(async ({ accounts, records }) => {
    const row = (await answer(accounts.get(userId))) as AccountRow | undefined;
    if (!row) return;
    const opened = new Map(
      [...row.opened].filter(([id]) => visible.channels.has(id)),
    );
    if (opened.size < row.opened.size) accounts.put({ ...row, opened });
    for (const key of await answer(records.getAllKeys(ofAccount(userId)))) {
      const [, kind, id] = key as [string, Kind, string];
      if (
        (kind === "messages" && !visible.channels.has(id)) ||
        (kind === "detail" && !visible.servers.has(id))
      )
        records.delete(key);
    }
  });
}

/** Writes `change` over what is stored; of all conversations the ones
 * opened last stay. */
export async function saveAccount(
  userId: string,
  change: SavedChange,
  now = Date.now(),
): Promise<void> {
  await inStore(async ({ accounts, records }) => {
    const row = (await answer(accounts.get(userId))) as AccountRow | undefined;
    if (!row) return;
    const opened = new Map([...row.opened, ...change.opened]);
    const kept = openedLast(opened);
    for (const id of opened.keys()) {
      if (kept.has(id)) continue;
      opened.delete(id);
      records.delete([userId, "messages", id]);
    }
    accounts.put({ id: userId, usedAt: now, opened } satisfies AccountRow);
    if (change.servers) records.put(change.servers, [userId, "servers", ""]);
    if (change.dms) records.put(change.dms, [userId, "dms", ""]);
    for (const [id, detail] of change.details)
      records.put(detail, [userId, "detail", id]);
    for (const [id, saved] of change.messages) {
      if (kept.has(id))
        records.put(
          { ...saved, messages: saved.messages.slice(-SAVED_MESSAGES_MAX) },
          [userId, "messages", id],
        );
    }
  });
}

const ofAccount = (userId: string) => IDBKeyRange.bound([userId], [userId, []]);
