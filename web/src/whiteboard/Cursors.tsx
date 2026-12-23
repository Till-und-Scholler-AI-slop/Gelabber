// The cursors of the others on the whiteboard, as elements of their own over
// the canvas: one that moves draws nothing else again.

import { useStore } from "zustand";

import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import type { Board } from "./board.ts";
import type { BoardColor } from "./elements.ts";
import type { View } from "./geometry.ts";
import { COLOR_TOKENS } from "./paint.ts";

const CURSOR_COLORS = [
  "red",
  "amber",
  "green",
  "blue",
  "violet",
] as const satisfies readonly BoardColor[];

/** By the first byte of the user's id, so everyone sees the same. */
const cursorColor = (userId: string) =>
  CURSOR_COLORS[Number.parseInt(userId.slice(0, 2), 16) % 5] ?? "red";

export function Cursors({
  board,
  view,
  nameOf,
}: {
  board: Board;
  view: View;
  nameOf: (userId: string) => string | null;
}) {
  const t = useT(servers);
  const cursors = useStore(board.cursors);
  if (cursors.size === 0) return null;
  const { scale } = view;
  return (
    <ul
      className="whiteboard-cursors"
      aria-label={t("whiteboard.cursors")}
      style={{ translate: `${-view.x * scale}px ${-view.y * scale}px` }}
    >
      {[...cursors].map(([userId, at]) => (
        <li
          key={userId}
          style={{
            translate: `${at.x * scale}px ${at.y * scale}px`,
            color: `var(${COLOR_TOKENS[cursorColor(userId)]})`,
          }}
        >
          <svg width="18" height="18" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M1 1 5.5 14.5 8 8.5 14.5 6Z" />
          </svg>
          <span>
            <b>{nameOf(userId)}</b>
          </span>
        </li>
      ))}
    </ul>
  );
}
