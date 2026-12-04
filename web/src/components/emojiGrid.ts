// Arrow-key movement over the emoji picker's cells: the "Frequently used"
// section and the main grid, numbered as one list. Kept apart from the
// picker so the rules can be tested without a browser; the desktop app's
// `grid_step` (desktop/ui/src/screens/chat/emoji.rs) follows the same table.

/**
 * The cell to focus after `key` on cell `index`. Cells are numbered across
 * `sections` (cells per section, in order); each section starts a new row and
 * fills rows of `cols`, its last row may be short. -1: leave the grid upwards
 * (the search field). null: not an arrow key, or no cell that way.
 */
export function gridStep(
  key: string,
  index: number,
  sections: readonly number[],
  cols: number,
): number | null {
  const total = sections.reduce((sum, size) => sum + size, 0);
  if (index < 0 || index >= total || cols < 1) return null;
  if (key === "ArrowLeft") return index > 0 ? index - 1 : null;
  if (key === "ArrowRight") return index + 1 < total ? index + 1 : null;
  if (key !== "ArrowUp" && key !== "ArrowDown") return null;
  // Every row as its first cell and its length; an empty section has none.
  const rows: { start: number; length: number }[] = [];
  let start = 0;
  for (const size of sections) {
    for (let offset = 0; offset < size; offset += cols)
      rows.push({
        start: start + offset,
        length: Math.min(cols, size - offset),
      });
    start += size;
  }
  const row = rows.findIndex(
    (candidate) =>
      index >= candidate.start && index < candidate.start + candidate.length,
  );
  const column = index - rows[row].start;
  const target = rows[key === "ArrowUp" ? row - 1 : row + 1];
  if (!target) return key === "ArrowUp" ? -1 : null;
  return target.start + Math.min(column, target.length - 1);
}
