// The page's ground: small points behind everything. They rest until
// something moves. The pointer pushes those around it aside and lights them
// up, a press sends a ring through them, and the scroll drags them along,
// the near ones more than the far. Once all are back in place the drawing
// stops, so a still page costs nothing.

import { noise } from "./streams/stream.ts";

type Point = {
  /** Where it rests: across the window, and down an endless column. */
  x: number;
  y: number;
  /** 0 is far away, 1 is near. */
  depth: number;
  /** How far it is from its place, and how fast it moves. */
  dx: number;
  dy: number;
  vx: number;
  vy: number;
  /** How brightly it is lit, 0 to 1. */
  lit: number;
};

type Ring = { x: number; y: number; since: number; strength: number };

/** The points' distance from each other, in px. A phone's page is mostly
 * text, so they lie further apart there. */
const SPACING = { desk: 46, phone: 62 };
const phone = matchMedia("(max-width: 759px)");
/** How far the pointer reaches, in px. */
const REACH = 190;
const STIFF = 34;
const DAMPING = 5.2;
const RING_SPEED = 820;
const RING_WIDTH = 110;
const RING_MS = 1500;
/** How far the scroll moves the near points, per pixel scrolled. */
const PARALLAX = 0.3;
const LAYERS = 4;

const reduced = matchMedia("(prefers-reduced-motion: reduce)");

export function field(canvas: HTMLCanvasElement, first: () => DOMRect | null) {
  const context = canvas.getContext("2d");
  if (!context) return;
  const ctx = context;
  let spacing = SPACING.desk;
  let width = 0;
  let height = 0;
  let points: Point[] = [];
  let rings: Ring[] = [];
  let quiet = "";
  let bright = "";
  let frame = 0;
  let last = 0;
  let scrolled = scrollY;
  /** The pointer, and how far it came since the last picture. */
  const pointer = { x: 0, y: 0, dx: 0, dy: 0 };

  function colors() {
    const style = getComputedStyle(canvas);
    quiet = style.getPropertyValue("--lr-text");
    bright = style.getPropertyValue("--lr-accent");
    wake();
  }

  function measure() {
    const ratio = Math.min(2, devicePixelRatio);
    spacing = phone.matches ? SPACING.phone : SPACING.desk;
    width = canvas.clientWidth;
    height = canvas.clientHeight;
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    points = [];
    const columns = Math.ceil(width / spacing);
    const rows = Math.ceil(height / spacing) + 2;
    for (let i = 0; i < columns * rows; i++)
      points.push({
        x: ((i % columns) + noise(i)) * spacing,
        y: (Math.floor(i / columns) + noise(i + 0.37)) * spacing,
        depth: noise(i + 0.71) ** 2,
        dx: 0,
        dy: 0,
        vx: 0,
        vy: 0,
        lit: 0,
      });
    wake();
  }

  /** Where a point rests in the window at this scroll. */
  function home(point: Point): number {
    const span = (Math.ceil(height / spacing) + 2) * spacing;
    const y = point.y - scrollY * PARALLAX * (0.15 + point.depth * 0.85);
    return (((y % span) + span) % span) - spacing;
  }

  function move(step: number, now: number): boolean {
    let moving = false;
    const speed = Math.hypot(pointer.dx, pointer.dy) / Math.max(step, 0.001);
    const push = Math.min(1, speed / 900);
    const pull = (scrollY - scrolled) / Math.max(step, 0.001);
    scrolled = scrollY;
    for (const point of points) {
      const y = home(point) + point.dy;
      const x = point.x + point.dx;
      const near = 0.35 + point.depth * 0.65;
      let light = 0;
      if (push > 0.01) {
        const away = Math.hypot(x - pointer.x, y - pointer.y);
        if (away < REACH) {
          const share = (1 - away / REACH) ** 2;
          const force = share * push * near;
          const side = away || 1;
          point.vx +=
            (((x - pointer.x) / side) * 900 + (pointer.dx / step) * 0.9) *
            force *
            step *
            6;
          point.vy +=
            (((y - pointer.y) / side) * 900 + (pointer.dy / step) * 0.9) *
            force *
            step *
            6;
          light = share * Math.min(1, push * 1.6);
        }
      }
      for (const ring of rings) {
        const radius = ((now - ring.since) / 1000) * RING_SPEED;
        const away = Math.hypot(x - ring.x, y - ring.y);
        const off = Math.abs(away - radius);
        if (off > RING_WIDTH) continue;
        const share =
          (1 - off / RING_WIDTH) *
          (1 - (now - ring.since) / RING_MS) *
          ring.strength;
        const side = away || 1;
        point.vx += ((x - ring.x) / side) * share * near * step * 1500;
        point.vy += ((y - ring.y) / side) * share * near * step * 1500;
        light = Math.max(light, share * 0.8);
      }
      point.vy -= Math.max(-2600, Math.min(2600, pull)) * near * step * 0.5;
      point.vx += (-STIFF * point.dx - DAMPING * point.vx) * step;
      point.vy += (-STIFF * point.dy - DAMPING * point.vy) * step;
      point.dx += point.vx * step;
      point.dy += point.vy * step;
      point.lit = Math.max(light, point.lit * Math.exp(-step / 0.42));
      const still =
        Math.abs(point.dx) + Math.abs(point.dy) < 0.15 &&
        Math.abs(point.vx) + Math.abs(point.vy) < 1.5 &&
        point.lit < 0.02;
      if (still) {
        point.dx = point.dy = point.vx = point.vy = point.lit = 0;
      } else moving = true;
    }
    pointer.dx = 0;
    pointer.dy = 0;
    return moving;
  }

  /** A point at rest is a dot; one that flies is drawn out along its way. */
  function trace(point: Point) {
    const x = point.x + point.dx;
    const y = home(point) + point.dy;
    ctx.moveTo(x, y);
    ctx.lineTo(x - point.vx * 0.022 + 0.01, y - point.vy * 0.022);
  }

  function draw() {
    ctx.clearRect(0, 0, width, height);
    ctx.lineCap = "round";
    for (let layer = 0; layer < LAYERS; layer++) {
      ctx.beginPath();
      for (const point of points)
        if (Math.min(LAYERS - 1, Math.floor(point.depth * LAYERS)) === layer)
          trace(point);
      // The near ones carry the accent: a page full of grey looks dusty.
      ctx.strokeStyle = layer < 2 ? quiet : bright;
      ctx.lineWidth = 1.5 + layer * 0.55;
      ctx.globalAlpha = [0.14, 0.18, 0.36, 0.46][layer];
      ctx.stroke();
    }
    ctx.strokeStyle = bright;
    for (const point of points) {
      if (point.lit < 0.02) continue;
      ctx.beginPath();
      trace(point);
      ctx.lineWidth = 1.8 + point.depth * 1.7 + point.lit * 1.2;
      ctx.globalAlpha = Math.min(1, point.lit * 1.15);
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
  }

  function tick(now: number) {
    const step = Math.min(1 / 30, last ? (now - last) / 1000 : 1 / 60);
    last = now;
    rings = rings.filter(({ since }) => now - since < RING_MS);
    const moving = move(step, now);
    draw();
    if (moving || rings.length) frame = requestAnimationFrame(tick);
    else frame = last = 0;
  }

  function wake() {
    if (reduced.matches) {
      for (const point of points)
        point.dx = point.dy = point.vx = point.vy = point.lit = 0;
      draw();
    } else if (!frame) frame = requestAnimationFrame(tick);
  }

  function ring(x: number, y: number, strength: number) {
    if (reduced.matches) return;
    rings.push({ x, y, since: performance.now(), strength });
    wake();
  }

  addEventListener(
    "pointermove",
    ({ clientX, clientY, pointerType }) => {
      if (pointerType === "touch" || reduced.matches) return;
      pointer.dx += clientX - pointer.x;
      pointer.dy += clientY - pointer.y;
      // The pointer came back from outside the window: that was no stroke.
      if (Math.hypot(pointer.dx, pointer.dy) > 600) pointer.dx = pointer.dy = 0;
      pointer.x = clientX;
      pointer.y = clientY;
      wake();
    },
    { passive: true },
  );
  addEventListener(
    "pointerdown",
    ({ clientX, clientY }) => ring(clientX, clientY, 0.8),
    { passive: true },
  );
  addEventListener("scroll", () => !reduced.matches && wake(), {
    passive: true,
  });
  new ResizeObserver(measure).observe(canvas);
  new MutationObserver(colors).observe(document.documentElement, {
    attributeFilter: ["data-theme"],
  });
  matchMedia("(prefers-color-scheme: light)").addEventListener(
    "change",
    colors,
  );
  reduced.addEventListener("change", wake);
  colors();
  // The page opens with one ring that leaves the app.
  const from = first();
  if (from && scrollY < 8)
    ring(from.left + from.width / 2, from.top + from.height / 3, 1);
}
