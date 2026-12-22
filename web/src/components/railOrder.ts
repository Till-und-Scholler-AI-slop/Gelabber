// Arranging the servers on the rail (GEL-189, GEL-192): by dragging a tile
// with the mouse, with Strg/⌘+Umschalt+↑/↓ on a focused one, and from its
// menu, which is all a phone has.

import {
  useMemo,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type PointerEvent,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { randomUuid } from "../lib/uuid.ts";
import { canArrange, useArrangeRail } from "../servers/rail.ts";
import {
  dropAt,
  dropped,
  folderLabel,
  folderOf,
  layoutOf,
  sameLayout,
  siblings,
  stepped,
  type RailDrop,
  type RailLayout,
  type RailRow,
} from "../servers/railLayout.ts";
import type { RailFolder, Server } from "../servers/types.ts";
import type { RailMoves } from "./rowMenuEntries.ts";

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

export const newFolder = (name: string | null = null): RailFolder => ({
  id: randomUuid(),
  name,
  color: null,
});

/** What makes a tile of the rail movable. */
export type TileOrder = {
  moves: RailMoves;
  /** Whether the tile is the one being dragged. */
  dragged: boolean;
  /** Whether the dragged tile would go onto this one. */
  target: boolean;
  /** Takes the key press if it moves the tile. */
  onKey: (event: KeyboardEvent<HTMLElement>) => boolean;
  onPointerDown: (event: PointerEvent<HTMLElement>) => void;
  onDragStart: (event: DragEvent<HTMLElement>) => void;
  onDragEnd: () => void;
};

/**
 * The arrangement of the rail's `rows`, each `rowPx` tall. `onMove` runs as
 * the server or folder `id` takes its new place in the layout. The browser's
 * own drag and drop does the dragging: a press that hardly moves stays a
 * click, Esc puts the tile back, and the list scrolls while the tile is held
 * at its edge.
 */
export function useRailOrder(
  servers: readonly Server[],
  rows: readonly RailRow[],
  rowPx: number,
  onMove: (id: string, layout: RailLayout) => void,
) {
  const t = useT(shell);
  const { arrange, current } = useArrangeRail();
  const offered = canArrange(servers);
  const layout = useMemo(() => layoutOf(servers), [servers]);
  const [draggedId, setDraggedId] = useState<string | null>(null);
  /** Where the dragged tile would go, over the list only. */
  const [drop, setDrop] = useState<RailDrop | null>(null);
  const pointer = useRef("");
  // Counted, so a screen reader hears the same place again for another
  // server.
  const [placed, setPlaced] = useState({ moves: 0, text: "" });

  /** Writes what `next` makes of the layout; `null` where it is the same. */
  const change = (next: (layout: RailLayout) => RailLayout) => {
    const before = current(servers);
    const after = next(before);
    if (sameLayout(before, after)) return null;
    arrange(after);
    return after;
  };
  /** Changes the layout and says where the server or folder `id` stands
   * then. */
  const move = (id: string, next: (layout: RailLayout) => RailLayout) => {
    const after = change(next);
    if (!after) return;
    const beside = siblings(after, id);
    const place = { position: beside.indexOf(id) + 1, count: beside.length };
    const folder = folderOf(after, id);
    const text = folder
      ? t("railFolder.position", {
          ...place,
          folder: folderLabel(
            folder,
            folder.servers.flatMap(
              (inside) => servers.find(({ id }) => id === inside) ?? [],
            ),
          ),
        })
      : t("rail.position", place);
    setPlaced((was) => ({ moves: was.moves + 1, text }));
    onMove(id, after);
  };
  const end = () => {
    setDraggedId(null);
    setDrop(null);
  };
  /** Where the pointer is on the element that holds the rows. */
  const dropOf = (event: DragEvent<HTMLElement>, element: HTMLElement) =>
    dropAt(
      rows,
      draggedId ?? "",
      (event.clientY - element.getBoundingClientRect().top) / rowPx,
    );
  const shown =
    draggedId !== null &&
    drop !== null &&
    !sameLayout(layout, dropped(layout, draggedId, drop, newFolder()))
      ? drop
      : null;
  const last = rows.at(-1);

  return {
    offered,
    layout,
    change,
    move,
    placed,
    draggedIndex: rows.findIndex((row) => row.id === draggedId),
    /** The gap where the dragged tile would go, `null` where it stays or
     * goes onto another. */
    dropGap:
      shown && "place" in shown
        ? { row: shown.gap, inFolder: shown.place.folder !== null }
        : null,
    /** Under an open folder at the end the list has room for a tile that
     * is dragged out of it. */
    dropRoom:
      draggedId !== null &&
      last !== undefined &&
      "server" in last &&
      last.folder !== null,
    /** On the list's scrolling element; `rows` is the element in it that
     * holds the rows. */
    list: (rows: () => HTMLElement | null) => ({
      onDragOver: (event: DragEvent<HTMLElement>) => {
        const element = rows();
        if (draggedId === null || !element) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = "move";
        setDrop(dropOf(event, element));
      },
      onDragLeave: (event: DragEvent<HTMLElement>) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null))
          setDrop(null);
      },
      onDrop: (event: DragEvent<HTMLElement>) => {
        const element = rows();
        if (draggedId === null || !element) return;
        event.preventDefault();
        const to = dropOf(event, element);
        move(draggedId, (layout) =>
          dropped(layout, draggedId, to, newFolder()),
        );
        end();
      },
    }),
    tile: (index: number): TileOrder | null => {
      const id = rows[index]?.id;
      if (!offered || id === undefined) return null;
      const step = (by: 1 | -1) => () =>
        move(id, (layout) => stepped(layout, id, by));
      const beside = siblings(layout, id);
      return {
        moves: {
          up: beside[0] === id ? null : step(-1),
          down: beside.at(-1) === id ? null : step(1),
        },
        dragged: id === draggedId,
        target: shown !== null && "onto" in shown && shown.onto === index,
        onKey: (event) => {
          const by = orderStep(event);
          if (by === null) return false;
          event.preventDefault();
          step(by)();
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
