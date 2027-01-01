// This client's copy of a server's whiteboard (docs/native/ui-whiteboard.md
// §4.1). Frames can come in the wrong order or not at all; revisions say
// what is newer, and which change is missing.

import type { BoardElement, BoardNews, BoardPage } from "./elements.ts";

export type BoardCopy = {
  /** Every change up to this revision is in. */
  have: number;
  /** The server lists no removals up to this revision any more. */
  floor: number;
  elements: ReadonlyMap<string, BoardElement>;
  /** Removed elements, by the revision of their removal. */
  removed: ReadonlyMap<string, number>;
  /** Revisions over `have` that came in past a hole. */
  ahead: ReadonlySet<number>;
  /** Counts the resets: a read asked before one is void. */
  resets: number;
};

export const EMPTY: BoardCopy = {
  have: 0,
  floor: 0,
  elements: new Map(),
  removed: new Map(),
  ahead: new Set(),
  resets: 0,
};

/** What a read was asked for. */
export type Asked = { since: number; resets: number };

export const askFor = (copy: BoardCopy, since: number): Asked => ({
  since,
  resets: copy.resets,
});

/** Whether a change before one that came in is missing. */
export const hasHole = (copy: BoardCopy): boolean => copy.ahead.size > 0;

/** Whether all changes of this revision are in, or gone with a reset. */
const isIn = (copy: BoardCopy, revision: number) =>
  revision <= Math.max(copy.have, copy.floor);

type Held = {
  elements: Map<string, BoardElement>;
  removed: Map<string, number>;
};

/** The copy with `edit` done to it, copied once however much that is. */
function edited(copy: BoardCopy, edit: (held: Held) => void): BoardCopy {
  const held = {
    elements: new Map(copy.elements),
    removed: new Map(copy.removed),
  };
  edit(held);
  return { ...copy, ...held };
}

function put({ elements, removed }: Held, element: BoardElement): void {
  const { id, revision } = element;
  if (
    (elements.get(id)?.revision ?? 0) < revision &&
    (removed.get(id) ?? 0) < revision
  )
    elements.set(id, element);
}

function remove(
  { elements, removed }: Held,
  id: string,
  revision: number,
): void {
  if ((removed.get(id) ?? 0) >= revision) return;
  removed.set(id, revision);
  if ((elements.get(id)?.revision ?? Infinity) <= revision) elements.delete(id);
}

function counted(copy: BoardCopy, revisions: Iterable<number>): BoardCopy {
  const ahead = new Set([...copy.ahead, ...revisions]);
  let { have } = copy;
  while (ahead.has(have + 1)) have += 1;
  return {
    ...copy,
    have,
    ahead: new Set([...ahead].filter((revision) => revision > have)),
  };
}

/** Nothing up to `floor` is known any more. What is newer came with a frame
 * or an answer and stays: a page on its way may not list it yet. */
function forgetUpTo(copy: BoardCopy, floor: number): BoardCopy {
  return {
    have: 0,
    floor,
    elements: new Map(
      [...copy.elements].filter(([, element]) => element.revision > floor),
    ),
    removed: new Map(
      [...copy.removed].filter(([, revision]) => revision > floor),
    ),
    ahead: new Set([...copy.ahead].filter((revision) => revision > floor)),
    resets: copy.resets,
  };
}

/** A frame's change. After a `reset` the board has to be read again. */
export function applyChange(
  copy: BoardCopy,
  change: Exclude<BoardNews, { on: true }>,
): BoardCopy {
  if (isIn(copy, change.n)) return copy;
  if ("reset" in change)
    return { ...forgetUpTo(copy, change.n), resets: copy.resets + 1 };
  return counted(
    edited(copy, (held) =>
      "set" in change
        ? put(held, change.set)
        : remove(held, change.del, change.n),
    ),
    [change.n],
  );
}

/** The answer to an own write. It says nothing of the changes before it. */
export const applyAnswer = (copy: BoardCopy, element: BoardElement) =>
  isIn(copy, element.revision)
    ? copy
    : edited(copy, (held) => put(held, element));

/** An own element's removal, answered without its revision. */
export function applyRemoval(copy: BoardCopy, id: string): BoardCopy {
  const element = copy.elements.get(id);
  return element
    ? edited(copy, (held) => remove(held, id, element.revision))
    : copy;
}

/** An answer to a read, and from where to ask next; `null`: nothing. */
export function applyPage(
  copy: BoardCopy,
  asked: Asked,
  page: BoardPage,
): { copy: BoardCopy; next: number | null } {
  if (asked.resets !== copy.resets) return { copy, next: copy.have };
  let next = copy;
  if (page.floor > copy.floor) {
    if (copy.have < page.floor) {
      next = forgetUpTo(copy, page.floor);
      if (asked.since !== 0) return { copy: next, next: 0 };
    } else next = { ...copy, floor: page.floor };
  }
  next = edited(next, (held) => {
    for (const element of page.elements) put(held, element);
    for (const { id, revision } of page.removed) remove(held, id, revision);
  });
  next = counted({ ...next, have: Math.max(next.have, page.revision) }, []);
  return {
    copy: next,
    next: page.more && page.revision > asked.since ? page.revision : null,
  };
}
