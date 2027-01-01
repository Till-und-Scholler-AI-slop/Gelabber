import { describe, expect, it, vi } from "vitest";

import {
  applyAnswer,
  applyChange,
  applyPage,
  applyRemoval,
  askFor,
  EMPTY,
  hasHole,
  type BoardCopy,
} from "./copy.ts";
import type { BoardElement, BoardPage } from "./elements.ts";

const el = (id: string, revision: number): BoardElement => ({
  id,
  author_id: "mira",
  z: 1,
  revision,
  shape: {
    kind: "note",
    data: { color: "amber", x: 0, y: 0, text: `${id} ${revision}` },
  },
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
/** The board after a read from the start. */
const read = (over: Partial<BoardPage>) =>
  applyPage(EMPTY, askFor(EMPTY, 0), page(over)).copy;
/** The elements, each as `id revision`. */
const shows = (copy: BoardCopy) =>
  [...copy.elements.values()].map(({ id, revision }) => `${id} ${revision}`);

describe("frames", () => {
  it("come in the wrong order and still make the board", () => {
    let copy = read({ revision: 4, elements: [el("a", 4)] });
    copy = applyChange(copy, { n: 6, set: el("a", 6) });
    expect(hasHole(copy)).toBe(true);
    copy = applyChange(copy, { n: 5, set: el("a", 5) });

    expect(shows(copy)).toEqual(["a 6"]);
    expect(copy.have).toBe(6);
    expect(hasHole(copy)).toBe(false);
  });

  it("leave a hole open until a read brings the missing change", () => {
    let copy = read({ revision: 4 });
    copy = applyChange(copy, { n: 6, set: el("b", 6) });
    copy = applyChange(copy, { n: 7, set: el("c", 7) });
    expect(copy.have).toBe(4);
    expect(hasHole(copy)).toBe(true);

    const asked = askFor(copy, copy.have);
    const answer = page({
      revision: 7,
      elements: [el("a", 5), el("b", 6), el("c", 7)],
    });
    const { copy: whole, next } = applyPage(copy, asked, answer);
    expect(shows(whole).sort()).toEqual(["a 5", "b 6", "c 7"]);
    expect(whole.have).toBe(7);
    expect(hasHole(whole)).toBe(false);
    expect(next).toBeNull();
  });

  it("do not bring back a removed element with an older change", () => {
    let copy = read({ revision: 4, elements: [el("a", 4)] });
    copy = applyChange(copy, { n: 6, del: "a" });
    copy = applyChange(copy, { n: 5, set: el("a", 5) });
    expect(shows(copy)).toEqual([]);
    expect(copy.have).toBe(6);

    // Someone's undo puts the same element back.
    copy = applyChange(copy, { n: 7, set: el("a", 7) });
    expect(shows(copy)).toEqual(["a 7"]);
  });
});

describe("a reset", () => {
  it("empties the board and has it read again from the start", () => {
    let copy = read({ revision: 4, elements: [el("a", 4)] });
    copy = applyChange(copy, { n: 5, reset: true });
    expect(shows(copy)).toEqual([]);
    expect(copy).toMatchObject({ have: 0, floor: 5 });

    // The change before it comes late.
    copy = applyChange(copy, { n: 3, set: el("b", 3) });
    expect(shows(copy)).toEqual([]);
  });

  it("voids the pages asked before it", () => {
    let copy = read({ revision: 2, elements: [el("a", 1)], more: true });
    const asked = askFor(copy, 2);
    copy = applyChange(copy, { n: 9, reset: true });
    const { copy: after, next } = applyPage(
      copy,
      asked,
      page({ revision: 4, elements: [el("b", 4)] }),
    );
    expect(shows(after)).toEqual([]);
    expect(next).toBe(0);

    const fresh = applyPage(
      after,
      askFor(after, 0),
      page({ revision: 9, floor: 9 }),
    );
    expect(fresh.copy).toMatchObject({ have: 9, floor: 9 });
    expect(fresh.next).toBeNull();
  });
});

describe("the floor", () => {
  it("over what is held: the board is read again from the start", () => {
    const copy = read({ revision: 4, elements: [el("a", 2), el("b", 4)] });
    const { copy: emptied, next } = applyPage(
      copy,
      askFor(copy, 4),
      page({ revision: 20, floor: 10, elements: [el("c", 12)] }),
    );
    expect(shows(emptied)).toEqual([]);
    expect(next).toBe(0);

    const { copy: whole } = applyPage(
      emptied,
      askFor(emptied, 0),
      page({ revision: 20, floor: 10, elements: [el("b", 4), el("c", 12)] }),
    );
    expect(shows(whole)).toEqual(["b 4", "c 12"]);
    expect(whole.have).toBe(20);
  });

  it("not over what is held: everything stays", () => {
    const copy = read({ revision: 12, elements: [el("a", 2)] });
    const { copy: after, next } = applyPage(
      copy,
      askFor(copy, 12),
      page({ revision: 13, floor: 10, elements: [el("b", 13)] }),
    );
    expect(shows(after)).toEqual(["a 2", "b 13"]);
    expect(after).toMatchObject({ have: 13, floor: 10 });
    expect(next).toBeNull();
  });

  it("keeps a change that came in during the read", () => {
    let copy = applyChange(EMPTY, { n: 21, set: el("d", 21) });
    ({ copy } = applyPage(
      copy,
      askFor(copy, 0),
      page({ revision: 20, floor: 10, elements: [el("c", 12)] }),
    ));
    expect(shows(copy).sort()).toEqual(["c 12", "d 21"]);
    expect(copy.have).toBe(21);
  });
});

it("asks for page after page until the last", () => {
  const first = applyPage(
    EMPTY,
    askFor(EMPTY, 0),
    page({ revision: 500, more: true, elements: [el("a", 3)] }),
  );
  expect(first.next).toBe(500);
  const second = applyPage(
    first.copy,
    askFor(first.copy, 500),
    page({
      revision: 720,
      elements: [el("b", 700)],
      removed: [{ id: "a", revision: 710 }],
    }),
  );
  expect(second.next).toBeNull();
  expect(shows(second.copy)).toEqual(["b 700"]);
  expect(second.copy.have).toBe(720);
});

it("copies the board once for a page, not once for each element", () => {
  const elements = Array.from({ length: 500 }, (_, i) => el(`e${i}`, i + 1));
  const removed = [{ id: "e3", revision: 501 }];
  const set = vi.spyOn(Map.prototype, "set");
  const copy = read({ revision: 501, elements, removed });
  const work = set.mock.calls.length;
  set.mockRestore();
  expect(copy.elements.size).toBe(499);
  expect(work).toBeLessThan(2 * elements.length);
});

describe("answers to own changes", () => {
  it("show, but leave the changes before them open", () => {
    const copy = applyAnswer(read({ revision: 4 }), el("a", 6));
    expect(shows(copy)).toEqual(["a 6"]);
    expect(copy.have).toBe(4);
    expect(applyChange(copy, { n: 5, set: el("b", 5) }).have).toBe(5);
  });

  it("do not undo what came after them", () => {
    let copy = applyChange(read({ revision: 4 }), { n: 5, set: el("a", 5) });
    copy = applyChange(copy, { n: 6, set: el("a", 6) });
    expect(shows(applyAnswer(copy, el("a", 5)))).toEqual(["a 6"]);
  });

  it("take a removed element away before its frame comes", () => {
    const copy = applyRemoval(
      read({ revision: 4, elements: [el("a", 4)] }),
      "a",
    );
    expect(shows(copy)).toEqual([]);
    expect(applyChange(copy, { n: 5, del: "a" }).have).toBe(5);
  });
});
