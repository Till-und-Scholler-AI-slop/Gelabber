// Runs the scenes of the landing page that follow the scroll. A scene says
// how far the scroll has brought it, from 0 to 1, and shows any moment of
// itself; this loop moves what is shown toward that with a short lag, so
// wheel steps play as one motion, and stops once everything rests.
//
// `data-progress` sits on a section while it rests, and only then: the
// checks in scripts/landing/preview.mjs wait for it.

import { follow, SCROLL_LAG_MS } from "./scrub.ts";

export type Scene = {
  readonly section: HTMLElement;
  /** Takes the layout's measures anew. */
  settle?(): void;
  target(): number;
  show(progress: number): void;
  /** The scene without motion, as a visitor who asked for that sees it. */
  still(): void;
};

const root = document.documentElement;
/** A phone on its side is too low to pin an app in: there the page is the
 * still one, and only its pictures play. */
const wanted = matchMedia(
  "(prefers-reduced-motion: no-preference) and (min-height: 440px)",
);

export function run(scenes: Scene[]) {
  const shown = new Map(scenes.map((scene) => [scene, 0]));
  let frame = 0;
  let last = 0;

  function show(scene: Scene, progress: number, target: number) {
    shown.set(scene, progress);
    scene.show(progress);
    if (progress === target)
      scene.section.dataset.progress = progress.toFixed(3);
    else delete scene.section.dataset.progress;
  }

  function tick(now: number) {
    const elapsed = last ? now - last : 1000 / 60;
    last = now;
    let moving = false;
    for (const scene of scenes) {
      const target = scene.target();
      const before = shown.get(scene) ?? 0;
      if (before === target) continue;
      const box = scene.section.getBoundingClientRect();
      const onScreen = box.bottom > 0 && box.top < innerHeight;
      const next = onScreen
        ? follow(before, target, elapsed, SCROLL_LAG_MS)
        : target;
      show(scene, next, target);
      moving ||= next !== target;
    }
    root.toggleAttribute("data-scrolled", scrollY > 8);
    frame = moving ? requestAnimationFrame(tick) : 0;
    if (!moving) last = 0;
  }

  function wake() {
    if (!frame && root.dataset.motion === "on")
      frame = requestAnimationFrame(tick);
  }

  function settle() {
    for (const scene of scenes) {
      scene.settle?.();
      const target = scene.target();
      show(scene, target, target);
    }
  }

  function start() {
    cancelAnimationFrame(frame);
    frame = 0;
    if (!wanted.matches) {
      delete root.dataset.motion;
      for (const scene of scenes) {
        delete scene.section.dataset.progress;
        scene.still();
      }
      return;
    }
    root.dataset.motion = "on";
    settle();
  }

  addEventListener(
    "scroll",
    () => {
      root.toggleAttribute("data-scrolled", scrollY > 8);
      wake();
    },
    { passive: true },
  );
  addEventListener("resize", () => {
    if (root.dataset.motion === "on") settle();
  });
  wanted.addEventListener("change", start);
  start();
  // Text that changes its font changes the layout under the scenes.
  void document.fonts.ready.then(() => {
    if (root.dataset.motion === "on") settle();
  });
}
