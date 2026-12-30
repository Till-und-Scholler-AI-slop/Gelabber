// Lazy parts in a real engine, without a server: headless Chromium runs the
// built app from a made-up origin; its files, /api and the gateway are
// answered from here. It checks what the unit tests cannot see:
//  - the first screen asks for none of the lazy chunks, and the workspace
//    fetches all of them once its first reads are there and the browser is
//    idle;
//  - voice room, a settings area and the server settings render through
//    their parts;
//  - a chunk the server no longer has (as after a deploy) shows an error in
//    place, with no automatic reload, and "Seite neu laden" recovers.
// Run in web/: node scripts/smoke-lazy-parts.mjs
// GELABBER_WEB_DIST names an app already built (scripts/built-app.mjs).
// GELABBER_LAZY_BROWSER_EXECUTABLE names a Chromium other than Playwright's.
/* global process, console, window, URL, performance */
import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { builtApp } from "./built-app.mjs";
import {
  SERVER,
  channel,
  commonAnswer,
  id,
  member,
  person,
  serverDetail,
  serverRow,
} from "./smoke-api.mjs";

const web = fileURLToPath(new URL("..", import.meta.url));
// Every lazy part of the app, by the module its chunk is named after: each
// `lazyPart(() => import("./X.tsx")...)` in src. A new part joins by itself.
const parts = [];
for (const file of await readdir(join(web, "src"), { recursive: true })) {
  if (!/\.tsx?$/.test(file) || /\.test\.tsx?$/.test(file)) continue;
  const text = await readFile(join(web, "src", file), "utf8");
  for (const [, module] of text.matchAll(
    /lazyPart\(\s*\(\)\s*=>\s*import\("[^"]*\/(\w+)\.tsx?"\)/g,
  ))
    parts.push(module);
}
assert.ok(parts.length > 0, "found no lazyPart() in src");
const partChunk = new RegExp(`/(${parts.join("|")})-[^/]*\\.js$`);
const ORIGIN = "https://lazy.test";
const ME = id(6),
  JONAS = id(7),
  TEXT = id(201),
  VOICE = id(202);
const permissions = [
  "send_messages",
  "send_files",
  "join_voice",
  "manage_server",
];
const server = serverRow({
  name: "Wohnzimmer",
  owner_id: ME,
  role: "owner",
  permissions,
});
const detail = serverDetail(
  server,
  [channel(TEXT, "allgemein", "text"), channel(VOICE, "Sofa", "voice")],
  [member(ME, "Lena", { role: "owner" }), member(JONAS, "Jonas")],
);
function answer(path) {
  if (path.endsWith("/messages")) return { messages: [], has_more: false };
  if (
    path.endsWith("/invites") ||
    path.endsWith("/bans") ||
    path.endsWith("/members/joins")
  )
    return [];
  return commonAnswer(path, { user: person(ME, "Lena"), server, detail }) ?? {};
}
const { out, files, remove } = await builtApp("lazy");
let browser;
const problems = [];
try {
  browser = await chromium.launch({
    executablePath: process.env.GELABBER_LAZY_BROWSER_EXECUTABLE || undefined,
    headless: true,
  });
  async function open(path, block, { queueIdle = false } = {}) {
    const context = await browser.newContext({
      viewport: { width: 1280, height: 800 },
      locale: "de-DE",
      serviceWorkers: "block",
    });
    const requested = [];
    const blocked = { on: !!block };
    await context.route("**/*", async (route) => {
      const url = new URL(route.request().url());
      if (url.origin !== ORIGIN) return route.abort();
      if (url.pathname.startsWith("/api/"))
        return route.fulfill({
          contentType: "application/json",
          body: JSON.stringify(answer(url.pathname)),
        });
      requested.push(url.pathname);
      if (blocked.on && block?.test(url.pathname))
        return route.fulfill({ status: 404, body: "gone" });
      return route.fulfill({
        path: join(out, files.has(url.pathname) ? url.pathname : "index.html"),
      });
    });
    await context.routeWebSocket(/\/ws(\?|$)/, (socket) =>
      socket.onMessage((raw) => {
        const f = JSON.parse(raw);
        if (f.op === "s")
          socket.send(JSON.stringify({ op: "ok", s: f.s, c: f.c, n: 0 }));
      }),
    );
    // The browser's idle callbacks wait until the test lets them run, so
    // what the first screen asks for is told apart from the idle preload.
    if (queueIdle)
      await context.addInitScript(() => {
        const queued = new Map();
        let next = 0;
        window.requestIdleCallback = (callback) => {
          queued.set(++next, callback);
          return next;
        };
        window.cancelIdleCallback = (id) => queued.delete(id);
        window.idleWaits = () => queued.size > 0;
        window.releaseIdle = () => {
          const callbacks = [...queued.values()];
          queued.clear();
          for (const callback of callbacks)
            callback({ didTimeout: false, timeRemaining: () => 50 });
        };
      });
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    page.on("pageerror", (e) => problems.push(e.message));
    await page.goto(`${ORIGIN}${path}`);
    return { context, page, requested, blocked };
  }
  // 1. Text channel: the first screen asks for no lazy chunk, and the
  // workspace fetches all of them once the browser is idle.
  {
    const { context, page, requested } = await open(
      `/s/${SERVER}/c/${TEXT}`,
      undefined,
      { queueIdle: true },
    );
    await page.locator(".lr-composer textarea").waitFor();
    assert.deepEqual(
      requested.filter((p) => partChunk.test(p)),
      [],
      "the first screen asked for lazy chunks",
    );
    await page.waitForFunction(() => window.idleWaits());
    await page.evaluate(() => window.releaseIdle());
    // The workspace preloads every part once the browser is idle. On a
    // timeout the comparison below names the parts that did not come.
    await page
      .waitForFunction(
        (names) =>
          names.every((name) =>
            performance
              .getEntriesByType("resource")
              .some((entry) =>
                new RegExp(`/${name}-[^/]*\\.js$`).test(entry.name),
              ),
          ),
        parts,
      )
      .catch(() => {});
    const late = requested.filter((p) => partChunk.test(p));
    assert.deepEqual(
      late.map((p) => /\/(\w+)-[^/]*$/.exec(p)[1]).sort(),
      [...parts].sort(),
      `idle preload fetched ${late}`,
    );
    console.log(
      "PASS: idle preload fetched",
      late.map((p) => /\/(\w+)-[^/]*$/.exec(p)[1]).join(", "),
    );
    await context.close();
  }
  // 2. Voice channel, settings area, server settings render through their parts.
  {
    const { context, page } = await open(`/s/${SERVER}/c/${VOICE}`);
    await page.locator(".voice-room").waitFor();
    console.log("PASS: voice channel shows the voice room");
    await page.goto(`${ORIGIN}/settings/appearance`);
    await page
      .getByRole("combobox", { name: /^Textgröße(?! der Nachrichten)/ })
      .waitFor();
    console.log("PASS: settings area renders");
    await page.goto(`${ORIGIN}/s/${SERVER}/settings`);
    await page.getByRole("heading", { level: 1, name: "Auftritt" }).waitFor();
    console.log("PASS: server settings render");
    await context.close();
  }
  // 3. A chunk the server no longer has: the error in place, no reload.
  {
    const { context, page, blocked } = await open(
      `/settings/appearance`,
      /SettingsAreaContent-/,
    );
    await page
      .getByRole("heading", { level: 1, name: "Darstellung" })
      .waitFor();
    await page.evaluate(() => {
      window.__marker = 1;
    });
    await page.getByText("Bereich nicht geladen.").waitFor();
    await page.waitForTimeout(1500);
    assert.equal(
      await page.evaluate(() => window.__marker),
      1,
      "the page reloaded by itself",
    );
    assert.ok(
      await page.getByRole("button", { name: "Seite neu laden" }).isVisible(),
    );
    // The sidebar and header still work.
    assert.ok(
      await page
        .getByRole("navigation", { name: "Einstellungsbereiche" })
        .isVisible(),
    );
    blocked.on = false;
    await page.getByRole("button", { name: "Seite neu laden" }).click();
    await page
      .getByRole("combobox", { name: /^Textgröße(?! der Nachrichten)/ })
      .waitFor();
    console.log(
      "PASS: a missing chunk shows the error in place, no automatic reload; the reload button recovers",
    );
    await context.close();
  }
  assert.deepEqual(problems, [], "the page reported errors");
  console.log(
    `PASS: no page errors, ${browser.browserType().name()} ${browser.version()}`,
  );
} finally {
  await browser?.close();
  await remove();
}
