// The start of the app on a slow line, in headless Chromium with the built
// app: the splash paints before the app's stylesheet is there, the app is
// never drawn without it, and a stylesheet that does not come says so. The
// files, /api and the shell's Content-Security-Policy are answered from here.
// Run in web/: node scripts/smoke-boot-splash.mjs
// GELABBER_WEB_DIST names an app already built (scripts/built-app.mjs).
/* global console, document, performance, URL, MutationObserver, window, Image */
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { chromium } from "playwright";
import { builtApp } from "./built-app.mjs";

const ORIGIN = "https://splash.test";
const STYLESHEET = /^\/assets\/index-[^/]*\.css$/;
const SCRIPT = /^\/assets\/index-[^/]*\.js$/;
const conf = await readFile(new URL("../nginx.conf", import.meta.url), "utf8");
const policy = /Content-Security-Policy "(script-src [^"$]*)\$/.exec(conf)[1];

const answers = {
  "/api/auth/session": { user: null },
  "/api/auth/providers": { providers: [] },
  "/api/auth/accounts": { accounts: [] },
  "/api/auth/mail": { enabled: false },
};

const { out, files, remove } = await builtApp("splash");
let browser;
try {
  browser = await chromium.launch({ headless: true });

  /** Opens the sign-in page while `answerFile` holds or fails a file. */
  async function open(answerFile) {
    const context = await browser.newContext({
      viewport: { width: 1280, height: 800 },
      locale: "de-DE",
      reducedMotion: "reduce",
      serviceWorkers: "block",
    });
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    const scriptRan = page.waitForRequest(`${ORIGIN}/api/auth/session`);
    scriptRan.catch(() => {});
    const problems = [];
    page.on("pageerror", (error) => problems.push(error.message));
    page.on("console", (message) => {
      if (/Content Security Policy/.test(message.text()))
        problems.push(message.text());
    });
    await context.route("**/*", async (route) => {
      const { pathname } = new URL(route.request().url());
      if (pathname.startsWith("/api/"))
        return route.fulfill({ json: answers[pathname] ?? {} });
      if (await answerFile(pathname, route)) return;
      if (files.has(pathname))
        return route.fulfill({ path: join(out, pathname) });
      return route.fulfill({
        path: join(out, "index.html"),
        headers: {
          "content-type": "text/html",
          "content-security-policy": policy,
        },
      });
    });
    // Whether the app's styles applied at the moment React took the splash
    // away: nothing can be painted between the two.
    await context.addInitScript(() => {
      new MutationObserver((_, observer) => {
        if (!document.getElementById("root")) return;
        if (document.querySelector(".boot-splash")) return;
        observer.disconnect();
        window.styledAtFirstRender = [...document.styleSheets].some((sheet) =>
          /\/assets\/index-/.test(sheet.href),
        );
      }).observe(document, { childList: true, subtree: true });
    });
    await page.goto(`${ORIGIN}/login`, { waitUntil: "commit" });
    return { context, page, problems, scriptRan };
  }
  /** A file that is answered only after `release()`. */
  function held(pattern) {
    let release;
    const released = new Promise((resolve) => (release = resolve));
    const answerFile = async (pathname) => {
      if (pattern.test(pathname)) await released;
      return false;
    };
    return { release, answerFile };
  }
  const painted = (page) =>
    page.waitForFunction(
      () => performance.getEntriesByName("first-contentful-paint").length > 0,
    );
  /** The splash with its icon loaded, as a picture. */
  async function splashPicture(page) {
    await page.evaluate(async () => {
      const icon = new Image();
      icon.src = "/icons/icon-192.png";
      await icon.decode();
    });
    return page.screenshot();
  }
  async function appStarts(page, problems) {
    await page.locator("input[type=password]").waitFor();
    assert.equal(
      await page.evaluate(() => window.styledAtFirstRender),
      true,
      "the app was drawn without its stylesheet",
    );
    assert.deepEqual(problems, []);
  }

  // 1. The script runs before the stylesheet has come.
  let withoutStylesheet;
  {
    const { release, answerFile } = held(STYLESHEET);
    const { context, page, problems, scriptRan } = await open(answerFile);
    await painted(page);
    await scriptRan;
    assert.ok(await page.locator(".boot-splash").isVisible());
    withoutStylesheet = await splashPicture(page);
    release();
    await appStarts(page, problems);
    // Behind it in the head come the styles of the lazy chunks, which refine
    // these: the other way round they would lose.
    assert.ok(
      await page.evaluate(() =>
        [...document.head.querySelectorAll('link[rel="stylesheet"]')].some(
          (link) => /\/assets\/index-/.test(link.href),
        ),
      ),
      "the app's stylesheet is not in the head",
    );
    await context.close();
    console.log("PASS: the splash paints while the stylesheet is on its way");
  }
  // 2. The stylesheet comes first, and the splash does not move under it.
  {
    const { release, answerFile } = held(SCRIPT);
    const { context, page, problems } = await open(answerFile);
    await painted(page);
    await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const { href, crossOrigin } = document.querySelector(
            'link[href^="/assets/index-"][href$=".css"]',
          );
          const link = document.createElement("link");
          Object.assign(link, { rel: "stylesheet", crossOrigin, href });
          Object.assign(link, { onload: resolve, onerror: reject });
          document.head.append(link);
        }),
    );
    assert.ok(
      withoutStylesheet.equals(await splashPicture(page)),
      "the splash looks different once the stylesheet applies",
    );
    release();
    await appStarts(page, problems);
    await context.close();
    console.log("PASS: the stylesheet does not change the splash");
  }
  // 3. No stylesheet at all: the failure text, not an app without styles.
  {
    const { context, page } = await open(async (pathname, route) => {
      if (!STYLESHEET.test(pathname)) return false;
      await route.fulfill({ status: 404, body: "gone" });
      return true;
    });
    await page.getByText("Gelabber konnte nicht geladen werden.").waitFor();
    assert.equal(await page.locator("input").count(), 0);
    await context.close();
    console.log("PASS: a missing stylesheet shows the failure text");
  }
} finally {
  await browser?.close();
  await remove();
}
