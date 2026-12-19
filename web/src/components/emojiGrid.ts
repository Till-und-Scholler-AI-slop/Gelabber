// The rows of the emoji picker's grid and arrow-key movement over its cells,
// which are numbered as one list across the sections ("Frequently used", then
// the categories). Kept apart from the picker so the rules can be tested
// without a browser; the desktop app's `grid_rows` and `grid_step`
// (desktop/ui/src/screens/chat/emoji.rs) follow the same tables.

/** Cells of 44px with the gap of 4px under them. */
export const ROW_HEIGHT = 48;
/** A line of 16px, 4px above it and 8px below. */
export const HEADING_HEIGHT = 28;

/** One row of the grid: a section's heading, or the cells from `first` on. */
export type GridRow = { section: number } & (
  { kind: "heading" } | { kind: "cells"; first: number; length: number }
);

export function gridRows(
  sections: readonly { heading: boolean; size: number }[],
  cols: number,
): GridRow[] {
  const rows: GridRow[] = [];
  let start = 0;
  sections.forEach(({ heading, size }, section) => {
    if (heading) rows.push({ section, kind: "heading" });
    for (let offset = 0; offset < size; offset += cols)
      rows.push({
        section,
        kind: "cells",
        first: start + offset,
        length: Math.min(cols, size - offset),
      });
    start += size;
  });
  return rows;
}

/** The row with cell `index`; -1 without one. */
export function rowOfCell(rows: readonly GridRow[], index: number): number {
  return rows.findIndex(
    (row) =>
      row.kind === "cells" &&
      index >= row.first &&
      index < row.first + row.length,
  );
}

/**
 * The cell to focus after `key` on cell `index`; a row may be shorter than
 * the next. -1: leave the grid upwards (the search field). null: not an arrow
 * key, or no cell that way.
 */
export function gridStep(
  key: string,
  index: number,
  rows: readonly GridRow[],
): number | null {
  const lines = rows.filter((row) => row.kind === "cells");
  const at = rowOfCell(lines, index);
  if (at < 0) return null;
  const last = lines[lines.length - 1];
  if (key === "ArrowLeft") return index > 0 ? index - 1 : null;
  if (key === "ArrowRight")
    return index + 1 < last.first + last.length ? index + 1 : null;
  if (key !== "ArrowUp" && key !== "ArrowDown") return null;
  const target = lines[key === "ArrowUp" ? at - 1 : at + 1];
  if (!target) return key === "ArrowUp" ? -1 : null;
  return target.first + Math.min(index - lines[at].first, target.length - 1);
}
