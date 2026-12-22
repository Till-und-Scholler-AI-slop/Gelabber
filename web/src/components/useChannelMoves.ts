// Moving channels and categories in the channel list, for everyone (GEL-174)
// or, among the pinned channels, for the user alone (GEL-182): by dragging a
// row with the mouse, with Strg/⌘+Umschalt+↑/↓ on a focused one, and from its
// menu, which is all a phone has.

import {
  useEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type PointerEvent,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import {
  categoryShowing,
  keepsOrder,
  standing,
  stepped,
  type ListMove,
} from "../servers/channelMoves.ts";
import {
  collapsedIn,
  toggleCategory,
  useCollapsedCategories,
} from "../servers/collapsedCategories.ts";
import {
  changeListOptions,
  steppedPin,
  togglePin,
  withPinMoved,
  type PinMove,
} from "../servers/listOptions.ts";
import { can } from "../servers/permissions.ts";
import { isPendingId, useMoveInList } from "../servers/queries.ts";
import { pinnedEnd } from "../servers/rows.ts";
import type { ServerDetail } from "../servers/types.ts";
import {
  dropAt,
  type ListDrop,
  type Movable,
  type PlacedRow,
} from "./channelDrop.ts";
import { orderStep } from "./railOrder.ts";
import type { Moves } from "./rowMenuEntries.ts";
import type { SidebarRow } from "./voiceRows.ts";

/** How long a channel is held over a folded category until it opens. */
const OPEN_AFTER_MS = 500;

/** The channel or category a row stands for, if the server has it. */
function shared(row: SidebarRow): Movable | null {
  if (row.kind === "channel" && !isPendingId(row.channel.id))
    return { kind: "channel", id: row.channel.id };
  if (row.kind === "category" && !isPendingId(row.category.id))
    return { kind: "category", id: row.category.id };
  return null;
}

/**
 * The moves of the list's `rows`. `measured` gives the rows with their
 * heights and `scrollTo` shows one, by index. The browser's own drag and drop
 * does the dragging: a press that hardly moves stays a click, Esc puts the
 * row back, and the list scrolls while a row is held at its edge.
 */
export function useChannelMoves({
  server,
  userId,
  rows,
  unseen,
  measured,
  scrollTo,
}: {
  server: ServerDetail;
  userId: string;
  rows: readonly SidebarRow[];
  /** The channels that do not stand in the place they have for everyone. */
  unseen: ReadonlySet<string>;
  measured: () => PlacedRow[];
  scrollTo: (index: number) => void;
}) {
  const t = useT(shell);
  const moveInList = useMoveInList(server.id);
  const ordersServer = can(server, "manage_channels") && keepsOrder(server);
  const pins = rows
    .slice(0, pinnedEnd(rows))
    .flatMap((row) => (row.kind === "channel" ? [row.channel.id] : []));
  /** The row as one the user can move. */
  const movable = (row: SidebarRow): Movable | null => {
    const own = shared(row);
    if (own && pins.includes(own.id)) return { kind: "pin", id: own.id };
    return ordersServer ? own : null;
  };
  const [dragged, setDragged] = useState<Movable | null>(null);
  const [drop, setDrop] = useState<ListDrop | null>(null);
  const pointer = useRef("");
  // Counted, so a screen reader hears the same place again for another row.
  const [placed, setPlaced] = useState({ moves: 0, text: "", id: "" });

  const indexOf = (id: string | undefined) =>
    rows.findIndex((row) => id !== undefined && shared(row)?.id === id);
  // The moved row stays in sight. The list shows the move after a moment.
  const follow = useRef<string | null>(null);
  useEffect(() => {
    if (follow.current === null) return;
    const index = indexOf(follow.current);
    follow.current = null;
    if (index >= 0) scrollTo(index);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- as rows change
  }, [rows]);

  const fold = (category: string, folded: boolean) => {
    const now = collapsedIn(
      useCollapsedCategories.getState(),
      userId,
      server.id,
    );
    if (now.includes(category) !== folded)
      toggleCategory(userId, server.id, category, server.categories);
  };
  // The folded category the dragged channel is held over, and those opened
  // on the way: they fold again, except the one it was dropped in.
  const held = useRef<{ id: string; timer: number } | null>(null);
  const opened = useRef<string[]>([]);
  const holdOver = (id: string | null) => {
    if ((held.current?.id ?? null) === id) return;
    window.clearTimeout(held.current?.timer);
    held.current = id === null ? null : { id, timer: 0 };
    if (id !== null)
      held.current!.timer = window.setTimeout(() => {
        opened.current.push(id);
        fold(id, false);
      }, OPEN_AFTER_MS);
  };
  useEffect(() => () => window.clearTimeout(held.current?.timer), []);

  const say = (id: string, text: string) =>
    setPlaced((was) => ({ moves: was.moves + 1, text, id }));
  const sayPin = (id: string, now: readonly string[]) =>
    say(
      id,
      t("channels.positionIn", {
        position: now.indexOf(id) + 1,
        count: now.length,
        category: t("channels.pinned"),
      }),
    );
  const movePin = (made: PinMove | null) => {
    if (!made) return;
    changeListOptions(userId, server.id, ({ pinned }) => ({
      pinned: withPinMoved(pinned, made),
    }));
    follow.current = made.id;
    sayPin(made.id, withPinMoved(pins, made));
  };
  const pin = (id: string) => {
    togglePin(userId, server.id, id);
    if (pins.includes(id)) say(id, "");
    else sayPin(id, [...pins, id]);
  };

  const move = (next: (server: ServerDetail) => ListMove | null) => {
    const made = moveInList(next);
    if (!made) return null;
    const { move, server: after } = made;
    const at = standing(after, move.kind, move.id, unseen);
    const said: string[] = [];
    let into: string | null = null;
    if (move.kind === "category") {
      if (at) said.push(t("channels.position", at));
    } else {
      const channel = after.channels.find(({ id }) => id === move.id);
      into = channel ? categoryShowing(after, channel.kind, move.to) : null;
      if (into) fold(into, false);
      if (at)
        said.push(
          at.heading === null
            ? t("channels.positionLoose", at)
            : t("channels.positionIn", { ...at, category: at.heading }),
        );
      const from = server.channels.find(({ id }) => id === move.id);
      const target = after.categories.find(({ id }) => id === move.to.category);
      if (target?.limited && from?.category_id !== target.id)
        said.push(t("channels.accessStays"));
    }
    follow.current = move.id;
    say(move.id, said.join(". "));
    return into;
  };
  const step =
    ({ kind, id }: Movable, by: 1 | -1) =>
    () =>
      kind === "pin"
        ? movePin(steppedPin(pins, id, by))
        : void move((now) => stepped(now, kind, id, by, unseen));
  const end = (into: string | null = null) => {
    holdOver(null);
    for (const id of opened.current) if (id !== into) fold(id, true);
    opened.current = [];
    setDragged(null);
    setDrop(null);
  };
  const dropOf = (event: DragEvent<HTMLElement>, element: HTMLElement) =>
    dragged &&
    dropAt(
      server,
      measured(),
      dragged,
      event.clientY - element.getBoundingClientRect().top,
      unseen,
    );

  return {
    /** Whether the user can move rows here. */
    offered: ordersServer || pins.length > 0,
    placed,
    /** Pins the channel, or unpins it. */
    pin,
    isPinned: (id: string) => pins.includes(id),
    /** The row that has to stay in the page: the browser reports the end of
     * a drag on it, and a moved one has the focus. */
    keptIndex: indexOf(dragged?.id ?? placed.id),
    dropTop: drop?.top ?? null,
    /** On the list's scrolling element; `rows` is the element in it that
     * holds the rows. */
    list: (rows: () => HTMLElement | null) => ({
      onDragOver: (event: DragEvent<HTMLElement>) => {
        const element = rows();
        if (!dragged || !element) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = "move";
        const next = dropOf(event, element);
        setDrop((was) => (was?.top === next?.top ? was : next));
        const y = event.clientY - element.getBoundingClientRect().top;
        const over = measured().find(({ start, end }) => y >= start && y < end);
        const folded = collapsedIn(
          useCollapsedCategories.getState(),
          userId,
          server.id,
        );
        holdOver(
          dragged.kind === "channel" &&
            over?.row.kind === "category" &&
            folded.includes(over.row.category.id)
            ? over.row.category.id
            : null,
        );
      },
      onDragLeave: (event: DragEvent<HTMLElement>) => {
        if (event.currentTarget.contains(event.relatedTarget as Node | null))
          return;
        setDrop(null);
        holdOver(null);
      },
      onDrop: (event: DragEvent<HTMLElement>) => {
        const element = rows();
        if (!dragged || !element) return;
        event.preventDefault();
        const made = dropOf(event, element)?.move;
        if (made?.kind === "pin") {
          movePin(made);
          end();
        } else end(made ? move(() => made) : null);
      },
    }),
    /** The menu's moves; `null` where the list has none. */
    moves: (kind: ListMove["kind"], id: string): Moves | null => {
      const pinned = pins.includes(id);
      if (!pinned && !ordersServer) return null;
      const way = (by: 1 | -1) =>
        (pinned
          ? steppedPin(pins, id, by)
          : stepped(server, kind, id, by, unseen)) &&
        step({ kind: pinned ? "pin" : kind, id }, by);
      return { up: way(-1), down: way(1) };
    },
    /** What moves a row; `null` for one that cannot be moved. */
    row: (row: SidebarRow) => {
      const own = movable(row);
      if (!own) return null;
      const { id } = own;
      return {
        dragged: dragged?.id === id,
        /** Takes the key press if it moves the row. */
        onKey: (event: KeyboardEvent<HTMLElement>) => {
          const by = orderStep(event);
          if (by === null) return;
          event.preventDefault();
          step(own, by)();
        },
        drag: {
          draggable: true,
          onPointerDown: (event: PointerEvent<HTMLElement>) => {
            pointer.current = event.pointerType;
          },
          onDragStart: (event: DragEvent<HTMLElement>) => {
            // A finger held on the row opens its menu.
            if (pointer.current === "touch") {
              event.preventDefault();
              return;
            }
            // Not the link's address: dropped on a message field, it would
            // be written there.
            event.dataTransfer.clearData();
            event.dataTransfer.setData("application/x-gelabber-channel", id);
            event.dataTransfer.effectAllowed = "move";
            // The browser takes the picture under the pointer after this
            // event: not of a row that is faded already.
            setTimeout(() => setDragged(own));
          },
          onDragEnd: () => end(),
        },
      };
    },
  };
}
