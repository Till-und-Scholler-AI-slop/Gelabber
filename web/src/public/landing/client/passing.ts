// The scenes that play while their section passes through the window: the
// memory pictures fill square by square, the terminal stands up from the
// page, and the Lives gather around the free place at the end.

import type { Scene } from "./scenes.ts";
import { ease, share } from "./scrub.ts";

/** 0 when the section's top is at `from` of the window's height, 1 when it
 * has risen to `to`. */
const passed = (element: HTMLElement, from: number, to: number) => {
  const { top } = element.getBoundingClientRect();
  return share(-top, -from * innerHeight, -to * innerHeight);
};

export function memory(section: HTMLElement): Scene {
  const pictures = [...section.querySelectorAll<HTMLElement>(".lp-squares")];
  const machines = pictures.map((picture) => [
    ...picture.querySelectorAll("i"),
  ]);
  const light = (share: number) => {
    for (const squares of machines)
      squares.forEach((square, i) =>
        square.toggleAttribute(
          "data-lit",
          i < Math.round(share * squares.length),
        ),
      );
  };
  return {
    section,
    target: () => passed(pictures[0] ?? section, 0.86, 0.5),
    show: light,
    still: () => light(1),
  };
}

export function stand(section: HTMLElement): Scene {
  const set = (up: number) =>
    section.style.setProperty("--lean", (1 - up).toFixed(4));
  return {
    section,
    target: () => passed(section, 1, 0.42),
    show: (progress) => set(ease(progress)),
    still: () => set(1),
  };
}

export function gather(section: HTMLElement): Scene {
  const set = (gathered: number) =>
    section.style.setProperty("--away", (1 - gathered).toFixed(4));
  return {
    section,
    target: () => passed(section, 0.8, 0.14),
    show: (progress) => set(ease(progress)),
    still: () => set(1),
  };
}
