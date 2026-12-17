// The light behind the app in the first scene: the colours its Lives show
// right now, small and blurred (opening.css), so the app shines onto the
// page. Only colour shines: what is grey, black or white stays clear, or a
// dark Live would lie on a light page as a stain.

const WIDTH = 32;
const HEIGHT = 20;
const EVERY_MS = 100;
/** How much of a new picture goes into the light, so changes fade. */
const FADE = 0.25;

const reduced = matchMedia("(prefers-reduced-motion: reduce)");

export function glow(canvas: HTMLCanvasElement, app: HTMLElement) {
  const ctx = canvas.getContext("2d");
  const small = document.createElement("canvas");
  const pen = small.getContext("2d", { willReadFrequently: true });
  if (!ctx || !pen) return;
  for (const { canvas: each } of [ctx, pen]) {
    each.width = WIDTH;
    each.height = HEIGHT;
  }
  const shown = ctx.createImageData(WIDTH, HEIGHT);
  /** The light so far: red, green, blue times their strength, strength. */
  const light = new Float32Array(WIDTH * HEIGHT * 4);
  let timer = 0;

  function shine() {
    if (!ctx || !pen) return;
    const lives = [
      ...app.querySelectorAll<HTMLCanvasElement>("canvas[data-playing]"),
    ]
      .map((live) => ({ live, place: live.getBoundingClientRect() }))
      .filter(({ place }) => place.width > 0);
    if (!lives.length) return;
    // The Lives together fill the light, so it leaves on every side.
    const left = Math.min(...lives.map(({ place }) => place.left));
    const top = Math.min(...lives.map(({ place }) => place.top));
    const across =
      WIDTH / (Math.max(...lives.map(({ place }) => place.right)) - left);
    const down =
      HEIGHT / (Math.max(...lives.map(({ place }) => place.bottom)) - top);
    pen.clearRect(0, 0, WIDTH, HEIGHT);
    for (const { live, place } of lives)
      pen.drawImage(
        live,
        (place.left - left) * across,
        (place.top - top) * down,
        place.width * across,
        place.height * down,
      );
    const { data } = pen.getImageData(0, 0, WIDTH, HEIGHT);
    for (let i = 0; i < data.length; i += 4) {
      const most = Math.max(data[i], data[i + 1], data[i + 2]);
      const least = Math.min(data[i], data[i + 1], data[i + 2]);
      const strength = Math.min(1, (most - least) / 130);
      // As bright as the colour goes: light adds, it never darkens.
      const full = most ? 255 / most : 0;
      for (let part = 0; part < 4; part++) {
        const next = part < 3 ? data[i + part] * full * strength : strength;
        light[i + part] += (next - light[i + part]) * FADE;
      }
      const now = light[i + 3] || 1;
      for (let part = 0; part < 3; part++)
        shown.data[i + part] = light[i + part] / now;
      shown.data[i + 3] = light[i + 3] * 255;
    }
    ctx.putImageData(shown, 0, 0);
  }

  new IntersectionObserver(([entry]) => {
    clearInterval(timer);
    if (entry.isIntersecting && !reduced.matches)
      timer = window.setInterval(shine, EVERY_MS);
  }).observe(canvas);
}
