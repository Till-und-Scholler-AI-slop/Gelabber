// Ada's Live: a little pixel game in which a fox runs through a garden,
// jumps over what is in the way and collects berries. It plays itself until
// the visitor presses; then it is theirs for a while.

import { clamp, noise, type Stream } from "./stream.ts";

const W = 192;
const H = 108;
const GROUND = 88;
const SPEED = 62;
const GRAVITY = 420;
const JUMP = 158;
const FOX_X = 44;
/** How long after a press the fox waits for the next one, in seconds. */
const HANDS_ON = 6;

const COLOR = {
  ".": "",
  o: "#e8763a",
  d: "#b4502a",
  w: "#fff3e2",
  k: "#2b2030",
} as const;

// The fox, two steps and a leap, one letter per pixel.
const FOX: readonly (readonly string[])[] = [
  [
    "...........k...k",
    "...........oo.oo",
    "oo.........ooooo",
    "woo....oooooooko",
    "wwoo.oooooooooowk",
    ".wooooooooooowww",
    "..oooooooooooww.",
    "....ooowwwooo...",
    "....dd....dd....",
    "...dd......dd...",
  ],
  [
    "...........k...k",
    "...........oo.oo",
    "...........ooooo",
    "ooo....oooooooko",
    "wwooooooooooooowk",
    "wwooooooooooowww",
    "..oooooooooooww.",
    "....ooowwwooo...",
    ".....dd..dd.....",
    "......dddd......",
  ],
  [
    "............k...k",
    "oo..........oo.oo",
    "wooo........ooooo",
    ".wwooo.oooooooko.",
    "...oooooooooooowk",
    "....ooooooooowww.",
    "...dooooowwooo...",
    "..dd.......ddd...",
    "..d..........dd..",
    ".................",
  ],
];

type Thing = {
  x: number;
  kind: "log" | "stone" | "bush";
  w: number;
  h: number;
};
type Berry = { x: number; y: number; taken: boolean };

/** `score`: what it has collected before we watch. */
export function runner(score = 12): Stream {
  const screen = document.createElement("canvas");
  screen.width = W;
  screen.height = H;
  const pixels = screen.getContext("2d");
  let last = 0;
  let distance = 0;
  let y = 0;
  let velocity = 0;
  let pressed = Number.NEGATIVE_INFINITY;
  let hurt = 0;
  let next = 150;
  let count = 0;
  let things: Thing[] = [];
  let berries: Berry[] = [];

  function grow() {
    while (next < distance + W * 1.6) {
      count++;
      const pick = noise(count);
      const kind = pick < 0.4 ? "log" : pick < 0.72 ? "stone" : "bush";
      const size = { log: [15, 8], stone: [11, 9], bush: [17, 11] }[kind];
      things.push({ x: next, kind, w: size[0], h: size[1] });
      for (let i = 0; i < 3; i++)
        berries.push({
          x: next - 14 + i * 15,
          y: 34 + (i === 1 ? 8 : 0),
          taken: false,
        });
      next += 78 + noise(count + 99) * 70;
    }
    things = things.filter((thing) => thing.x > distance - 40);
    berries = berries.filter((berry) => berry.x > distance - 40);
  }

  function step(dt: number, t: number) {
    distance += SPEED * dt;
    grow();
    const fox = distance + FOX_X;
    const ahead = things.find((thing) => thing.x + thing.w > fox);
    if (t - pressed > HANDS_ON && ahead && y === 0) {
      const gap = ahead.x - (fox + 14);
      if (gap < 7 && gap > -4) velocity = JUMP;
    }
    velocity -= GRAVITY * dt;
    y = Math.max(0, y + velocity * dt);
    if (y === 0) velocity = Math.max(0, velocity);
    hurt = Math.max(0, hurt - dt);
    if (
      ahead &&
      hurt === 0 &&
      fox + 12 > ahead.x + 2 &&
      fox + 3 < ahead.x + ahead.w - 2 &&
      y < ahead.h - 3
    ) {
      hurt = 1.1;
      score = Math.max(0, score - 3);
    }
    for (const berry of berries)
      if (
        !berry.taken &&
        Math.abs(berry.x - (fox + 8)) < 9 &&
        Math.abs(berry.y - (y + 5)) < 10
      ) {
        berry.taken = true;
        score++;
      }
  }

  function tree(
    c: CanvasRenderingContext2D,
    x: number,
    size: number,
    i: number,
  ) {
    c.fillStyle = "#7d6252";
    c.fillRect(x + (size >> 1) - 1, GROUND - (size >> 1), 3, size >> 1);
    const pink = noise(i + 7) > 0.6;
    for (const [ox, oy, r, color] of [
      [0.5, 0.75, 0.3, pink ? "#d98fa5" : "#5a9f78"],
      [0.28, 0.6, 0.22, pink ? "#e5a5b6" : "#66ad80"],
      [0.72, 0.62, 0.22, pink ? "#e5a5b6" : "#66ad80"],
      [0.44, 0.86, 0.17, pink ? "#f2c3cd" : "#83c493"],
    ] as const) {
      c.fillStyle = color;
      const rr = Math.round(size * r);
      for (let row = -rr; row <= rr; row++) {
        const half = Math.round(Math.sqrt(rr * rr - row * row));
        c.fillRect(
          Math.round(x + size * ox - half),
          Math.round(GROUND - size * oy + row),
          half * 2,
          1,
        );
      }
    }
  }

  function paint(c: CanvasRenderingContext2D, t: number) {
    c.fillStyle = "#8fd0dd";
    c.fillRect(0, 0, W, H);
    c.fillStyle = "#a9dde3";
    c.fillRect(0, 30, W, 22);
    c.fillStyle = "#c9eae6";
    c.fillRect(0, 52, W, 40);
    for (let i = 0; i < 5; i++) {
      const x = Math.round(
        ((((i * 61 - distance * 0.08) % 260) + 260) % 260) - 40,
      );
      const cy = 10 + Math.round(noise(i + 3) * 22);
      c.fillStyle = "#f2fbf8";
      c.fillRect(x, cy + 3, 30, 5);
      c.fillRect(x + 6, cy, 14, 4);
    }
    // Two rows of hills.
    for (const [speed, top, color, seed] of [
      [0.16, 58, "#9ccfa9", 0],
      [0.3, 68, "#79b98c", 40],
    ] as const) {
      c.fillStyle = color;
      for (let x = 0; x < W; x += 2) {
        const u = x + distance * speed;
        const rise = Math.round(
          Math.sin(u * 0.03 + seed) * 7 + Math.sin(u * 0.011 + seed) * 8,
        );
        c.fillRect(x, top - rise, 2, GROUND - top + rise);
      }
    }
    const first = Math.floor((distance * 0.6) / 46);
    for (let i = first - 1; i < first + 6; i++)
      tree(
        c,
        Math.round(i * 46 - distance * 0.6 + noise(i) * 18),
        26 + Math.round(noise(i + 5) * 12),
        i,
      );
    // The ground: grass, its edge, soil with stones in it.
    c.fillStyle = "#5da862";
    c.fillRect(0, GROUND, W, 5);
    c.fillStyle = "#82c777";
    c.fillRect(0, GROUND, W, 2);
    c.fillStyle = "#8a5f47";
    c.fillRect(0, GROUND + 5, W, H);
    for (let i = 0; i < 40; i++) {
      const x =
        Math.round((((i * 23 - distance) % (W + 40)) + W + 40) % (W + 40)) - 20;
      c.fillStyle = i % 3 ? "#7a513c" : "#a47a5d";
      c.fillRect(x, GROUND + 8 + ((i * 5) % 11), 3, 2);
      if (i % 4 === 0) {
        c.fillStyle = "#82c777";
        c.fillRect(x, GROUND - 2, 1, 2);
        c.fillRect(x + 2, GROUND - 3, 1, 3);
      }
    }
    for (const thing of things) {
      const x = Math.round(thing.x - distance);
      const top = GROUND - thing.h;
      if (thing.kind === "log") {
        c.fillStyle = "#7b4f38";
        c.fillRect(x, top, thing.w, thing.h);
        c.fillStyle = "#95664a";
        c.fillRect(x, top, thing.w, 3);
        c.fillStyle = "#dcb489";
        c.fillRect(x + thing.w - 3, top + 1, 3, thing.h - 2);
      } else if (thing.kind === "stone") {
        c.fillStyle = "#7f8894";
        c.fillRect(x + 1, top + 2, thing.w - 2, thing.h - 2);
        c.fillStyle = "#a6afb9";
        c.fillRect(x + 3, top, thing.w - 6, 3);
      } else {
        c.fillStyle = "#2f7d55";
        c.fillRect(x, top + 3, thing.w, thing.h - 3);
        c.fillStyle = "#46996a";
        c.fillRect(x + 2, top, thing.w - 5, 5);
        c.fillStyle = "#e8566b";
        c.fillRect(x + 4, top + 4, 2, 2);
        c.fillRect(x + 11, top + 6, 2, 2);
      }
    }
    for (const berry of berries) {
      if (berry.taken) continue;
      const x = Math.round(berry.x - distance);
      const by = GROUND - berry.y - Math.round(Math.sin(t * 4 + berry.x) * 1.4);
      c.fillStyle = "#d63f57";
      c.fillRect(x - 2, by - 2, 5, 5);
      c.fillStyle = "#ff8ea0";
      c.fillRect(x - 1, by - 2, 2, 2);
      c.fillStyle = "#3f8f63";
      c.fillRect(x, by - 4, 2, 2);
    }
    if (hurt === 0 || Math.floor(hurt * 14) % 2 === 0) {
      const frame = y > 0 ? FOX[2] : FOX[Math.floor(t * 9) % 2];
      const top = GROUND - frame.length - Math.round(y);
      frame.forEach((line, row) => {
        [...line].forEach((pixel, column) => {
          const color = COLOR[pixel as keyof typeof COLOR];
          if (!color) return;
          c.fillStyle = color;
          c.fillRect(FOX_X + column, top + row, 1, 1);
        });
      });
    }
    // The score, as a berry and digits of 3×5 pixels.
    c.fillStyle = "#d63f57";
    c.fillRect(7, 7, 5, 5);
    c.fillStyle = "#2b2030";
    [...String(score)].forEach((digit, i) => {
      const bits = DIGITS[Number(digit)];
      for (let n = 0; n < 15; n++)
        if (bits[n] === "1")
          c.fillRect(15 + i * 4 + (n % 3), 7 + Math.floor(n / 3), 1, 1);
    });
  }

  return {
    still: 6,
    draw(ctx, w, h, t) {
      if (!pixels) return;
      // Steps of at most 1/30 s; a long pause does not play on in one go.
      let left = clamp(t - last, 0, 0.25);
      if (last === 0) left = 0.25;
      last = t;
      while (left > 0) {
        step(Math.min(left, 1 / 60), t);
        left -= 1 / 60;
      }
      paint(pixels, t);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(screen, 0, 0, w, h);
      ctx.imageSmoothingEnabled = true;
    },
    press(t) {
      pressed = t;
      if (y === 0) velocity = JUMP;
    },
  };
}

const DIGITS = [
  "111101101101111",
  "010110010010111",
  "111001111100111",
  "111001111001111",
  "101101111001001",
  "111100111001111",
  "111100111101111",
  "111001010010010",
  "111101111101111",
  "111101111001111",
];
