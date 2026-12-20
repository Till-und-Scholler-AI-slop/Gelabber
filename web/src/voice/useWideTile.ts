import { useEffect, useState, type RefObject } from "react";

const WIDE_PX = 480;

/** Whether the tile of `figure` is wide; unknown until it is measured, and
 * not measured while the line is off. */
export function useWideTile(
  figure: RefObject<HTMLElement | null>,
  on: boolean,
): boolean | null {
  const [wide, setWide] = useState<boolean | null>(null);
  useEffect(() => {
    const tile = figure.current;
    if (!on || !tile) return;
    const observer = new ResizeObserver(() =>
      setWide(tile.offsetWidth >= WIDE_PX),
    );
    observer.observe(tile);
    return () => observer.disconnect();
  }, [figure, on]);
  return on ? wide : null;
}
