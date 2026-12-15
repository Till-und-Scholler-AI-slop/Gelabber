// The parts visitors try (Features.tsx): push-to-talk, noise suppression,
// volumes, who sees which channel, and who may join.

import { noise } from "./streams/stream.ts";

const reduced = matchMedia("(prefers-reduced-motion: reduce)");

/** How loud someone is at a moment, 0 to 1: words, and breaths between. */
function voice(t: number): number {
  const phrase = Math.max(0, Math.sin(t * 0.9) + 0.55);
  const syllable =
    0.35 + 0.65 * Math.abs(Math.sin(t * 5.3 + Math.sin(t * 2.1)));
  return Math.min(1, phrase * syllable * 0.72);
}

/** Keys clattering over a fan. */
function clatter(t: number): number {
  const key = Math.floor(t * 9);
  const struck = noise(key) > 0.45 ? 1 - ((t * 9) % 1) : 0;
  return 0.13 + noise(Math.floor(t * 60)) * 0.07 + struck * 0.36;
}

const BAR_MS = 45;

/**
 * A level meter that writes itself from right to left: what is sent in the
 * accent colour, what is not in a quiet one. `sample` gives both, 0 to 1.
 */
function meter(
  canvas: HTMLCanvasElement,
  sample: (t: number) => readonly [sent: number, dropped: number],
) {
  const bars: (readonly [number, number])[] = [];
  let shown = false;
  let last = 0;
  let frame = 0;

  function draw(shift: number) {
    const ctx = canvas.getContext("2d");
    const ratio = Math.min(2, devicePixelRatio);
    const width = Math.round(canvas.clientWidth * ratio);
    const height = Math.round(canvas.clientHeight * ratio);
    if (!ctx || !width || !height) return;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    ctx.clearRect(0, 0, width, height);
    const style = getComputedStyle(canvas);
    const colors = [
      style.getPropertyValue("--lr-border-strong"),
      style.getPropertyValue("--lr-accent"),
    ];
    const step = 7 * ratio;
    const wide = 4 * ratio;
    bars.forEach(([sent, dropped], i) => {
      const x = width - (bars.length - i - 1 + shift) * step;
      if (x < -wide) return;
      // Dropped sound behind, what is sent before it.
      for (const [level, color] of [
        [dropped, colors[0]],
        [sent, colors[1]],
      ] as const) {
        if (level <= 0.01 && color !== colors[0]) continue;
        const tall = Math.max(wide, level * height * 0.92);
        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.roundRect(x, (height - tall) / 2, wide, tall, wide / 2);
        ctx.fill();
      }
    });
  }

  function tick(now: number) {
    frame = shown ? requestAnimationFrame(tick) : 0;
    if (!last || now - last > 1000) last = now - BAR_MS;
    while (now - last >= BAR_MS) {
      last += BAR_MS;
      bars.push(sample(last / 1000));
      if (bars.length > 260) bars.shift();
    }
    draw((now - last) / BAR_MS);
  }

  for (let i = 260; i > 0; i--) bars.push(sample(20 - (i * BAR_MS) / 1000));
  new IntersectionObserver(([entry]) => {
    shown = entry.isIntersecting;
    if (!shown) return;
    if (reduced.matches) draw(0);
    else if (!frame) frame = requestAnimationFrame(tick);
  }).observe(canvas);
  return {
    /** Shows a changed setting to a visitor whose meter stands still. */
    refresh() {
      if (!reduced.matches) return;
      bars.splice(0, bars.length);
      for (let i = 260; i > 0; i--) bars.push(sample(20 - (i * BAR_MS) / 1000));
      draw(0);
    },
  };
}

function pushToTalk(part: HTMLElement) {
  const key = part.querySelector<HTMLButtonElement>("[data-ptt]");
  const canvas = part.querySelector<HTMLCanvasElement>("canvas");
  if (!key || !canvas) return;
  let held = false;
  const { refresh } = meter(canvas, (t) =>
    held ? [voice(t), 0] : [0, voice(t) * 0.5],
  );
  const hold = (on: boolean) => {
    if (held === on) return;
    held = on;
    key.ariaPressed = String(on);
    part.toggleAttribute("data-talking", on);
    refresh();
  };
  key.addEventListener("pointerdown", (event) => {
    key.setPointerCapture(event.pointerId);
    hold(true);
  });
  for (const end of ["pointerup", "pointercancel", "blur"] as const)
    key.addEventListener(end, () => hold(false));
  key.addEventListener("contextmenu", (event) => event.preventDefault());
  key.addEventListener("keydown", (event) => {
    if (event.key === " " || event.key === "Enter") hold(true);
  });
  key.addEventListener("keyup", () => hold(false));

  let onScreen = false;
  new IntersectionObserver(([entry]) => {
    onScreen = entry.isIntersecting;
    if (!onScreen) hold(false);
  }).observe(key);
  const isTyping = () => document.activeElement instanceof HTMLInputElement;
  addEventListener("keydown", (event) => {
    if (event.code !== "KeyV" || event.ctrlKey || event.metaKey) return;
    if (onScreen && !isTyping()) hold(true);
  });
  addEventListener("keyup", (event) => {
    if (event.code === "KeyV") hold(false);
  });
  addEventListener("blur", () => hold(false));
}

function noiseSuppression(part: HTMLElement) {
  const toggle = part.querySelector<HTMLElement>("[data-noise]");
  const canvas = part.querySelector<HTMLCanvasElement>("canvas");
  if (!toggle || !canvas) return;
  let on = false;
  const { refresh } = meter(canvas, (t) => {
    const said = voice(t);
    const rest = clatter(t);
    // Off, everything is sent; on, the voice alone.
    return on ? [said, rest * 0.5] : [Math.min(1, Math.max(said, rest)), 0];
  });
  toggle.addEventListener("click", () => {
    on = !on;
    toggle.ariaChecked = String(on);
    refresh();
  });
}

/** Buttons of which one is pressed. */
function choice(group: Element, chosen: (button: HTMLElement) => void) {
  const buttons = [...group.querySelectorAll<HTMLElement>("button")];
  for (const button of buttons)
    button.addEventListener("click", () => {
      for (const other of buttons) other.ariaPressed = String(other === button);
      chosen(button);
    });
}

export function features(root: HTMLElement) {
  for (const part of root.querySelectorAll<HTMLElement>(".lp-part-ptt"))
    pushToTalk(part);
  for (const part of root.querySelectorAll<HTMLElement>(".lp-part-noise"))
    noiseSuppression(part);

  for (const slider of root.querySelectorAll<HTMLInputElement>(
    "[data-volume]",
  )) {
    const row = slider.closest("li");
    const update = () => {
      const output = row?.querySelector("output");
      if (output) output.textContent = `${slider.value} %`;
      slider.style.setProperty("--value", `${Number(slider.value) / 2}%`);
      row?.style.setProperty("--loud", String(Number(slider.value) / 100));
    };
    slider.addEventListener("input", update);
    update();
  }

  const roles = root.querySelector("[data-roles]");
  if (roles)
    choice(roles, (button) => {
      for (const channel of root.querySelectorAll<HTMLElement>("[data-from]"))
        channel.toggleAttribute(
          "data-hidden",
          Number(channel.dataset.from) > Number(button.dataset.rank),
        );
    });

  const kinds = root.querySelector("[data-kinds]");
  const card = root.querySelector<HTMLElement>(".lp-card");
  if (kinds && card)
    choice(kinds, (button) => {
      card.dataset.kind = button.dataset.kind;
    });
  const join = card?.querySelector("[data-join]");
  join?.addEventListener("click", () => {
    for (const label of join.querySelectorAll("span"))
      label.hidden = !label.hidden;
  });
}
