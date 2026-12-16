// The landing page's first scene. Its stage stays pinned while the page
// scrolls through five stretches: the app rises to the window's middle; it
// rests, to be used; Mira's Live grows out of it until it fills the window;
// a line divides it into 720p and 4K; and that rests too, the line free to
// move. Where the window cuts the app off at first, the app leans back until
// it has risen: there is more to see below.

import type { Screen } from "./player.ts";
import { play } from "./player.ts";
import type { Scene } from "./scenes.ts";
import { ease, share } from "./scrub.ts";

type Box = { x: number; y: number; w: number; h: number };

/** The bar's height (landing.css), and the least air under it, in px. */
const BAR = 56;
const AIR = 12;
/** How far an app leans back that the window cuts in half. */
const TILT_DEG = 16;
/** The stretches after the app has risen, in heights of the window. */
const REST = 0.55;
const DIVE = 1;
const DIVIDE = 0.6;

const between = (a: Box, b: Box, t: number): Box => ({
  x: a.x + (b.x - a.x) * t,
  y: a.y + (b.y - a.y) * t,
  w: a.w + (b.w - a.w) * t,
  h: a.h + (b.h - a.h) * t,
});

export function opening(section: HTMLElement, screens: Screen[]): Scene {
  const one = <E extends HTMLElement>(selector: string) => {
    const found = section.querySelector<E>(selector);
    if (!found) throw new Error(`landing opening: no ${selector}`);
    return found;
  };
  const stage = one(".lp-stage");
  const column = one(".lp-column");
  const app = one(".lp-app");
  const demo = one("[data-demo]");
  const hero = one(".lp-hero");
  const hint = one(".lp-hint");
  const source = one('[data-live-of="mira"] canvas');
  const quality = one("[data-quality]");
  const line = one<HTMLInputElement>('.lp-quality input[type="range"]');
  const inDemo = screens.filter(({ canvas }) => demo.contains(canvas));
  const inQuality = screens.filter(({ canvas }) => quality.contains(canvas));
  const soft = inQuality.find(({ canvas }) =>
    canvas.closest(".lp-quality-soft"),
  );
  for (const screen of inQuality) screen.fps = 0;
  if (soft) {
    soft.size = [1280, 720];
    soft.fps = 30;
  }

  /** Where the visitor put the line, in percent; until then it is ours. */
  let chosen: number | null = null;
  let rise = 0;
  let tilt = 0;
  /** How far the page scrolls while the stage is pinned, in px. */
  const travel = () => section.offsetHeight - stage.offsetHeight;

  function divide(percent: number) {
    quality.style.setProperty("--split", `${percent}%`);
    if (chosen === null) line.value = String(percent);
  }

  line.addEventListener("input", () => {
    chosen = Number(line.value);
    divide(chosen);
  });
  quality.addEventListener("pointerdown", (event) => {
    if ((event.target as Element).closest("a")) return;
    const drag = ({ clientX }: PointerEvent) => {
      const box = quality.getBoundingClientRect();
      chosen = Math.min(
        100,
        Math.max(0, ((clientX - box.left) / box.width) * 100),
      );
      line.value = String(Math.round(chosen));
      divide(chosen);
    };
    drag(event);
    quality.setPointerCapture(event.pointerId);
    quality.addEventListener("pointermove", drag);
    const drop = () => quality.removeEventListener("pointermove", drag);
    quality.addEventListener("pointerup", drop, { once: true });
    quality.addEventListener("pointercancel", drop, { once: true });
  });

  return {
    section,
    target: () => share(-section.getBoundingClientRect().top, 0, travel()),
    settle() {
      const height = stage.offsetHeight;
      const free = height - BAR - demo.offsetHeight - hint.offsetHeight;
      rise = Math.max(0, app.offsetTop - BAR - Math.max(AIR, free / 2));
      const below = app.offsetTop + demo.offsetHeight - height;
      tilt = TILT_DEG * share(below / demo.offsetHeight, 0.12, 0.4);
    },
    /** Back to the still page of a visitor who wants no motion. */
    still() {
      for (const element of [column, app, hero, quality])
        element.removeAttribute("style");
      for (const screen of screens) screen.paused = false;
      quality.removeAttribute("data-open");
      divide(50);
    },
    show(progress: number) {
      const scrolled = progress * travel();
      const height = stage.offsetHeight;
      const width = stage.offsetWidth;
      column.style.transform = `translateY(${-Math.min(scrolled, rise)}px)`;
      const lean = 1 - ease(share(scrolled, 0, rise * 0.94));
      app.style.transform =
        lean > 0 && tilt > 0
          ? `rotateX(${lean * tilt}deg) scale(${1 - lean * 0.05})`
          : "";
      app.style.setProperty("--focus", (1 - lean).toFixed(3));
      hero.style.opacity = String(1 - share(scrolled, rise * 0.45, rise * 0.9));

      const start = rise + REST * height;
      const dive = ease(share(scrolled, start, start + DIVE * height));
      quality.hidden = dive === 0;
      quality.toggleAttribute("data-open", dive === 1);
      demo.inert = dive > 0;
      for (const screen of inQuality) screen.paused = dive === 0;
      for (const screen of inDemo) screen.paused = dive === 1;
      play();
      if (dive === 0) {
        chosen = null;
        return;
      }

      const from = stage.getBoundingClientRect();
      const tile = (source.offsetWidth ? source : demo).getBoundingClientRect();
      const place: Box = {
        x: tile.left - from.left,
        y: tile.top - from.top,
        w: tile.width,
        h: source.offsetWidth ? tile.height : (tile.width * 9) / 16,
      };
      const w = Math.max(width, (height * 16) / 9);
      const h = (w * 9) / 16;
      const cover: Box = { x: (width - w) / 2, y: (height - h) / 2, w, h };
      const picture = between(place, cover, dive);
      const view = between(place, { x: 0, y: 0, w: width, h: height }, dive);
      quality.style.setProperty("--picture-width", `${w}px`);
      quality.style.setProperty(
        "--picture",
        `translate(${picture.x}px, ${picture.y}px) scale(${picture.w / w})`,
      );
      quality.style.clipPath =
        dive < 1
          ? `inset(${view.y}px ${width - view.x - view.w}px ${height - view.y - view.h}px ${view.x}px round ${(1 - dive) * 10}px)`
          : "";

      const divideAt = start + (DIVE - 0.12) * height;
      const said = ease(share(scrolled, divideAt, divideAt + DIVIDE * height));
      quality.style.setProperty("--said", said.toFixed(3));
      divide(chosen ?? Math.round(said * 500) / 10);
    },
  };
}
