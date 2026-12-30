import { useCallback, useRef, useState } from "react";

/** Whether the element with the returned ref is on screen. An element that
 * goes, such as a virtual row, is not. */
export function useOnScreen(): [boolean, (node: Element | null) => void] {
  const [shown, setShown] = useState(false);
  const observer = useRef<IntersectionObserver | null>(null);
  const ref = useCallback((node: Element | null) => {
    observer.current?.disconnect();
    observer.current = null;
    if (!node) {
      setShown(false);
      return;
    }
    // The observer answers only after the first frame.
    const { top, bottom } = node.getBoundingClientRect();
    setShown(bottom > 0 && top < window.innerHeight);
    observer.current = new IntersectionObserver((entries) =>
      setShown(entries.at(-1)?.isIntersecting ?? false),
    );
    observer.current.observe(node);
  }, []);
  return [shown, ref];
}
