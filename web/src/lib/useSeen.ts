import { useEffect, useState, type RefObject } from "react";

/** The element that scrolls `element`; `null`: the page does. */
function scrollerOf(element: Element): Element | null {
  for (let node = element.parentElement; node; node = node.parentElement)
    if (/auto|scroll/.test(getComputedStyle(node).overflowY)) return node;
  return null;
}

/** Whether the element has been in view, or within `margin` pixels above or
 *  below it, from then on. */
export function useSeen(
  ref: RefObject<Element | null>,
  margin?: number,
): boolean {
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    const element = ref.current;
    if (seen || !element) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) setSeen(true);
      },
      // A margin counts only around the root, so that is the scroller.
      margin
        ? { root: scrollerOf(element), rootMargin: `${margin}px 0px` }
        : undefined,
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref, seen, margin]);
  return seen;
}
