// The still pictures of the landing page's Lives, for browsers without a
// script and until it runs: one moment of each stream
// (src/public/landing/client/streams/), drawn by the stream's own code.
// Run in web/ after a change to a stream:
//   node scripts/landing/posters.mjs
// GELABBER_PARITY_BROWSER names the Chromium binary.
/* global process, URL, document */
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright";
import { createServer } from "vite";

const web = new URL("../..", import.meta.url).pathname;

const server = await createServer({
  configFile: false,
  root: web,
  logLevel: "error",
  server: { port: 5398 },
  appType: "custom",
});
server.middlewares.use("/blank", (_, response) => {
  response.setHeader("content-type", "text/html");
  response.end(
    "<!doctype html><link rel=stylesheet href=/src/public/public.css>",
  );
});
await server.listen();
const browser = await chromium.launch({
  executablePath: process.env.GELABBER_PARITY_BROWSER ?? "/usr/bin/chromium",
});
const page = await browser.newPage();
await page.goto("http://localhost:5398/blank");
for (const name of ["drive", "code", "paint", "runner", "beat"]) {
  const data = await page.evaluate(async (name) => {
    await document.fonts.load("600 20px 'Gelabber Inter'");
    const streams = `/src/public/landing/client/streams/${name}.ts`;
    const stream = (await import(streams))[name]();
    const canvas = document.createElement("canvas");
    canvas.width = 960;
    canvas.height = 540;
    const ctx = canvas.getContext("2d");
    // A game gets to its moment by playing.
    for (let t = 0; t <= stream.still; t += 1 / 60)
      stream.draw(ctx, 960, 540, t);
    return canvas.toDataURL("image/webp", 0.82).split(",")[1];
  }, name);
  writeFileSync(
    join(web, `public/images/landing/live-${name}.webp`),
    data,
    "base64",
  );
}
await browser.close();
await server.close();
process.exit(0);
