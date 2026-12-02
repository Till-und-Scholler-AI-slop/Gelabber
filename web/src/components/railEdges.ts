// The rail's "Neue Erwähnung" pills (GEL-173): when a server with a mention
// has scrolled out of the server list's visible part, a pill at that edge
// says so and leads there. The native app decides the same
// (desktop/ui `screens/shell/rail.rs` `mentions_out_of_view`).

/**
 * The nearest server with a mention above and below the visible part of
 * the list, as row indexes. Rows are `rowPx` high and start `padPx` under
 * the top of the scrolled content; `top` and `height` are the visible
 * part. A tile is out of view once its middle is.
 */
export function mentionsOutOfView({
  count,
  rowPx,
  padPx,
  top,
  height,
  mentioned,
}: {
  count: number;
  rowPx: number;
  padPx: number;
  top: number;
  height: number;
  mentioned: (index: number) => boolean;
}): { above: number | null; below: number | null } {
  let above: number | null = null;
  let below: number | null = null;
  // Not laid out yet: nothing is known to be out of view.
  if (height <= 0) return { above, below };
  for (let index = 0; index < count; index++) {
    if (!mentioned(index)) continue;
    const middle = padPx + index * rowPx + rowPx / 2;
    // The last one above is the nearest; so is the first one below.
    if (middle < top) above = index;
    else if (middle > top + height && below === null) below = index;
  }
  return { above, below };
}
