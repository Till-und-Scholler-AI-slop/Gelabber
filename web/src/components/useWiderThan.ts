import { useLayoutEffect, useState, type RefObject } from "react";

/** Whether the element is at least `width` CSS pixels wide. */
export function useWiderThan(
  element: RefObject<HTMLElement | null>,
  width: number,
): boolean {
  const [wider, setWider] = useState(false);
  useLayoutEffect(() => {
    const target = element.current;
    if (!target) return;
    const measure = () => setWider(target.clientWidth >= width);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(target);
    return () => observer.disconnect();
  }, [element, width]);
  return wider;
}
