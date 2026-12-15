// The two scenes that play while their section passes through the window:
// the memory picture fills square by square, and the door opens.

import type { Scene } from "./scenes.ts";
import { ease, share } from "./scrub.ts";

/** 0 when the section's top is at `from` of the window's height, 1 when it
 * has risen to `to`. */
const passed = (element: HTMLElement, from: number, to: number) => {
  const { top } = element.getBoundingClientRect();
  return share(-top, -from * innerHeight, -to * innerHeight);
};

export function memory(section: HTMLElement): Scene {
  const squares = [...section.querySelectorAll<HTMLElement>(".lp-squares i")];
  const picture = section.querySelector<HTMLElement>(".lp-squares") ?? section;
  const light = (count: number) =>
    squares.forEach((square, i) =>
      square.toggleAttribute("data-lit", i < count),
    );
  return {
    section,
    target: () => passed(picture, 0.86, 0.5),
    show: (progress) => light(Math.round(progress * squares.length)),
    still: () => light(squares.length),
  };
}

export function door(section: HTMLElement): Scene {
  const set = (open: number) =>
    section.style.setProperty("--open", open.toFixed(4));
  return {
    section,
    target: () => passed(section, 0.62, 0.02),
    show: (progress) => set(ease(progress)),
    still: () => set(1),
  };
}
