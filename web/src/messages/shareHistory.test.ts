import { replaceEqualDeep, type InfiniteData } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";

import { shareHistory } from "./queries.ts";
import type { Message, MessagePage } from "./types.ts";

type History = InfiniteData<MessagePage, string | undefined>;

/** mulberry32: the same numbers in every run, so a failure repeats. */
function numbers(seed: number) {
  const next = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
  return (below: number) => Math.floor(next() * below);
}

const message = (n: number, id = `m${n}`): Message => ({
  id,
  revision: 1,
  channel_id: "c",
  author: { id: `u${n % 3}`, name: `U${n % 3}`, avatar_url: null },
  content: `Nachricht ${n % 4}`,
  created_at: new Date(Date.UTC(2026, 0, 1, 0, n)).toISOString(),
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  ...(n % 4 === 1 ? { reply: { id: `m${n - 1}`, deleted: false } } : {}),
});

/** Writing to a history that is on screen would go unseen by React. */
function freeze<T>(value: T): T {
  if (value !== null && typeof value === "object" && !Object.isFrozen(value)) {
    Object.freeze(value);
    Object.values(value).forEach(freeze);
  }
  return value;
}

const SIZE = 6;
type Random = ReturnType<typeof numbers>;
type Change = (
  history: History,
  random: Random,
  fresh: () => number,
) => History;

const changeOne =
  (change: (message: Message, random: Random) => Message[]): Change =>
  (history, random) => {
    const all = history.pages.flatMap((page) => page.messages);
    const id = all[random(all.length || 1)]?.id;
    return {
      ...history,
      pages: history.pages.map((page) => ({
        ...page,
        messages: page.messages.flatMap((row) =>
          row.id === id ? change(row, random) : [row],
        ),
      })),
    };
  };

const changes: Record<string, Change> = {
  "a new message, the full page moves its oldest one down": (
    { pages, pageParams },
    _,
    fresh,
  ) => {
    const [head, next, ...rest] = pages;
    const messages = [...head!.messages, message(fresh())];
    const cut = Math.max(0, messages.length - SIZE);
    const older = messages.slice(0, cut);
    const latest = { ...head!, messages: messages.slice(cut) };
    if (cut === 0) return { pages: [latest, ...pages.slice(1)], pageParams };
    return next
      ? {
          pages: [
            latest,
            { ...next, messages: [...next.messages, ...older] },
            ...rest,
          ],
          pageParams,
        }
      : {
          pages: [
            { ...latest, has_more: true },
            { ...head!, messages: older },
          ],
          pageParams: [undefined, latest.messages[0]!.id],
        };
  },
  "an edit": changeOne((row, random) => [
    { ...row, content: `neu ${random(3)}`, revision: (row.revision ?? 0) + 1 },
  ]),
  "a reaction": changeOne((row, random) => [
    {
      ...row,
      reactions: Array.from({ length: random(3) }, (_, i) => ({
        emoji: `${i}`,
        user_ids: [`u${random(3)}`],
      })),
    },
  ]),
  "a delete": changeOne(() => []),
  "the server's message for an optimistic one": changeOne((row) => [
    { ...row, id: `s${row.id}`, revision: 2 },
  ]),
  "an optional part comes, goes or is undefined": changeOne((row, random) => {
    const plain = { ...row };
    delete plain.reply;
    return [
      [plain, { ...plain, reply: undefined }, { ...plain, reply: null }][
        random(3)
      ]!,
    ];
  }),
  "an older page": ({ pages, pageParams }, _, fresh) => ({
    pages: [
      ...pages,
      { messages: [message(fresh()), message(fresh())], has_more: true },
    ],
    pageParams: [...pageParams, `before ${pages.length}`],
  }),
  "the same message in two pages": ({ pages, pageParams }, random) => {
    const row = pages[0]!.messages[random(SIZE)];
    return {
      pages: row
        ? [
            ...pages,
            {
              messages: [random(2) ? { ...row, content: "alt" } : { ...row }],
              has_more: false,
            },
          ]
        : pages,
      pageParams: row ? [...pageParams, "twice"] : pageParams,
    };
  },
  "only the newest page again, without the older ones": ({
    pages,
    pageParams,
  }) => ({ pages: pages.slice(0, 1), pageParams: pageParams.slice(0, 1) }),
  "another part of the history": (_, __, fresh) => ({
    pages: [{ messages: [message(fresh())], has_more: true, older: "x" }],
    pageParams: [undefined],
  }),
  "a page that has no more": ({ pages, pageParams }) => ({
    pages: pages.map((page) => ({ ...page, has_more: !page.has_more })),
    pageParams,
  }),
  "nothing changed": (history) => history,
};

describe("shareHistory", () => {
  it("equals replaceEqualDeep and keeps the object of every unchanged message", () => {
    const names = Object.keys(changes);
    for (let seed = 0; seed < 150; seed++) {
      const random = numbers(seed);
      let n = 0;
      const fresh = () => n++;
      let shown: History = freeze({
        pages: [
          {
            messages: Array.from({ length: SIZE }, () => message(fresh())),
            has_more: false,
          },
        ],
        pageParams: [undefined],
      });
      for (let step = 0; step < 25; step++) {
        const name = names[random(names.length)]!;
        const at = `seed ${seed}, step ${step}: ${name}`;
        // As read from the server: no object in common with what is shown.
        const next = freeze(
          structuredClone(changes[name]!(shown, random, fresh)),
        );
        const shared = shareHistory(shown, next);
        expect(shared, at).toStrictEqual(next);
        expect(shared, at).toStrictEqual(replaceEqualDeep(shown, next));

        const before = Map.groupBy(
          shown.pages.flatMap((page) => page.messages),
          (row) => row.id,
        );
        for (const row of shared.pages.flatMap((page) => page.messages)) {
          const known = before.get(row.id);
          if (known?.length === 1 && same(known[0]!, row))
            expect(row === known[0], `${at}: ${row.id} is shared`).toBe(true);
        }
        if (same(shown, next)) expect(shared === shown, at).toBe(true);
        shown = freeze(shared);
      }
    }
  });
});

/** Equal in every key: `replaceEqualDeep` then gives back the first one. */
const same = (a: unknown, b: unknown) => replaceEqualDeep(a, b) === a;
