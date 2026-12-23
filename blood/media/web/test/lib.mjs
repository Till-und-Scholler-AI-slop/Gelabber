// Starts `calls serve` and headless browsers that cannot reach a real device.
import { spawn } from "node:child_process";
import { chromium, firefox, webkit } from "playwright-core";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../..", import.meta.url));

export async function startServer(http) {
  const child = spawn(`${root}/.out/calls`, ["serve", "--http", String(http), "--udp", String(http + 1), "--web", `${root}/.out/calls-web`], { stdio: ["ignore", "pipe", "inherit"] });
  await new Promise((ready, no) => { child.stdout.once("data", ready); child.once("exit", () => no(new Error("calls serve did not start: tools/build.sh calls.main"))); });
  // A test that is stopped from outside takes the server with it.
  process.once("exit", () => child.kill());
  for (const s of ["SIGTERM", "SIGINT"]) process.once(s, () => process.exit(1));
  const get = (path) => fetch(`http://127.0.0.1:${http}${path}`).then((r) => r.json());
  return { http, get, kill: () => child.kill("SIGKILL"), stop: async () => { const gone = new Promise((r) => child.once("exit", r)); await get("/stop").catch(() => child.kill()); await gone; } };
}

// Any use of a sound device or a real camera ends the test. The pages here bring their own samples.
const NO_DEVICES = () => {
  const refuse = (what) => { window.touched = [...(window.touched ?? []), what]; throw new Error(`${what} is not allowed in a test`); };
  for (const name of ["AudioContext", "webkitAudioContext", "Audio"]) if (name in window) window[name] = class { constructor() { refuse(name); } };
  if (navigator.mediaDevices) {
    navigator.mediaDevices.getUserMedia = async () => refuse("getUserMedia");
    navigator.mediaDevices.getDisplayMedia = async () => refuse("getDisplayMedia");
  }
};

export async function launch(name) {
  if (name === "chromium") return chromium.launch({ args: ["--disable-audio-output", "--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream", "--mute-audio"] });
  return name === "firefox" ? firefox.launch() : webkit.launch();
}

export async function openPage(browser, name, server, devices = NO_DEVICES) {
  const page = await (await browser.newContext()).newPage();
  page.on("pageerror", (e) => console.log(`  ${name}: ${e.message}`));
  await page.addInitScript(devices);
  await page.goto(`http://127.0.0.1:${server.http}/`);
  return page;
}

export const at = (xs, p) => { const s = [...xs].sort((a, b) => a - b); return s.length ? s[Math.min(s.length - 1, Math.floor(s.length * p))] : NaN; };
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Asks until the answer is something, for at most 15 s.
export async function until(ask, what) {
  for (const end = Date.now() + 15_000; Date.now() < end; await sleep(100)) { const x = await ask(); if (x) return x; }
  throw new Error(`never: ${what}`);
}
