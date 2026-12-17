// Mira's Live: a drive along the coast at dusk. A road of segments seen in
// perspective, drawn from the horizon forward.

import { blend, clamp, lerp, noise, type Stream } from "./stream.ts";

const SEGMENT = 4;
const AHEAD = 150;
const SPEED = 46;
const ROAD = 7.2;
const CAMERA_HEIGHT = 2.1;
const DEPTH = 0.92;
/** How far the dashboard keeps from the sides, in hundredths of the
 * height: a window that is not 16:9 cuts them off. */
const EDGE = 15;

/** How hard the road bends, and how high it lies, at a segment. */
const bend = (i: number) =>
  Math.sin(i * 0.021) * 0.9 + Math.sin(i * 0.0083 + 2) * 1.3;
const height = (i: number) =>
  Math.sin(i * 0.027) * 5.5 + Math.sin(i * 0.011 + 1) * 9;

const SKY = ["#1d2b4f", "#57507f", "#c9737a", "#f6b184"] as const;
const HAZE = "#d98f83";

type Point = { x: number; y: number; scale: number };

function ridge(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  horizon: number,
  shift: number,
  rise: number,
  seed: number,
  color: string,
) {
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.moveTo(0, horizon + h * 0.02);
  const step = w / 90;
  for (let x = 0; x <= w + step; x += step) {
    const u = x / w + shift;
    const peak =
      Math.sin(u * 5.1 + seed) * 0.42 +
      Math.sin(u * 11.7 + seed * 2.3) * 0.26 +
      Math.sin(u * 27.3 + seed * 0.7) * 0.11 +
      Math.abs(Math.sin(u * 16.1 + seed * 1.9)) * 0.22;
    ctx.lineTo(x, horizon - h * rise * (0.62 + peak * 0.5));
  }
  ctx.lineTo(w, horizon + h * 0.02);
  ctx.fill();
}

function pine(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  size: number,
  color: string,
  trunk: string,
) {
  ctx.fillStyle = trunk;
  ctx.fillRect(x - size * 0.025, y - size * 0.16, size * 0.05, size * 0.17);
  ctx.fillStyle = color;
  for (let tier = 0; tier < 4; tier++) {
    const top = y - size * (1 - tier * 0.19);
    const wide = size * (0.13 + tier * 0.055);
    ctx.beginPath();
    ctx.moveTo(x, top);
    ctx.lineTo(x + wide, top + size * 0.33);
    ctx.lineTo(x - wide, top + size * 0.33);
    ctx.fill();
  }
}

function car(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  t: number,
  turn: number,
) {
  const s = h * 0.0043;
  ctx.save();
  ctx.translate(
    w / 2 - turn * w * 0.018,
    h * 0.93 + Math.sin(t * 31) * h * 0.0011,
  );
  ctx.rotate(turn * 0.012);
  ctx.scale(s, s);
  // Shadow on the road.
  ctx.fillStyle = "rgb(10 12 24 / 0.55)";
  ctx.beginPath();
  ctx.ellipse(0, 1, 41, 5, 0, 0, Math.PI * 2);
  ctx.fill();
  // Tyres.
  ctx.fillStyle = "#12141d";
  ctx.beginPath();
  ctx.roundRect(-35, -12, 12, 14, 2.5);
  ctx.roundRect(23, -12, 12, 14, 2.5);
  ctx.fill();
  // Body: shoulders, then the cabin set in.
  const paint = ctx.createLinearGradient(0, -44, 0, -4);
  paint.addColorStop(0, "#f7e4cf");
  paint.addColorStop(0.5, "#e9b98f");
  paint.addColorStop(1, "#9a5f55");
  ctx.fillStyle = paint;
  ctx.beginPath();
  ctx.moveTo(-36, -8);
  ctx.bezierCurveTo(-39, -18, -37, -25, -30, -27);
  ctx.lineTo(30, -27);
  ctx.bezierCurveTo(37, -25, 39, -18, 36, -8);
  ctx.quadraticCurveTo(34, -4, 28, -4);
  ctx.lineTo(-28, -4);
  ctx.quadraticCurveTo(-34, -4, -36, -8);
  ctx.fill();
  ctx.beginPath();
  ctx.moveTo(-28, -26);
  ctx.bezierCurveTo(-24, -38, -20, -43, -13, -43.5);
  ctx.lineTo(13, -43.5);
  ctx.bezierCurveTo(20, -43, 24, -38, 28, -26);
  ctx.fill();
  // Rear window, the sky in it.
  const glass = ctx.createLinearGradient(0, -41, 0, -27);
  glass.addColorStop(0, "#2a3358");
  glass.addColorStop(1, "#b9716f");
  ctx.fillStyle = glass;
  ctx.beginPath();
  ctx.moveTo(-23, -27.5);
  ctx.bezierCurveTo(-20, -36, -17, -40.4, -11, -40.7);
  ctx.lineTo(11, -40.7);
  ctx.bezierCurveTo(17, -40.4, 20, -36, 23, -27.5);
  ctx.fill();
  // Lamps, the plate and the bumper's lower edge.
  ctx.fillStyle = "#32212b";
  ctx.beginPath();
  ctx.roundRect(-34, -22, 68, 6.4, 3.2);
  ctx.fill();
  ctx.shadowColor = "#ff4a3d";
  ctx.shadowBlur = 9 * s;
  ctx.fillStyle = "#ff5a48";
  ctx.beginPath();
  ctx.roundRect(-32.5, -20.8, 17, 4, 2);
  ctx.roundRect(15.5, -20.8, 17, 4, 2);
  ctx.fill();
  ctx.shadowBlur = 0;
  ctx.fillStyle = "#f4efe6";
  ctx.beginPath();
  ctx.roundRect(-9, -14, 18, 4.6, 0.8);
  ctx.fill();
  ctx.fillStyle = "#1d2433";
  ctx.font = "700 3.7px ui-monospace, Menlo, Consolas, monospace";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText("GE L 604", 0, -11.6, 15.6);
  ctx.fillStyle = "#3a2531";
  ctx.beginPath();
  ctx.roundRect(-27, -7.6, 54, 3.6, 1.6);
  ctx.fill();
  ctx.restore();
}

function dashboard(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  t: number,
) {
  const unit = h / 100;
  const speed = Math.round(
    164 + Math.sin(t * 0.5) * 17 + Math.sin(t * 1.7) * 4,
  );
  ctx.textAlign = "right";
  ctx.textBaseline = "alphabetic";
  ctx.fillStyle = "#fff";
  ctx.font = `600 ${7.4 * unit}px "Gelabber Inter", system-ui, sans-serif`;
  ctx.fillText(String(speed), w - (EDGE + 8) * unit, h - 8 * unit);
  ctx.font = `500 ${2.7 * unit}px "Gelabber Inter", system-ui, sans-serif`;
  ctx.fillStyle = "rgb(255 255 255 / 0.75)";
  ctx.fillText("km/h", w - EDGE * unit, h - 8 * unit);
  // The rev counter: 24 fine marks, lit up to the engine's speed.
  const revs = clamp(
    0.62 + Math.sin(t * 1.7) * 0.2 + noise(Math.floor(t * 12)) * 0.03,
  );
  for (let i = 0; i < 24; i++) {
    const lit = i / 24 < revs;
    ctx.fillStyle = lit
      ? i > 19
        ? "#ff6a55"
        : "#ffffff"
      : "rgb(255 255 255 / 0.25)";
    ctx.fillRect(
      w - (EDGE + (23 - i) * 0.95 + 0.4) * unit,
      h - (17.2 + i * 0.09) * unit,
      0.42 * unit,
      (2 + i * 0.09) * unit,
    );
  }
  const seconds = 71 + (t % 60);
  const time = `${Math.floor(seconds / 60)}:${(seconds % 60).toFixed(2).padStart(5, "0")}`;
  ctx.textAlign = "right";
  ctx.fillStyle = "#fff";
  ctx.font = `600 ${3.4 * unit}px "Gelabber Inter", system-ui, sans-serif`;
  ctx.fillText(time, w - EDGE * unit, 18 * unit);
}

export function drive(): Stream {
  return {
    still: 6,
    draw(ctx, w, h, t) {
      const horizon = h * 0.46;
      const distance = t * SPEED;
      const base = Math.floor(distance / SEGMENT);
      const offset = distance % SEGMENT;
      const heading = distance * 0.0004;

      const sky = ctx.createLinearGradient(0, 0, 0, horizon);
      SKY.forEach((color, i) => sky.addColorStop(i / (SKY.length - 1), color));
      ctx.fillStyle = sky;
      ctx.fillRect(0, 0, w, h);

      // The sun, low over the water.
      const sunX = w * (0.62 - Math.sin(heading * 3) * 0.12);
      const sunY = horizon - h * 0.2;
      const glow = ctx.createRadialGradient(sunX, sunY, 0, sunX, sunY, h * 0.5);
      glow.addColorStop(0, "rgb(255 225 178 / 0.85)");
      glow.addColorStop(0.25, "rgb(255 183 138 / 0.35)");
      glow.addColorStop(1, "rgb(255 183 138 / 0)");
      ctx.fillStyle = glow;
      ctx.fillRect(0, 0, w, h);
      ctx.fillStyle = "#ffe9c4";
      ctx.beginPath();
      ctx.arc(sunX, sunY, h * 0.062, 0, Math.PI * 2);
      ctx.fill();

      // Thin clouds, then three ridges, the far ones paler.
      for (let i = 0; i < 7; i++) {
        const x =
          ((noise(i) * 1.4 + t * 0.002 * (1 + noise(i + 9))) % 1.4) - 0.2;
        const y = horizon * (0.18 + noise(i + 20) * 0.5);
        ctx.fillStyle = `rgb(255 214 190 / ${0.1 + noise(i + 40) * 0.16})`;
        ctx.beginPath();
        ctx.ellipse(
          x * w,
          y,
          w * (0.08 + noise(i + 60) * 0.1),
          h * 0.006,
          0,
          0,
          7,
        );
        ctx.fill();
      }
      // The land between the last hill and the first bit of road in sight.
      ctx.fillStyle = blend("#3c3a55", HAZE, 0.5);
      ctx.fillRect(0, horizon, w, h - horizon);
      ridge(ctx, w, h, horizon, heading * 0.5, 0.2, 1.3, "#a4687f");
      ridge(ctx, w, h, horizon, heading * 0.9, 0.14, 4.1, "#744f74");
      ridge(ctx, w, h, horizon, heading * 1.6, 0.085, 7.7, "#453a61");

      // The road, projected segment by segment. x adds up the bends.
      const cameraY = lerp(height(base), height(base + 1), offset / SEGMENT);
      const points: Point[] = [];
      let x = 0;
      let dx = -bend(base) * 0.012 * (offset / SEGMENT);
      for (let n = 0; n <= AHEAD; n++) {
        const z = Math.max(0.35, n * SEGMENT - offset);
        const scale = DEPTH / z;
        points.push({
          x: w / 2 + x * scale * h * 0.9,
          y:
            horizon +
            (CAMERA_HEIGHT - (height(base + n) - cameraY)) * scale * h * 0.9,
          scale: scale * h * 0.9,
        });
        x += dx;
        dx += bend(base + n) * 0.012;
      }
      for (let n = AHEAD - 1; n >= 0; n--) {
        const far = points[n + 1];
        const near = points[n];
        const i = base + n;
        const haze = clamp(n / AHEAD) ** 1.6 * 0.92;
        const strip = Math.floor(i / 3) % 2 === 0;
        if (near.y > far.y) {
          const quad = (left: number, right: number, color: string) => {
            ctx.fillStyle = color;
            ctx.beginPath();
            ctx.moveTo(far.x + left * far.scale, far.y);
            ctx.lineTo(far.x + right * far.scale, far.y);
            ctx.lineTo(near.x + right * near.scale, near.y + 0.6);
            ctx.lineTo(near.x + left * near.scale, near.y + 0.6);
            ctx.fill();
          };
          const ground = blend(strip ? "#3c3a55" : "#37354f", HAZE, haze);
          ctx.fillStyle = ground;
          ctx.fillRect(0, far.y, w, near.y - far.y + 1);
          const half = ROAD / 2;
          const kerb = blend(strip ? "#efe3d6" : "#b4534f", HAZE, haze);
          quad(-half - 0.5, -half, kerb);
          quad(half, half + 0.5, kerb);
          quad(-half, half, blend("#2a2a3d", HAZE, haze));
          quad(-half + 0.28, -half + 0.42, blend("#d8cfd0", HAZE, haze));
          quad(half - 0.42, half - 0.28, blend("#d8cfd0", HAZE, haze));
          if (i % 6 < 3) quad(-0.08, 0.08, blend("#efe7df", HAZE, haze));
        }
        // What stands beside the road: posts with reflectors, then pines.
        if (i % 5 === 0 && n > 1)
          for (const side of [-1, 1]) {
            const px = near.x + side * (ROAD / 2 + 1.2) * near.scale;
            const size = near.scale * 0.95;
            ctx.fillStyle = blend("#ece4dc", HAZE, haze);
            ctx.fillRect(px - size * 0.06, near.y - size, size * 0.12, size);
            ctx.fillStyle = blend("#ff7a4d", HAZE, haze * 0.6);
            ctx.fillRect(
              px - size * 0.06,
              near.y - size * 0.86,
              size * 0.12,
              size * 0.16,
            );
          }
        if (noise(i) > 0.45 && n > 1) {
          const side = noise(i + 500) > 0.5 ? 1 : -1;
          const away = ROAD / 2 + 4.5 + noise(i + 900) * 22;
          const size = (6 + noise(i + 300) * 6) * near.scale;
          const px = near.x + side * away * near.scale;
          if (px > -size && px < w + size)
            pine(
              ctx,
              px,
              near.y + size * 0.01,
              size,
              blend(noise(i + 70) > 0.5 ? "#23284a" : "#2b3054", HAZE, haze),
              blend("#1a1c33", HAZE, haze),
            );
        }
      }
      car(ctx, w, h, t, bend(base + 8));
      dashboard(ctx, w, h, t);
    },
  };
}
