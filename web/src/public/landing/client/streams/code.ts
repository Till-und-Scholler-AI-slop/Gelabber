// Jonas's Live: the editor in which he writes the game Ada is playing
// (runner.ts). The lines type themselves, the tests run, and it starts
// over. Code is the same in both languages.

import type { Stream } from "./stream.ts";

const LINES = [
  "import { GRAVITY, JUMP } from './world.ts';",
  "",
  "/** One step of the fox, `dt` seconds long. */",
  "export function step(fox: Fox, dt: number): Fox {",
  "  const speed = fox.speed - GRAVITY * dt;",
  "  const y = Math.max(0, fox.y + speed * dt);",
  "  return { ...fox, y, speed: y > 0 ? speed : 0 };",
  "}",
  "",
  "export function jump(fox: Fox): Fox {",
  "  if (fox.y > 0) return fox;",
  "  return { ...fox, speed: JUMP };",
  "}",
  "",
  "export const hits = (fox: Fox, log: Box) =>",
  "  fox.x + 12 > log.x && fox.y < log.height;",
] as const;

const OUTPUT = [
  ["$ npm test", "#d7dae0"],
  ["  ✓ the fox lands on its feet", "#8fce9b"],
  ["  ✓ no second jump in the air", "#8fce9b"],
  ["  ✓ a log stops the fox", "#8fce9b"],
  ["  3 passed (212 ms)", "#8b92a0"],
] as const;

const FILES = ["world.ts", "fox.ts", "berries.ts", "garden.ts", "main.ts"];

const TOKENS =
  /(\/\*\*.*\*\/)|('[^']*')|\b(import|from|export|function|const|return|if)\b|\b(Fox|Box|Math)\b|\b([A-Z]{3,})\b|\b(\d+)\b|(\w+)(?=\()|([{}()[\];:,=<>?*+.-]+)/g;
const TOKEN_COLORS = [
  "#7d8594",
  "#a9d39e",
  "#c5a3ea",
  "#efc374",
  "#f09a82",
  "#f09a82",
  "#8dbcf0",
  "#9aa2b1",
];

/** A line as runs of text with their colours. */
function runs(line: string): [string, string][] {
  const found: [string, string][] = [];
  let at = 0;
  for (const match of line.matchAll(TOKENS)) {
    if (match.index > at) found.push([line.slice(at, match.index), "#d7dae0"]);
    const group = match.slice(1).findIndex((text) => text !== undefined);
    found.push([match[0], TOKEN_COLORS[group]]);
    at = match.index + match[0].length;
  }
  if (at < line.length) found.push([line.slice(at), "#d7dae0"]);
  return found;
}

const COLORED = LINES.map(runs);
const TYPED = LINES.reduce((sum, line) => sum + line.length + 6, 0);
const PER_SECOND = 21;
/** The already written part a visitor finds. */
const START = 0.42;
const WRITING = (TYPED * (1 - START)) / PER_SECOND;
const CYCLE = WRITING + 9;
const MONO = "ui-monospace, 'Cascadia Code', Menlo, Consolas, monospace";

export function code(): Stream {
  return {
    still: 9,
    draw(ctx, w, h, t) {
      const s = h / 720;
      const now = t % CYCLE;
      const written = TYPED * START + Math.min(now, WRITING) * PER_SECOND;
      const after = now - WRITING;
      ctx.fillStyle = "#1c2028";
      ctx.fillRect(0, 0, w, h);
      ctx.textBaseline = "middle";
      ctx.textAlign = "left";

      // The files on the left.
      const side = 216 * s;
      ctx.fillStyle = "#171a21";
      ctx.fillRect(0, 0, side, h);
      ctx.font = `600 ${15 * s}px "Gelabber Inter", system-ui, sans-serif`;
      ctx.fillStyle = "#7d8594";
      ctx.fillText("fox", 26 * s, 34 * s);
      ctx.font = `500 ${17 * s}px "Gelabber Inter", system-ui, sans-serif`;
      FILES.forEach((file, i) => {
        const y = (78 + i * 38) * s;
        if (file === "fox.ts") {
          ctx.fillStyle = "#262b36";
          ctx.beginPath();
          ctx.roundRect(12 * s, y - 17 * s, side - 24 * s, 34 * s, 6 * s);
          ctx.fill();
        }
        ctx.fillStyle = file === "fox.ts" ? "#eef0f4" : "#8b92a0";
        ctx.fillText(file, 26 * s, y);
      });

      // The code.
      const size = 20.5 * s;
      const line = 31.5 * s;
      const left = side + 74 * s;
      const top = 40 * s;
      ctx.font = `500 ${size}px ${MONO}`;
      const letter = ctx.measureText("0").width;
      let rest = written;
      let cursor = { x: left, row: 0 };
      COLORED.forEach((parts, row) => {
        if (rest <= 0) return;
        const y = top + row * line;
        ctx.textAlign = "right";
        ctx.fillStyle = "#4d5462";
        ctx.fillText(String(row + 1), left - 26 * s, y);
        ctx.textAlign = "left";
        let column = 0;
        for (const [text, color] of parts) {
          const shown = text.slice(0, Math.max(0, Math.floor(rest) - column));
          if (!shown) break;
          ctx.fillStyle = color;
          ctx.fillText(shown, left + column * letter, y);
          column += shown.length;
          if (shown.length < text.length) break;
        }
        cursor = { x: left + column * letter, row };
        rest -= LINES[row].length + 6;
      });
      if (after < 0 || Math.floor(after * 1.9) % 2 === 0) {
        ctx.fillStyle = "#efc374";
        ctx.fillRect(
          cursor.x + s,
          top + cursor.row * line - 13 * s,
          2.6 * s,
          26 * s,
        );
      }

      // The terminal under it, once the last line stands.
      const panel = h - 176 * s;
      ctx.fillStyle = "#14171d";
      ctx.fillRect(side, panel, w - side, h - panel);
      ctx.fillStyle = "#2a2f3a";
      ctx.fillRect(side, panel, w - side, Math.max(1, s));
      ctx.font = `500 ${18 * s}px ${MONO}`;
      OUTPUT.forEach(([text, color], i) => {
        const due = i === 0 ? 0.5 : 1.7 + i * 0.28;
        const typed =
          i === 0 ? text.slice(0, Math.max(2, 2 + (after - due) * 12)) : text;
        if (i > 0 && after < due) return;
        ctx.fillStyle = color;
        ctx.fillText(typed, side + 26 * s, panel + (30 + i * 29) * s);
      });
    },
  };
}
