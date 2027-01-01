// What may happen to a board while its pages come: each one shows at once,
// and the rest may take long.
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { WhiteboardFrame } from "../ws/protocol.ts";
import type { BoardElement, BoardPage } from "./elements.ts";

const gateway = vi.hoisted(() => ({
  board: (() => {}) as (frame: unknown) => void,
  err: (() => {}) as (err: unknown) => void,
  ready: () => {},
  sent: [] as unknown[],
}));
vi.mock("../ws/client.ts", () => ({
  getGateway: () => ({
    onReady: (call: () => void) => {
      gateway.ready = call;
      return () => {};
    },
    onResync: () => () => {},
    onWhiteboard: (call: (frame: unknown) => void) => {
      gateway.board = call;
      return () => (gateway.board = () => {});
    },
    onErr: (call: (err: unknown) => void) => {
      gateway.err = call;
      return () => {};
    },
    send: (frame: unknown) => gateway.sent.push(frame),
  }),
}));
type Read = {
  since: number;
  answer: (page: BoardPage) => void;
  fail: (error: Error) => void;
};
const http = vi.hoisted(() => ({ reads: [] as unknown[] }));
vi.mock("./api.ts", () => ({
  readBoard: (_: string, since: number) =>
    new Promise((answer, fail) => http.reads.push({ since, answer, fail })),
  writeElement: () => new Promise(() => {}),
  removeElement: () => new Promise(() => {}),
}));

import { Board } from "./board.ts";

const shape = {
  kind: "note",
  data: { color: "amber", x: 0, y: 0, text: "Karte" },
} as const;
const el = (id: string, revision: number): BoardElement => ({
  id,
  author_id: "mira",
  z: revision,
  revision,
  shape,
});
const page = (over: Partial<BoardPage>): BoardPage => ({
  revision: 0,
  floor: 0,
  more: false,
  limit: 5000,
  elements: [],
  removed: [],
  ...over,
});
const frame = (change: Partial<WhiteboardFrame>) =>
  gateway.board({ op: "wb", s: "s1", ...change });
const draws = (id: string, n: number) =>
  frame({ n, set: { ...el(id, n), ...shape } as never });

let board: Board;
let close: () => void;
const shows = () => board.view.getState().elements.map(({ id }) => id);
const settled = () => vi.advanceTimersByTimeAsync(0);
/** The read on its way, which has to be the only one. */
const read = () => {
  expect(http.reads).toHaveLength(1);
  return http.reads[0] as Read;
};
async function answer(since: number, over: Partial<BoardPage>) {
  expect(read().since).toBe(since);
  (http.reads.shift() as Read).answer(page(over));
  await settled();
}
/** Long enough for the next page to be drawn. */
const later = () => vi.advanceTimersByTimeAsync(2000);

/** The first of some pages: a and b, up to revision 2 of `n`. */
async function firstPage(n: number, over: Partial<BoardPage> = {}) {
  frame({ n, on: true });
  await answer(0, {
    revision: 2,
    more: true,
    elements: [el("a", 1), el("b", 2)],
    ...over,
  });
}

beforeEach(() => {
  vi.useFakeTimers();
  http.reads = [];
  board = new Board("s1", "lena");
  close = board.open();
});
afterEach(() => {
  close();
  vi.useRealTimers();
});

it("shows the first page and says that more is coming", async () => {
  await firstPage(4);
  expect(board.view.getState()).toMatchObject({
    status: "ready",
    partial: true,
  });
  expect(shows()).toEqual(["a", "b"]);

  await answer(2, { revision: 4, elements: [el("c", 3), el("d", 4)] });
  expect(shows()).toEqual(["a", "b", "c", "d"]);
  expect(board.view.getState().partial).toBe(false);
});

it("draws a board that comes fast only once it has doubled", async () => {
  let drawn = 0;
  const off = board.view.subscribe((now, before) => {
    if (now.elements !== before.elements) drawn += 1;
  });
  frame({ n: 32, on: true });
  for (let n = 1; n < 32; n += 1)
    await answer(n - 1, {
      revision: n,
      more: true,
      elements: [el(`e${n}`, n)],
    });
  expect(drawn).toBe(5);
  expect(shows()).toHaveLength(16);

  // The next page takes long: what is there shows.
  await later();
  expect(shows()).toHaveLength(31);
  await answer(31, { revision: 32, elements: [el("e32", 32)] });
  expect(shows()).toHaveLength(32);
  off();
});

it("takes in what others do between two pages", async () => {
  await firstPage(6);
  await later();
  draws("new", 7);
  frame({ n: 8, del: "a" });
  expect(shows()).toEqual(["b", "new"]);

  // b went before this page was read, and the page knows of a.
  await answer(2, {
    revision: 6,
    more: true,
    elements: [el("c", 3)],
    removed: [{ id: "b", revision: 6 }],
  });
  expect(shows()).toEqual(["c", "new"]);
  await answer(6, { revision: 8, elements: [el("new", 7)] });
  expect(shows()).toEqual(["c", "new"]);
});

it("keeps nothing of a board that is cleared between two pages", async () => {
  await firstPage(4);
  await later();
  frame({ n: 5, reset: true });
  expect(shows()).toEqual([]);
  draws("new", 6);

  await answer(2, { revision: 4, elements: [el("c", 3), el("d", 4)] });
  expect(shows()).toEqual(["new"]);
  await answer(0, { revision: 6, floor: 5, elements: [el("new", 6)] });
  await answer(6, { revision: 6, floor: 5 });
  expect(shows()).toEqual(["new"]);
  expect(board.view.getState().partial).toBe(false);
});

it("keeps what shows while the board is read from the start again", async () => {
  await firstPage(9);
  // Removals up to 5 are forgotten: a or b may be gone.
  await answer(2, { revision: 7, floor: 5, more: true });
  frame({ n: 10, del: "a" });
  expect(shows()).toEqual(["b"]);

  await answer(0, {
    revision: 6,
    floor: 5,
    more: true,
    elements: [el("c", 6)],
  });
  await later();
  expect(shows()).toEqual(["b", "c"]);
  await answer(6, { revision: 10, floor: 5 });
  expect(shows()).toEqual(["c"]);
});

it("goes on by itself where a page failed", async () => {
  await firstPage(4);
  read().fail(new Error("line down"));
  http.reads = [];
  await settled();
  expect(board.view.getState()).toMatchObject({
    status: "ready",
    partial: true,
  });
  expect(shows()).toEqual(["a", "b"]);

  await vi.advanceTimersByTimeAsync(3_000);
  await answer(2, { revision: 4, elements: [el("c", 3)] });
  expect(shows()).toEqual(["a", "b", "c"]);
});

it("reads on after the connection dropped, and what was missed", async () => {
  await firstPage(4);
  gateway.sent = [];
  gateway.ready();
  expect(gateway.sent).toEqual([{ op: "wb", s: "s1", on: true }]);
  frame({ n: 6, on: true });
  await answer(2, { revision: 4, elements: [el("c", 3)] });
  await answer(4, { revision: 6, elements: [el("d", 6)] });
  expect(shows()).toEqual(["a", "b", "c", "d"]);
  expect(board.view.getState().partial).toBe(false);
});

it("stays closed to someone who lost the board between two pages", async () => {
  await firstPage(6);
  gateway.err({ r: "whiteboard", s: "s1" });
  expect(board.view.getState().status).toBe("failed");
  await answer(2, { revision: 4, more: true, elements: [el("c", 3)] });
  expect(board.view.getState().status).toBe("failed");
});

it("drops the page that comes after the board closed", async () => {
  await firstPage(4);
  const late = read();
  http.reads = [];
  close();
  late.answer(page({ revision: 4, elements: [el("c", 3)] }));
  await later();
  expect(shows()).toEqual(["a", "b"]);
  expect(http.reads).toEqual([]);
});

it("takes new elements once they surely fit", async () => {
  // Nine changes, room for eight: what is still to come could fill it.
  await firstPage(9, { limit: 8 });
  expect(board.view.getState().full).toBe(true);
  await later();
  await answer(2, {
    revision: 5,
    more: true,
    limit: 8,
    elements: [el("c", 5)],
  });
  expect(board.view.getState().full).toBe(false);
});

it("lays an own element over what is still to come", async () => {
  await firstPage(4);
  const [own] = board.add([shape]);
  await answer(2, { revision: 4, elements: [el("c", 3), el("d", 4)] });
  expect(shows()).toEqual(["a", "b", "c", "d", own]);
});
