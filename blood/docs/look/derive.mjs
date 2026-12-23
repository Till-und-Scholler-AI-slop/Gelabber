#!/usr/bin/env node
// Derives every colour token of LOOK.md from a theme's eight colours, writes tokens.css for the
// mockups and prints the table of LOOK.md with the measured contrast. Exits 1 when a pair is under
// its ratio, so a changed rule cannot leave the document wrong.
//   node derive.mjs            write tokens.css, print the table
//   node derive.mjs --check    as above, and fail if tokens.css on disk differs
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const themes = {
  dark: { mode: "dark", background: "#17191a", panel: "#1d2021", surface: "#272b2d", rail: "#131617", text: "#eef0ee", muted: "#a4abb1", accent: "#f3b752", border: "#2c3032" },
  light: { mode: "light", background: "#f8f5f0", panel: "#f4f0e9", surface: "#ece7df", rail: "#eee9e1", text: "#252829", muted: "#5c646b", accent: "#e8a638", border: "#dcd6cc" },
};

const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const hex = (c) => "#" + c.map((n) => Math.round(n).toString(16).padStart(2, "0")).join("");
const mix = (a, b, t) => hex(rgb(a).map((n, i) => n * (1 - t) + rgb(b)[i] * t));
const lum = (h) => {
  const [r, g, b] = rgb(h).map((n) => n / 255).map((n) => (n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4));
  return r * 0.2126 + g * 0.7152 + b * 0.0722;
};
const contrast = (a, b) => {
  const [x, y] = [lum(a), lum(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
};
const worst = (fg, bgs) => Math.min(...bgs.map((bg) => contrast(fg, bg)));
const ink = (...bgs) => (worst("#ffffff", bgs) > worst("#111111", bgs) ? "#ffffff" : "#111111");
/** `fg`, moved in steps of 1 % towards white or near black until it has `ratio` on every background. */
function ensure(fg, bgs, ratio) {
  if (worst(fg, bgs) >= ratio) return fg;
  const to = worst("#ffffff", bgs) > worst("#111111", bgs) ? "#ffffff" : "#111111";
  for (let s = 1; s <= 100; s++) {
    const next = mix(fg, to, s / 100);
    if (worst(next, bgs) >= ratio) return next;
  }
  return to;
}
function hsl(h, s, l) {
  const k = (n) => (n + h / 30) % 12;
  const a = s * Math.min(l, 1 - l);
  return hex([0, 8, 4].map((n) => (l - a * Math.max(-1, Math.min(k(n) - 3, 9 - k(n), 1))) * 255));
}

export function derive(t) {
  const dark = t.mode === "dark";
  const c = {};
  c.bg = t.background;
  c.panel = t.panel;
  c.rail = t.rail;
  c.field = t.surface;
  c.raised = dark ? mix(t.panel, t.text, 0.06) : mix(t.background, "#ffffff", 0.6);
  c.hover = mix(t.panel, t.text, 0.08);
  c.pressed = mix(t.panel, t.text, 0.14);
  c.selected = mix(t.panel, t.accent, 0.18);
  c["tint-accent"] = mix(t.background, t.accent, 0.12);
  const danger = dark ? "#8f302d" : "#b33b38";
  const live0 = dark ? "#ff7b5c" : "#db5b24";
  c["tint-danger"] = mix(t.background, danger, dark ? 0.22 : 0.12);
  c["tint-live"] = mix(t.background, live0, 0.12);
  const plain = [c.bg, c.panel, c.rail, c.field, c.raised];
  const all = [...plain, c.hover, c.pressed, c.selected, c["tint-accent"], c["tint-danger"], c["tint-live"]];
  c.text = ensure(t.text, all, 4.5);
  c.muted = ensure(t.muted, all, 4.5);
  c.disabled = mix(c.muted, t.background, 0.5);
  c.accent = t.accent;
  c["on-accent"] = ink(t.accent);
  c["accent-text"] = ensure(t.accent, all, 4.5);
  c.focus = ensure(t.accent, plain, 3);
  c.danger = danger;
  c["on-danger"] = "#ffffff";
  c["danger-text"] = ensure(dark ? "#f39b98" : "#a12b29", all, 4.5);
  c["success-text"] = ensure(dark ? "#85d69b" : "#287a45", all, 4.5);
  c["warning-text"] = ensure(dark ? "#d8a657" : "#8a6420", all, 4.5);
  c.live = ensure(live0, [c.bg, c.panel, c.field], 3);
  c["on-live"] = ink(c.live);
  c["live-text"] = ensure(live0, all, 4.5);
  c.online = ensure(dark ? "#85d69b" : "#287a45", plain, 3);
  c.idle = ensure(dark ? "#d8a657" : "#a27e44", plain, 3);
  c.busy = ensure(dark ? "#e5625e" : "#c0392f", plain, 3);
  c.offline = ensure(mix(t.muted, t.background, 0.25), plain, 3);
  c.line = t.border;
  c.outline = ensure(mix(t.border, t.text, 0.35), plain, 3);
  c.media = "#0b0c0d";
  c["on-media"] = "#ffffff";
  [18, 42, 88, 145, 188, 214, 258, 322].forEach((h, i) => {
    let tile = dark ? hsl(h, 0.3, 0.3) : hsl(h, 0.45, 0.85);
    for (let s = 0; s < 20 && contrast(c.text, tile) < 4.5; s++) tile = mix(tile, t.background, 0.05);
    c[`tile-${i + 1}`] = tile;
  });
  return c;
}

// [token, what it is for, pairs that must hold: [other token, ratio]]
const rows = [
  ["bg", "the conversation and every page", []],
  ["panel", "sidebar, side pane, user panel, call bar, headers of panes", []],
  ["rail", "server rail", []],
  ["field", "fields, code, chips, skeletons, the track of a switch that is off", []],
  ["raised", "menus, popovers, dialogs, toasts, tooltips, cards", []],
  ["hover", "a row or quiet button under the pointer", []],
  ["pressed", "the same while pressed", []],
  ["selected", "the current row, tab or choice", []],
  ["tint-accent", "a message that mentions you, a notice", []],
  ["tint-danger", "an error notice, a control that is off in a call", []],
  ["tint-live", "the Live notice", []],
  ["text", "names, message text, values", [["bg", 4.5], ["panel", 4.5], ["field", 4.5], ["raised", 4.5], ["selected", 4.5], ["hover", 4.5]]],
  ["muted", "times, hints, placeholders, rows that are not current, icons", [["bg", 4.5], ["panel", 4.5], ["rail", 4.5], ["field", 4.5], ["raised", 4.5], ["selected", 4.5], ["hover", 4.5]]],
  ["disabled", "text and icon of a disabled control (no ratio asked)", []],
  ["accent", "main button, switch that is on, unread badge; never alone, it holds on-accent text or an icon", []],
  ["on-accent", "text and icon on accent", [["accent", 4.5]]],
  ["accent-text", "links, mentions, the current tab's text, accent icons", [["bg", 4.5], ["panel", 4.5], ["raised", 4.5], ["selected", 4.5], ["tint-accent", 4.5]]],
  ["focus", "the focus ring", [["bg", 3], ["panel", 3], ["rail", 3], ["field", 3], ["raised", 3]]],
  ["danger", "the button that destroys or leaves", []],
  ["on-danger", "text and icon on danger", [["danger", 4.5]]],
  ["danger-text", "error text, destructive menu items, muted microphone", [["bg", 4.5], ["panel", 4.5], ["raised", 4.5], ["tint-danger", 4.5], ["hover", 4.5]]],
  ["success-text", "\"saved\", \"connected\", a passed check", [["bg", 4.5], ["panel", 4.5], ["raised", 4.5]]],
  ["warning-text", "a warning that blocks nothing", [["bg", 4.5], ["panel", 4.5], ["raised", 4.5]]],
  ["live", "the LIVE chip, the ring of a tile that is live", [["bg", 3], ["panel", 3]]],
  ["on-live", "text on live", [["live", 4.5]]],
  ["live-text", "\"live\" as text or icon", [["bg", 4.5], ["panel", 4.5], ["tint-live", 4.5]]],
  ["online", "presence online, speaking ring, voice level", [["bg", 3], ["panel", 3], ["rail", 3]]],
  ["idle", "presence away", [["bg", 3], ["panel", 3]]],
  ["busy", "presence do not disturb", [["bg", 3], ["panel", 3]]],
  ["offline", "presence offline (a ring)", [["bg", 3], ["panel", 3]]],
  ["line", "separators between panes and rows (decoration, no ratio)", []],
  ["outline", "the edge of a field, checkbox, quiet button and off switch", [["bg", 3], ["panel", 3], ["field", 3], ["raised", 3]]],
  ["media", "behind video and pictures, in both modes", []],
  ["on-media", "names and icons on media", [["media", 4.5]]],
];

const out = Object.fromEntries(Object.entries(themes).map(([k, t]) => [k, derive(t)]));
let bad = 0;
const lines = ["| Token | Dark | Light | For | Lowest contrast (dark / light) |", "|---|---|---|---|---|"];
for (const [name, use, pairs] of rows) {
  let cell = "";
  if (pairs.length) {
    const low = (m) => {
      let w = [Infinity, "", 0];
      for (const [other, ratio] of pairs) {
        const r = contrast(out[m][name], out[m][other]);
        if (r < ratio) { bad++; console.error(`${m}: ${name} on ${other} is ${r.toFixed(2)}, needs ${ratio}`); }
        if (r / ratio < w[0] / (w[2] || 1) || w[0] === Infinity) w = [r, other, ratio];
      }
      return `${w[0].toFixed(1)} on ${w[1]}`;
    };
    cell = `${low("dark")} / ${low("light")} (needs ${[...new Set(pairs.map((p) => p[1]))].join(" or ")})`;
  }
  lines.push(`| \`${name}\` | \`${out.dark[name]}\` | \`${out.light[name]}\` | ${use} | ${cell} |`);
}
lines.push(`| \`tile-1\`…\`tile-8\` | ${[1, 2, 3, 4, 5, 6, 7, 8].map((i) => `\`${out.dark[`tile-${i}`]}\``).join(" ")} | ${[1, 2, 3, 4, 5, 6, 7, 8].map((i) => `\`${out.light[`tile-${i}`]}\``).join(" ")} | behind the letters of a person or server without a picture | text ≥ 4.5 |`);

const fixed = {
  dark: { scrim: "rgba(9, 12, 13, 0.72)", "shadow-1": "0 8px 24px rgba(0, 0, 0, 0.32)", "shadow-2": "0 16px 48px rgba(0, 0, 0, 0.5)" },
  light: { scrim: "rgba(37, 40, 41, 0.45)", "shadow-1": "0 8px 24px rgba(0, 0, 0, 0.12)", "shadow-2": "0 16px 48px rgba(0, 0, 0, 0.18)" },
};
const block = (m) => Object.entries({ ...out[m], ...fixed[m] }).map(([k, v]) => `  --lr-${k}: ${v};`).join("\n");
const css = `/* Written by derive.mjs. Do not edit: change the rule there and run it again. */
:root, [data-theme="dark"] {
  color-scheme: dark;
${block("dark")}
}
[data-theme="light"] {
  color-scheme: light;
${block("light")}
}
`;
const path = join(here, "tokens.css");
if (process.argv.includes("--check") && readFileSync(path, "utf8") !== css) { console.error("tokens.css is not what derive.mjs writes"); bad++; }
else writeFileSync(path, css);
console.log(lines.join("\n"));
process.exit(bad ? 1 : 0);
