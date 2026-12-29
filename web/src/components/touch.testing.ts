import { vi } from "vitest";

/** Touch events on an element, as a browser sends them for one finger:
 * `path` holds its way from where it lands, in screen pixels. */
export function finger(target: Element) {
  const box = target.getBoundingClientRect();
  const from = { x: box.left + box.width / 2, y: box.top + box.height / 2 };
  const send = (type: string, dx: number, dy: number, more = {}) =>
    target.dispatchEvent(
      new PointerEvent(type, {
        pointerId: 7,
        pointerType: "touch",
        isPrimary: true,
        bubbles: true,
        cancelable: true,
        clientX: from.x + dx,
        clientY: from.y + dy,
        ...more,
      }),
    );
  let last: [number, number] = [0, 0];
  return {
    down: (more = {}) => send("pointerdown", 0, 0, more),
    move: (dx: number, dy: number) => {
      last = [dx, dy];
      send("pointermove", dx, dy);
    },
    up: () => send("pointerup", ...last),
    /** The browser takes over, to scroll. */
    cancel: () => send("pointercancel", ...last),
  };
}

/** A touch screen as the main pointer, until the spy is restored. */
export function coarsePointer() {
  const real = window.matchMedia.bind(window);
  return vi.spyOn(window, "matchMedia").mockImplementation((query) =>
    query === "(pointer: coarse)"
      ? ({
          matches: true,
          addEventListener: () => {},
          removeEventListener: () => {},
        } as unknown as MediaQueryList)
      : real(query),
  );
}
