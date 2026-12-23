#!/usr/bin/env node
// Takes the pictures of the mockups into shots/: every page dark and light. Needs Playwright with a
// Chromium; give its folder: PLAYWRIGHT=/path/to/node_modules/playwright node shots.mjs [page…]
import { createRequire } from "node:module";
import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT ?? "playwright");
const wide = { width: 1280, height: 800, scale: 1 };
const phone = { width: 390, height: 844, scale: 2 };
const pages = { signin: wide, conversation: wide, call: wide, settings: wide, "server-settings": wide, search: wide,
  "phone-conversation": phone, "phone-call": phone };
const wanted = process.argv.slice(2).length ? process.argv.slice(2) : Object.keys(pages);
mkdirSync(join(here, "shots"), { recursive: true });
const browser = await chromium.launch();
for (const name of wanted) {
  const { width, height, scale } = pages[name];
  for (const theme of ["dark", "light"]) {
    const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: scale, reducedMotion: "reduce" });
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("requestfailed", (r) => errors.push(`not loaded: ${r.url()}`));
    await page.goto(`${pathToFileURL(join(here, `${name}.html`))}?theme=${theme}`);
    await page.evaluate(() => document.fonts.ready);
    await page.screenshot({ path: join(here, "shots", `${name}-${theme}.png`) });
    await page.close();
    if (errors.length) { console.error(`${name} ${theme}: ${errors.join("; ")}`); process.exitCode = 1; }
  }
  console.log(name);
}
await browser.close();
