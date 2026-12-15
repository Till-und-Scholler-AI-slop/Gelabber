// What a Live on the landing page shows: a small program that draws itself,
// at whatever size and frame rate its canvas has. Nothing here is a video,
// so the pictures stay sharp on any screen and cost no download.

export type Stream = {
  /** Draws the moment `t` (in seconds) over the whole w×h canvas. */
  draw(ctx: CanvasRenderingContext2D, w: number, h: number, t: number): void;
  /** The moment that stands for it as a still picture. A game gets there
   * only by playing. */
  readonly still: number;
  /** A press by the visitor, where the stream is a game. */
  press?(t: number): void;
};

/** A repeatable random number per index, 0…1. */
export function noise(index: number): number {
  const x = Math.sin(index * 127.1 + 311.7) * 43758.5453;
  return x - Math.floor(x);
}

export const clamp = (value: number, low = 0, high = 1) =>
  Math.min(high, Math.max(low, value));

export const lerp = (from: number, to: number, share: number) =>
  from + (to - from) * share;

/** Two `#rrggbb` colours mixed, as `rgb()`. */
export function blend(from: string, to: string, share: number): string {
  const a = Number.parseInt(from.slice(1), 16);
  const b = Number.parseInt(to.slice(1), 16);
  const part = (shift: number) =>
    Math.round(lerp((a >> shift) & 255, (b >> shift) & 255, clamp(share)));
  return `rgb(${part(16)} ${part(8)} ${part(0)})`;
}
