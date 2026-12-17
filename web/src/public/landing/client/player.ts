// Plays the Lives: draws each canvas while it is on screen, all on one
// clock, so two canvases of one stream always show the same moment.

import { beat } from "./streams/beat.ts";
import { code } from "./streams/code.ts";
import { drive } from "./streams/drive.ts";
import { paint } from "./streams/paint.ts";
import { runner } from "./streams/runner.ts";
import type { Stream } from "./streams/stream.ts";

const STREAMS: Record<string, () => Stream> = {
  beat,
  code,
  drive,
  paint,
  runner: () => runner(),
  // The visitor's own round, from nothing.
  game: () => runner(0),
};

export type Screen = {
  readonly canvas: HTMLCanvasElement;
  readonly stream: Stream;
  /** At most this many pictures per second; 0 for as many as the display
   * shows. */
  fps: number;
  /** A fixed picture size instead of the canvas's own on this display. */
  size?: readonly [width: number, height: number];
  /** Shows a part of the picture this many times larger: the canvas then
   * has the pixels of that part only. `middle` is the part's middle, from
   * the picture's top. */
  zoom: { times: number; middle: number };
  /** Device pixels drawn per pixel of layout; lowered when drawing at full
   * size takes too long on this machine. */
  scale: number;
  /** Set to hold the picture although the canvas is on screen. */
  paused: boolean;
  onScreen: boolean;
  drawnAt: number;
  /** The canvas's width in the layout when it was last drawn. */
  drawnWidth: number;
  /** How long a picture takes to draw, in ms, smoothed. */
  cost: number;
};

const MAX_WIDTH = 3840;
/** Longer than this and the next picture is drawn smaller. */
const TOO_SLOW_MS = 9;
const MIN_SCALE = 1;

const screens = new Map<Element, Screen>();
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
let frame = 0;

const watcher = new IntersectionObserver((entries) => {
  for (const { target, isIntersecting } of entries) {
    const screen = screens.get(target);
    if (screen) screen.onScreen = isIntersecting;
  }
  play();
});

/** The moment every stream is at, in seconds. */
export const clock = () => performance.now() / 1000;

function draw(screen: Screen, t: number) {
  const { canvas, zoom } = screen;
  let [width, height] = screen.size ?? [0, 0];
  if (screen.size) {
    width = Math.round(width / zoom.times);
    height = Math.round(height / zoom.times);
  } else {
    const wanted = canvas.clientWidth * screen.scale;
    width = Math.round(Math.min(MAX_WIDTH, wanted));
    height = Math.round((width * canvas.clientHeight) / canvas.clientWidth);
  }
  if (!width || !height) return;
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) return;
  const before = performance.now();
  const [whole, high] = [width * zoom.times, height * zoom.times];
  ctx.save();
  ctx.translate((width - whole) / 2, height / 2 - high * zoom.middle);
  screen.stream.draw(ctx, whole, high, t);
  ctx.restore();
  screen.cost += (performance.now() - before - screen.cost) * 0.1;
  if (!screen.size && screen.cost > TOO_SLOW_MS && screen.scale > MIN_SCALE) {
    screen.scale = Math.max(MIN_SCALE, screen.scale * 0.8);
    screen.cost = 0;
  }
  canvas.dataset.playing = "";
}

/** A Live for a visitor who wants no motion: one picture, drawn anew when
 * its size changes. Someone else's game keeps its poster. */
function drawStill(screen: Screen) {
  const { canvas, stream } = screen;
  if (stream.press || canvas.clientWidth === screen.drawnWidth) return;
  screen.drawnWidth = canvas.clientWidth;
  draw(screen, stream.still);
}

function tick(now: number) {
  frame = 0;
  let playing = false;
  for (const screen of screens.values()) {
    if (!screen.onScreen || screen.paused) continue;
    if (reduced.matches && screen.canvas.dataset.stream !== "game") {
      drawStill(screen);
      continue;
    }
    playing = true;
    // A millisecond early is on time: displays do not tick exactly.
    if (screen.fps && now - screen.drawnAt < 1000 / screen.fps - 1) continue;
    screen.drawnAt = now;
    draw(screen, now / 1000);
  }
  if (playing) play();
}

export function play() {
  if (!frame) frame = requestAnimationFrame(tick);
}

addEventListener("resize", play);
reduced.addEventListener("change", play);

/** Every canvas of the page that shows a stream, ready to play. */
export function screensIn(parent: ParentNode): Screen[] {
  return [
    ...parent.querySelectorAll<HTMLCanvasElement>("canvas[data-stream]"),
  ].flatMap((canvas) => {
    const known = screens.get(canvas);
    if (known) return [known];
    const make = STREAMS[canvas.dataset.stream ?? ""];
    if (!make) return [];
    const screen: Screen = {
      canvas,
      stream: make(),
      fps: 30,
      scale: Math.min(2, devicePixelRatio),
      zoom: { times: 1, middle: 0.5 },
      paused: false,
      onScreen: false,
      drawnAt: 0,
      drawnWidth: 0,
      cost: 0,
    };
    screens.set(canvas, screen);
    watcher.observe(canvas);
    return [screen];
  });
}
