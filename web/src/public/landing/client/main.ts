// What answers and what moves on the landing page. Each part looks for its
// own piece of the page; without this script the page is complete and still.

import { desktopPlatform } from "../../../pwa/desktopRelease.ts";
import { demo } from "./demo.ts";
import { features } from "./features.ts";
import { field } from "./field.ts";
import { glow } from "./glow.ts";
import { opening } from "./opening.ts";
import { gather, memory, stand } from "./passing.ts";
import { screensIn } from "./player.ts";
import { run, type Scene } from "./scenes.ts";
import { terminal } from "./terminal.ts";
import { themes } from "./themes.ts";

const find = (selector: string) =>
  document.querySelector<HTMLElement>(selector);

/** Offers this system's download at once. */
function download() {
  const platform = desktopPlatform(navigator);
  const button = find("[data-download]");
  const row = find(`[data-platform="${platform}"]`);
  const link = row?.querySelector("a");
  if (!platform || !button || !row || !link) return;
  row.toggleAttribute("data-yours", true);
  button.setAttribute("href", link.href);
  const label = button.querySelector("span");
  if (label) label.textContent = button.dataset[platform] ?? label.textContent;
}

themes();
download();
const screens = screensIn(document);
for (const app of document.querySelectorAll<HTMLElement>("[data-demo]"))
  demo(app);
features(document.body);
const shell = find("[data-terminal]");
if (shell) terminal(shell);

const scenes: Scene[] = [];
const first = find("[data-opening]");
if (first) scenes.push(opening(first, screens));
const squares = find("[data-memory]");
if (squares) scenes.push(memory(squares));
if (shell) scenes.push(stand(shell));
const room = find("[data-gather]");
if (room) scenes.push(gather(room));
run(scenes);

const app = find(".lp-app .ga");
const ground = document.querySelector<HTMLCanvasElement>("[data-field]");
if (ground) field(ground, () => app?.getBoundingClientRect() ?? null);
const light = document.querySelector<HTMLCanvasElement>("[data-glow]");
if (light && app) glow(light, app);
