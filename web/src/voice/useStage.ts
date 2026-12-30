import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";

/** The element's size in CSS pixels inside its padding,
 * followed as it changes; null before the first measure. */
export function useBoxSize<T extends HTMLElement>(): [
  RefObject<T | null>,
  { width: number; height: number } | null,
] {
  const ref = useRef<T>(null);
  const [size, setSize] = useState<{ width: number; height: number } | null>(
    null,
  );
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() =>
      setSize((current) => {
        // Client sizes are CSS pixels, whatever the Textgröße zooms.
        const width = element.clientWidth;
        const height = element.clientHeight;
        // Hidden it measures nothing: it keeps the size it will have
        // again, so what it holds does not change.
        if (width === 0 && height === 0) return current;
        return current?.width === width && current.height === height
          ? current
          : { width, height };
      }),
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, size];
}

/** Whether `ref`'s element has the whole screen, also while one of its
 * pictures has it on top. */
export function useFullscreenWithin(
  ref: RefObject<HTMLElement | null>,
): boolean {
  const [full, setFull] = useState(false);
  useEffect(() => {
    const update = () => setFull(ref.current?.matches(":fullscreen") === true);
    document.addEventListener("fullscreenchange", update);
    return () => document.removeEventListener("fullscreenchange", update);
  }, [ref]);
  return full;
}

const GLIDE_MS = 240;

/** Lets what is on the stage glide to its new place when `arrangement`
 * changes: someone joins, another picture comes to the front. A stage that
 * only changes its size moves everything at once. */
export function useGlide(
  ref: RefObject<HTMLElement | null>,
  arrangement: string,
): void {
  const before = useRef<string | null>(null);
  useLayoutEffect(() => {
    const stage = ref.current;
    const was = before.current;
    before.current = arrangement;
    if (!stage || was === null || was === arrangement) return;
    stage.dataset.glide = "";
    const timer = setTimeout(() => delete stage.dataset.glide, GLIDE_MS);
    return () => {
      clearTimeout(timer);
      delete stage.dataset.glide;
    };
  }, [ref, arrangement]);
}
