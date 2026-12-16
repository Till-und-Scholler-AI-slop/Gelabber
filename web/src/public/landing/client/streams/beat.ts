// Kai's Live: a step sequencer that plays a bar of sixteen steps. A lit pad
// jumps when the playhead passes it, and the loudness of the bar runs
// through the band above.

import { blend, clamp, type Stream } from "./stream.ts";

const W = 1600;
const H = 900;
const STEPS = 16;
/** Seconds per step at 92 beats per minute. */
const STEP = 60 / 92 / 4;

const ROWS = [
  { name: "Kick", color: "#ff7a59", pads: "x.....x.x.x.....", loud: 1 },
  { name: "Snare", color: "#ffc857", pads: "....x.......x..x", loud: 0.8 },
  { name: "Hat", color: "#7fd8be", pads: "x.x.x.xxx.x.x.x.", loud: 0.3 },
  { name: "Bass", color: "#8fa8ff", pads: "x..x..x...x..x..", loud: 0.7 },
  { name: "Keys", color: "#d59bf6", pads: "..x...x.....x.x.", loud: 0.5 },
] as const;

const GROUND = "#1b1830";
const PANEL = "#26223f";
const PAD = "#37325a";

const LEFT = 250;
const TOP = 330;
const PITCH_X = (W - LEFT - 70) / STEPS;
const PITCH_Y = 104;

/** How hard a row sounds at a moment: struck by its pads, then dying away. */
function struck(row: number, at: number): number {
  const { pads } = ROWS[row];
  let loud = 0;
  for (let back = 0; back < 4; back++) {
    const step = Math.floor(at) - back;
    if (pads[((step % STEPS) + STEPS) % STEPS] === "x")
      loud = Math.max(loud, Math.exp(-(at - step) * 1.5));
  }
  return loud;
}

/** The loudness of all rows together. */
const level = (at: number) =>
  clamp(
    ROWS.reduce((sum, { loud }, row) => sum + struck(row, at) * loud, 0) / 2,
  );

export function beat(): Stream {
  return {
    still: STEP * 22.3,
    draw(ctx, w, h, t) {
      const at = t / STEP;
      const step = at % STEPS;
      ctx.setTransform(w / W, 0, 0, h / H, 0, 0);
      ctx.fillStyle = GROUND;
      ctx.fillRect(0, 0, W, H);

      // The band: the last two bars, newest on the right.
      ctx.fillStyle = PANEL;
      ctx.beginPath();
      ctx.roundRect(50, 50, W - 100, 220, 22);
      ctx.fill();
      const bars = 124;
      for (let i = 0; i < bars; i++) {
        const when = Math.floor(at * 4) / 4 - (bars - 1 - i) / 4;
        const tall = 10 + level(when) * 168;
        ctx.fillStyle = blend("#6a5acd", "#ff7a59", i / bars);
        ctx.beginPath();
        ctx.roundRect(74 + i * 11.75, 160 - tall / 2, 7, tall, 3.5);
        ctx.fill();
      }

      ctx.font = "600 30px 'Gelabber Inter', sans-serif";
      ctx.textBaseline = "middle";
      ROWS.forEach(({ name, color, pads }, row) => {
        const y = TOP + row * PITCH_Y;
        const loud = struck(row, at);
        ctx.fillStyle = blend("#8b86ad", "#ffffff", loud);
        ctx.fillText(name, 92, y + 42);
        ctx.fillStyle = blend(PAD, color, loud);
        ctx.beginPath();
        ctx.arc(64, y + 41, 8, 0, Math.PI * 2);
        ctx.fill();
        for (let i = 0; i < STEPS; i++) {
          const lit = pads[i] === "x";
          const since = (step - i + STEPS) % STEPS;
          const hit = since < 3 ? Math.exp(-since * 1.6) : 0;
          const grow = lit ? hit * 7 : 0;
          ctx.fillStyle = lit
            ? blend(color, "#ffffff", hit * 0.75)
            : blend(PAD, "#5a5390", hit * 0.8 + (i % 4 === 0 ? 0.22 : 0));
          ctx.beginPath();
          ctx.roundRect(
            LEFT + i * PITCH_X - grow,
            y - grow,
            PITCH_X - 14 + grow * 2,
            PITCH_Y - 20 + grow * 2,
            14,
          );
          ctx.fill();
        }
      });
      ctx.setTransform(1, 0, 0, 1, 0, 0);
    },
  };
}
