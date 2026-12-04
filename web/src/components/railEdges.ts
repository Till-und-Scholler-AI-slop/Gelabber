// The rail's edge signals (GEL-173): when a server with a mention or a Live
// has scrolled out of the server list's visible part, a small button in a
// band at that edge says so and leads there. The native app decides the
// same (desktop/ui `screens/shell/rail.rs` `out_of_view`).

/**
 * The servers `flagged` above and below the visible part of the list, as
 * row indexes, the nearest first. Rows are `rowPx` high and start `padPx`
 * under the top of the scrolled content, each with its `tilePx` tile in
 * the middle; `top` and `height` are the visible part. A tile is above
 * once its middle has left at the top (its count sits at the bottom, still
 * in view), and below once its bottom edge is cut (GEL-508): a tile cut
 * below its middle hides its count at the bottom corner.
 */
export function outOfView({
  count,
  rowPx,
  tilePx,
  padPx,
  top,
  height,
  flagged,
}: {
  count: number;
  rowPx: number;
  tilePx: number;
  padPx: number;
  top: number;
  height: number;
  flagged: (index: number) => boolean;
}): { above: number[]; below: number[] } {
  const above: number[] = [];
  const below: number[] = [];
  // Not laid out yet: nothing is known to be out of view.
  if (height <= 0) return { above, below };
  for (let index = 0; index < count; index++) {
    if (!flagged(index)) continue;
    const middle = padPx + index * rowPx + rowPx / 2;
    const bottom = middle + tilePx / 2;
    if (middle < top) above.unshift(index);
    else if (bottom > top + height) below.push(index);
  }
  return { above, below };
}
