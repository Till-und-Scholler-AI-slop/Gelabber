// Ordering the servers on the rail (GEL-189): by dragging a tile with the
// mouse, with Strg/⌘+Umschalt+↑/↓ on a focused one, and from its menu, which
// is all a phone has.

import {
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type PointerEvent,
} from "react";

import { canOrder, moved, useOrderServers } from "../servers/order.ts";
import type { Server } from "../servers/types.ts";
import type { ServerMoves } from "./rowMenuEntries.ts";

/** -1 for Strg/⌘+Umschalt+↑, 1 for ↓, `null` for any other key. */
export function orderStep(
  event: Pick<
    KeyboardEvent,
    "key" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey"
  >,
): 1 | -1 | null {
  if (!(event.ctrlKey || event.metaKey) || !event.shiftKey || event.altKey)
    return null;
  return event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : null;
}

/** What makes a server's tile movable. */
export type TileOrder = {
  moves: ServerMoves;
  /** Whether the tile is the one being dragged. */
  dragged: boolean;
  /** Takes the key press if it moves the tile. */
  onKey: (event: KeyboardEvent<HTMLElement>) => boolean;
  onPointerDown: (event: PointerEvent<HTMLElement>) => void;
  onDragStart: (event: DragEvent<HTMLElement>) => void;
  onDragEnd: () => void;
};

/**
 * The order of the rail's rows, each `rowPx` tall. `onMove` runs as a tile
 * takes its new place. The browser's own drag and drop does the dragging: a
 * press that hardly moves stays a click, Esc puts the tile back, and the
 * list scrolls while the tile is held at its edge.
 */
export function useRailOrder(
  servers: readonly Server[],
  rowPx: number,
  onMove: (index: number) => void,
) {
  const { order, current } = useOrderServers();
  const offered = canOrder(servers);
  const [draggedId, setDraggedId] = useState<string | null>(null);
  /** The row the dragged tile would go before, over the list only. */
  const [gap, setGap] = useState<number | null>(null);
  const pointer = useRef("");
  // Counted, so a screen reader hears the same place again for another
  // server.
  const [placed, setPlaced] = useState({ moves: 0, position: 0 });

  const from = servers.findIndex((server) => server.id === draggedId);
  /** Moves the server to the place `goal` names for its present one. */
  const move = (id: string, goal: (at: number) => number) => {
    const ids = current(servers);
    const at = ids.indexOf(id);
    const to = goal(at);
    if (at < 0 || to < 0 || to >= ids.length || to === at) return;
    order(moved(ids, at, to));
    setPlaced((was) => ({ moves: was.moves + 1, position: to + 1 }));
    onMove(to);
  };
  const end = () => {
    setDraggedId(null);
    setGap(null);
  };
  /** The gap nearest the pointer, on the element that holds the rows. */
  const gapAt = (event: DragEvent<HTMLElement>, rows: HTMLElement) =>
    Math.min(
      Math.max(
        Math.round((event.clientY - rows.getBoundingClientRect().top) / rowPx),
        0,
      ),
      servers.length,
    );
  /** The gaps on both sides of the dragged tile leave it where it is. */
  const moves = gap !== null && gap !== from && gap !== from + 1;

  return {
    placed,
    draggedIndex: from,
    /** Where the dragged tile would go, `null` where it stays. */
    dropGap: from >= 0 && moves ? gap : null,
    /** On the list's scrolling element; `rows` is the element in it that
     * holds the rows. */
    list: (rows: () => HTMLElement | null) => ({
      onDragOver: (event: DragEvent<HTMLElement>) => {
        const element = rows();
        if (from < 0 || !element) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = "move";
        setGap(gapAt(event, element));
      },
      onDragLeave: (event: DragEvent<HTMLElement>) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null))
          setGap(null);
      },
      onDrop: (event: DragEvent<HTMLElement>) => {
        const element = rows();
        if (draggedId === null || !element) return;
        event.preventDefault();
        const to = gapAt(event, element);
        move(draggedId, (at) => (to > at ? to - 1 : to));
        end();
      },
    }),
    tile: (index: number): TileOrder | null => {
      const id = servers[index]?.id;
      if (!offered || id === undefined) return null;
      return {
        moves: {
          up: index > 0 ? () => move(id, (at) => at - 1) : null,
          down:
            index < servers.length - 1 ? () => move(id, (at) => at + 1) : null,
        },
        dragged: id === draggedId,
        onKey: (event) => {
          const step = orderStep(event);
          if (step === null) return false;
          event.preventDefault();
          move(id, (at) => at + step);
          return true;
        },
        onPointerDown: (event) => {
          pointer.current = event.pointerType;
        },
        onDragStart: (event) => {
          // A finger held on the tile opens its menu.
          if (pointer.current === "touch") {
            event.preventDefault();
            return;
          }
          // Not the link's address: dropped on a message field, it would
          // be written there.
          event.dataTransfer.clearData();
          event.dataTransfer.setData("application/x-gelabber-server", id);
          event.dataTransfer.effectAllowed = "move";
          // The browser takes the picture under the pointer after this
          // event: not of a tile that is faded already.
          setTimeout(() => setDraggedId(id));
        },
        onDragEnd: end,
      };
    },
  };
}
