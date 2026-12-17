// Tom's Live: a lighthouse at dusk, painted stroke by stroke. Every area
// has an outline and is filled the way a hand fills it, with a broad brush
// going back and forth; the picture then rests and begins again.

import { clamp, noise, type Stream } from "./stream.ts";

const W = 1600;
const H = 900;

type Box = readonly [x: number, y: number, w: number, h: number];
type Area = {
  shape: (path: Path2D) => void;
  /** What the brush covers, and how wide it is. */
  box: Box;
  brush: number;
  color: string;
  seconds: number;
  alpha?: number;
};

const polygon =
  (...points: number[]) =>
  (path: Path2D) => {
    for (let i = 0; i < points.length; i += 2)
      path[i ? "lineTo" : "moveTo"](points[i], points[i + 1]);
    path.closePath();
  };
const rect =
  (...box: Box) =>
  (path: Path2D) =>
    path.rect(...box);
const circle = (x: number, y: number, r: number) => (path: Path2D) =>
  path.arc(x, y, r, 0, Math.PI * 2);

/** A band of hills or water whose upper edge swings. */
const wave =
  (top: number, swing: number, length: number, shift: number, bottom: number) =>
  (path: Path2D) => {
    path.moveTo(0, bottom);
    for (let x = 0; x <= W; x += 20)
      path.lineTo(
        x,
        top +
          Math.sin(x / length + shift) * swing +
          Math.sin(x / (length * 0.37) + shift * 2) * swing * 0.35,
      );
    path.lineTo(W, bottom);
    path.closePath();
  };

/** The sun's light on the water: flat strokes, wider toward the shore. */
const ripples = (x: number, top: number) => (path: Path2D) => {
  for (let i = 0; i < 6; i++) {
    const half = 34 + i * 14 - (i % 2) * 20;
    path.roundRect(x - half + (i % 3) * 9, top + i * 28, half * 2, 11, 6);
  }
};

const PAPER = "#f2e8d8";

const AREAS: readonly Area[] = [
  {
    shape: rect(0, 0, W, 250),
    box: [0, 0, W, 250],
    brush: 92,
    color: "#27506e",
    seconds: 1.7,
  },
  {
    shape: wave(190, 18, 210, 0.4, 420),
    box: [0, 170, W, 250],
    brush: 84,
    color: "#4d8795",
    seconds: 1.5,
  },
  {
    shape: wave(330, 20, 260, 2, 520),
    box: [0, 300, W, 220],
    brush: 80,
    color: "#e7b98a",
    seconds: 1.4,
  },
  {
    shape: wave(440, 16, 190, 4, 590),
    box: [0, 415, W, 180],
    brush: 70,
    color: "#ee9266",
    seconds: 1.2,
  },
  {
    shape: circle(420, 470, 74),
    box: [340, 390, 160, 160],
    brush: 34,
    color: "#fbe3b0",
    seconds: 0.8,
  },
  {
    shape: wave(560, 5, 130, 1, H),
    box: [0, 548, W, 352],
    brush: 96,
    color: "#1f5468",
    seconds: 2,
  },
  {
    shape: wave(640, 9, 90, 3, 690),
    box: [0, 625, W, 70],
    brush: 30,
    color: "#3f8492",
    seconds: 0.9,
  },
  {
    shape: wave(745, 11, 120, 5, 800),
    box: [0, 730, W, 76],
    brush: 32,
    color: "#357685",
    seconds: 0.9,
  },
  {
    shape: ripples(420, 590),
    box: [300, 574, 240, 190],
    brush: 26,
    color: "#f6bd86",
    seconds: 0.9,
    alpha: 0.85,
  },
  {
    shape: polygon(
      900,
      H,
      985,
      690,
      1080,
      640,
      1130,
      560,
      1290,
      545,
      1420,
      590,
      1510,
      575,
      W,
      620,
      W,
      H,
    ),
    box: [890, 540, 710, 360],
    brush: 74,
    color: "#3a3446",
    seconds: 1.7,
  },
  {
    shape: polygon(
      1080,
      640,
      1130,
      560,
      1290,
      545,
      1420,
      590,
      1510,
      575,
      W,
      620,
      W,
      664,
      1400,
      640,
      1260,
      600,
      1150,
      628,
    ),
    box: [1075, 540, 525, 126],
    brush: 34,
    color: "#5f7f57",
    seconds: 1,
  },
  {
    shape: polygon(1205, 560, 1226, 236, 1318, 236, 1340, 560),
    box: [1200, 230, 144, 332],
    brush: 40,
    color: "#f8f0e2",
    seconds: 1.2,
  },
  {
    shape: polygon(1220, 330, 1225, 262, 1319, 262, 1324, 330),
    box: [1215, 258, 114, 74],
    brush: 26,
    color: "#cf4f3f",
    seconds: 0.5,
  },
  {
    shape: polygon(1210, 480, 1215, 404, 1329, 404, 1335, 480),
    box: [1205, 400, 134, 82],
    brush: 28,
    color: "#cf4f3f",
    seconds: 0.5,
  },
  {
    shape: polygon(1285, 560, 1282, 236, 1318, 236, 1340, 560),
    box: [1280, 230, 62, 332],
    brush: 26,
    color: "#2b2a44",
    seconds: 0.6,
    alpha: 0.24,
  },
  {
    shape: rect(1208, 218, 128, 20),
    box: [1204, 214, 136, 28],
    brush: 18,
    color: "#2b2a44",
    seconds: 0.3,
  },
  {
    shape: rect(1236, 158, 72, 60),
    box: [1232, 154, 80, 68],
    brush: 24,
    color: "#ffdf8e",
    seconds: 0.4,
  },
  {
    shape: polygon(1222, 160, 1272, 108, 1322, 160),
    box: [1218, 104, 108, 58],
    brush: 22,
    color: "#cf4f3f",
    seconds: 0.4,
  },
  {
    shape: polygon(1236, 172, 1236, 206, 0, 330, 0, 60),
    box: [0, 60, 1240, 272],
    brush: 76,
    color: "#ffe9b0",
    seconds: 1.5,
    alpha: 0.3,
  },
  {
    shape: polygon(1352, 560, 1352, 486, 1402, 448, 1452, 486, 1452, 568),
    box: [1348, 444, 108, 126],
    brush: 32,
    color: "#f3e3cb",
    seconds: 0.6,
  },
  {
    shape: polygon(
      1340,
      492,
      1402,
      440,
      1464,
      492,
      1452,
      500,
      1402,
      458,
      1352,
      500,
    ),
    box: [1336, 436, 132, 66],
    brush: 22,
    color: "#8f4a3d",
    seconds: 0.4,
  },
  {
    shape: rect(1386, 506, 28, 30),
    box: [1382, 502, 36, 38],
    brush: 16,
    color: "#ffcf70",
    seconds: 0.25,
  },
  {
    shape: polygon(610, 690, 830, 690, 790, 736, 650, 736),
    box: [606, 686, 228, 54],
    brush: 22,
    color: "#7a3f37",
    seconds: 0.5,
  },
  {
    shape: polygon(716, 676, 716, 500, 826, 676),
    box: [712, 496, 118, 184],
    brush: 30,
    color: "#faf0df",
    seconds: 0.6,
  },
  {
    shape: polygon(704, 676, 704, 530, 628, 676),
    box: [624, 526, 84, 154],
    brush: 26,
    color: "#eed5b4",
    seconds: 0.5,
  },
];

const PALETTE = [
  "#27506e",
  "#4d8795",
  "#e7b98a",
  "#ee9266",
  "#cf4f3f",
  "#3a3446",
];

const SHAPES = AREAS.map(({ shape }) => () => {
  const path = new Path2D();
  shape(path);
  return path;
});

/** The brush's way through an area's box: to and fro, slightly uneven. */
const WAYS = AREAS.map(({ box: [x, y, w, h], brush }, area) => {
  const upright = h > w;
  const long = upright ? h : w;
  const wide = upright ? w : h;
  const rows = Math.max(1, Math.ceil(wide / (brush * 0.62)));
  const points: [number, number][] = [];
  for (let row = 0; row <= rows; row++) {
    const across = (row / rows) * wide;
    const ends =
      row % 2
        ? [long + brush * 0.2, -brush * 0.2]
        : [-brush * 0.2, long + brush * 0.2];
    ends.forEach((along, end) => {
      const off = (noise(area * 31 + row * 7 + end) - 0.5) * brush * 0.5;
      points.push(
        upright ? [x + across + off, y + along] : [x + along, y + across + off],
      );
    });
  }
  return points;
});

const STARTS = AREAS.map((_, i) =>
  AREAS.slice(0, i).reduce((sum, area) => sum + area.seconds, 0),
);
const PAINTING = STARTS[STARTS.length - 1] + AREAS[AREAS.length - 1].seconds;
/** Every round begins here: sky and sea stand, the rest is to come. */
const BEGIN = STARTS[9];
const ROUND = PAINTING - BEGIN + 7;

export function paint(): Stream {
  const shapes = SHAPES.map((make) => make());
  return {
    still: 9,
    draw(ctx, w, h, t) {
      const now = BEGIN + (t % ROUND);
      ctx.save();
      ctx.scale(w / W, h / H);
      ctx.fillStyle = PAPER;
      ctx.fillRect(0, 0, W, H);
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      let brush: { x: number; y: number; size: number } | null = null;
      AREAS.forEach((area, i) => {
        const share = clamp((now - STARTS[i]) / area.seconds);
        if (share === 0) return;
        ctx.save();
        ctx.clip(shapes[i]);
        ctx.globalAlpha = area.alpha ?? 1;
        ctx.strokeStyle = area.color;
        ctx.lineWidth = area.brush;
        const way = WAYS[i];
        const until = share * (way.length - 1);
        ctx.beginPath();
        ctx.moveTo(...way[0]);
        let [x, y] = way[0];
        for (let n = 1; n <= Math.ceil(until); n++) {
          const part = Math.min(1, until - (n - 1));
          x = way[n - 1][0] + (way[n][0] - way[n - 1][0]) * part;
          y = way[n - 1][1] + (way[n][1] - way[n - 1][1]) * part;
          ctx.lineTo(x, y);
        }
        ctx.stroke();
        // The bristles: fine lighter lines along the same way.
        ctx.globalAlpha = 0.07;
        ctx.strokeStyle = "#fff";
        ctx.lineWidth = area.brush * 0.1;
        ctx.stroke();
        ctx.restore();
        if (share < 1) brush = { x, y, size: area.brush };
      });
      // The colours in reach, and the brush's ring.
      ctx.fillStyle = "rgb(255 252 246 / 0.94)";
      ctx.beginPath();
      ctx.roundRect(34, 236, 76, PALETTE.length * 62 + 22, 38);
      ctx.fill();
      PALETTE.forEach((color, i) => {
        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.arc(72, 278 + i * 62, 21, 0, Math.PI * 2);
        ctx.fill();
      });
      const at = brush as { x: number; y: number; size: number } | null;
      if (at) {
        ctx.strokeStyle = "rgb(20 22 30 / 0.85)";
        ctx.lineWidth = 3;
        ctx.beginPath();
        ctx.arc(at.x, at.y, at.size / 2, 0, Math.PI * 2);
        ctx.stroke();
        ctx.strokeStyle = "rgb(255 255 255 / 0.9)";
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.arc(at.x, at.y, at.size / 2 + 2.5, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.restore();
    },
  };
}
