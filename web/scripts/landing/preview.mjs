// Looks at the landing page as the web container serves it (serve.mjs,
// GEL-604). Run in web/ after a change to the page:
//   node scripts/landing/preview.mjs frames [directory]
//       writes a picture of every part, in both languages, light and dark,
//       at four window sizes, to look at
//   node scripts/landing/preview.mjs checks [chromium|firefox|webkit …]
//       uses the page as visitors do, in the browsers Playwright installed
// GELABBER_PARITY_BROWSER names another Chromium binary.
/* global process, console, document, getComputedStyle, innerWidth, innerHeight, requestAnimationFrame, scrollTo, scrollY */
import { strict as assert } from "node:assert";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import * as playwright from "playwright";

import { serve } from "./serve.mjs";

const DESKTOP = { width: 1440, height: 900 };
const PHONE = { width: 390, height: 844 };
const SIZES = [
  DESKTOP,
  { width: 1280, height: 720 },
  PHONE,
  { width: 375, height: 667 },
];
/** Below this a visitor scrolls with a finger. */
const isPhone = ({ width }) => width < 760;

const launch = (name) =>
  playwright[name].launch(
    name === "chromium" && process.env.GELABBER_PARITY_BROWSER
      ? { executablePath: process.env.GELABBER_PARITY_BROWSER }
      : {},
  );

/** Scrolls the opening to a share of its way, and waits until it rests. */
async function openingAt(page, progress) {
  await page.evaluate((progress) => {
    const scene = document.querySelector(".lp-opening");
    const way = scene.offsetHeight - innerHeight;
    scrollTo(0, scene.offsetTop + progress * way);
  }, progress);
  await page.waitForFunction(
    (progress) => {
      const at = document.querySelector(".lp-opening").dataset.progress;
      return at && Math.abs(Number(at) - progress) < 0.01;
    },
    progress,
    { timeout: 15_000 },
  );
}

/** Scrolls to a part of the page and waits until no scene moves. */
async function partAt(page, selector) {
  await page.evaluate((selector) => {
    const part = document.querySelector(selector);
    scrollTo(0, part.getBoundingClientRect().top + scrollY - 56);
  }, selector);
  // The scenes wake with the frame after the scroll.
  await page.evaluate(
    () =>
      new Promise((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(resolve)),
      ),
  );
  await page.waitForFunction(() =>
    ["[data-memory]", ".lp-ending"].every(
      (scene) => document.querySelector(scene).dataset.progress,
    ),
  );
}

async function frames(origin, directory) {
  const browser = await launch("chromium");
  for (const viewport of SIZES)
    for (const colorScheme of ["dark", "light"])
      for (const lang of ["de", "en"]) {
        const page = await browser.newPage({
          viewport,
          colorScheme,
          hasTouch: isPhone(viewport),
        });
        const name = `${lang}-${viewport.width}x${viewport.height}-${colorScheme}`;
        mkdirSync(join(directory, name), { recursive: true });
        const shoot = (file) =>
          page.screenshot({ path: join(directory, name, `${file}.png`) });
        await page.goto(`${origin}/${lang}/`);
        await page.evaluate(() => document.fonts.ready);
        for (const progress of [0, 0.2, 0.45, 0.6, 1]) {
          await openingAt(page, progress);
          await shoot(`1-opening-${progress * 100}`);
        }
        for (const [file, selector] of [
          ["2-features", "#features"],
          ["3-memory", "[data-memory]"],
          ["4-compare", ".lp-compare"],
          ["5-open", ".lp-open"],
          ["6-host", "#host"],
          ["7-ending", ".lp-ending"],
        ]) {
          await partAt(page, selector);
          await shoot(file);
        }
        await page.close();
        console.log(name);
      }
  await browser.close();
}

/** What the page has to do, each on a page of its own. `open` loads it with
 * the context's options and fails the check on any error in the console. */
const CHECKS = {
  async "follows the system's scheme, and keeps the visitor's"({ open }) {
    const page = await open("/de/", { colorScheme: "light" });
    const scheme = () =>
      page.evaluate(
        () => getComputedStyle(document.documentElement).colorScheme,
      );
    assert.equal(await scheme(), "light");
    await page.click("[data-scheme-button]");
    await page.waitForFunction(
      () => document.documentElement.dataset.theme === "dark",
    );
    await page.reload();
    assert.equal(await scheme(), "dark");
  },

  async "fits every width without scrolling sideways"({ open }) {
    for (const width of [320, 390, 768, 1024, 1440, 2560]) {
      const page = await open("/de/", { viewport: { width, height: 800 } });
      const wide = await page.evaluate(
        () => document.documentElement.scrollWidth - innerWidth,
      );
      assert.ok(wide <= 0, `${wide}px too wide at ${width}px`);
      await page.close();
    }
  },

  async "plays the app: focus, your own Live, a jump"({ open }) {
    const page = await open("/en/");
    await openingAt(page, 0.2);
    await page.click('[data-watch="ada"]');
    await page.waitForSelector(
      '.ga[data-view="focus"] [data-person="ada"][data-front]',
    );
    await page.click("[data-go-live]");
    await page.waitForSelector(
      '[data-person="you"][data-front] [data-playing]',
    );
    const picture = () =>
      page.$eval('[data-person="you"] canvas', (canvas) => canvas.toDataURL());
    const before = await picture();
    await page.keyboard.press("Space");
    await page.waitForTimeout(200);
    assert.notEqual(await picture(), before, "the game stands still");
    const top = await page.evaluate(() => scrollY);
    await page.keyboard.press("Space");
    assert.equal(await page.evaluate(() => scrollY), top, "space scrolled");
  },

  async "compares 720p with the screen's own resolution"({ open }) {
    const page = await open("/de/", { deviceScaleFactor: 2 });
    await openingAt(page, 1);
    await page.waitForFunction(
      () =>
        document.querySelectorAll(".lp-quality [data-playing]").length === 2,
    );
    const widths = await page.$$eval(".lp-quality canvas", (all) =>
      all.map((canvas) => canvas.width),
    );
    assert.equal(widths[1], 1280);
    assert.ok(widths[0] > 1280, `sharp side is ${widths[0]}px wide`);
    const split = () =>
      page.$eval(".lp-quality", (e) => e.style.getPropertyValue("--split"));
    assert.equal(await split(), "50%");
    await page.mouse.move(720, 450);
    await page.mouse.down();
    await page.mouse.move(1080, 450, { steps: 5 });
    await page.mouse.up();
    assert.equal(Math.round(Number.parseFloat(await split())), 75);
    await page.focus('.lp-quality input[type="range"]');
    await page.keyboard.press("ArrowLeft");
    assert.equal(Math.round(Number.parseFloat(await split())), 74);
  },

  async "holds push-to-talk with V and lets go"({ open }) {
    const page = await open("/de/");
    await partAt(page, ".lp-part-ptt");
    const pressed = () => page.getAttribute("[data-ptt]", "aria-pressed");
    await page.waitForTimeout(100);
    await page.keyboard.down("v");
    assert.equal(await pressed(), "true");
    await page.keyboard.up("v");
    assert.equal(await pressed(), "false");
  },

  async "types the terminal's commands and shows its memory"({ open }) {
    const page = await open("/de/");
    await partAt(page, "#host");
    const line = page.locator("[data-waiting]");
    await line.waitFor({ state: "hidden" });
    await line.waitFor({ state: "visible", timeout: 20_000 });
    assert.match(
      await page.innerText("[data-screen]"),
      /gelabber-proxy-1 +Started/,
    );
    await page.click("[data-run-memory]");
    await line.waitFor({ state: "hidden" });
    await line.waitFor({ state: "visible", timeout: 20_000 });
    assert.match(
      await page.innerText("[data-screen]"),
      /gelabber-web-1 +11\.74MiB/,
    );
  },

  async "stands still for a visitor who wants no motion"({ open }) {
    const page = await open("/de/", { reducedMotion: "reduce" });
    for (const selector of [
      ".lp-app",
      ".lp-quality",
      "[data-memory]",
      "#host",
    ]) {
      await page.locator(selector).scrollIntoViewIfNeeded();
      await page.waitForTimeout(150);
      assert.ok(await page.isVisible(selector), `${selector} is missing`);
      const pictures = () =>
        page.$$eval("canvas[data-playing]", (all) =>
          all.map((canvas) => canvas.toDataURL()).join(),
        );
      const before = await pictures();
      await page.waitForTimeout(300);
      assert.equal(await pictures(), before, `a Live moves at ${selector}`);
    }
    const running = await page.evaluate(
      () =>
        document
          .getAnimations()
          .filter(({ playState }) => playState === "running").length,
    );
    assert.equal(running, 0, "an animation runs");
    assert.match(
      await page.innerText("[data-screen]"),
      /gelabber-proxy-1 +Started/,
    );
  },

  async "is complete without a script"({ open }) {
    const page = await open("/de/", { javaScriptEnabled: false });
    for (const selector of [
      ".lp-hero h1",
      ".ga",
      ".lp-quality h2",
      ".lp-memory",
      ".lp-compare",
      ".lp-open",
      ".lp-terminal",
      ".lp-downloads",
      ".lp-notes",
    ])
      assert.ok(await page.isVisible(selector), `${selector} is missing`);
    for (const selector of [
      "[data-scheme-button]",
      "[data-run]",
      "[data-copy]",
    ])
      assert.ok(!(await page.isVisible(selector)), `${selector} does nothing`);
  },

  async "shows every stop of the Tab key"({ open, browserName }) {
    // Safari's Tab key skips links unless the visitor turns that on.
    if (browserName === "webkit") return;
    const page = await open("/de/", { reducedMotion: "reduce" });
    const stops = [];
    for (let i = 0; i < 120; i++) {
      await page.keyboard.press("Tab");
      const stop = await page.evaluate(() => {
        const element = document.activeElement;
        if (!element || element === document.body) return null;
        const box = element.getBoundingClientRect();
        const label = `${element.tagName} ${element.className} ${element.getAttribute("aria-label") ?? element.textContent.trim().slice(0, 30)}`;
        const bar = document.querySelector(".lp-bar");
        const ring = getComputedStyle(element).outlineStyle !== "none";
        const top = bar.contains(element)
          ? 0
          : bar.getBoundingClientRect().bottom;
        return {
          label,
          shown: Math.min(innerHeight, box.bottom) - Math.max(top, box.top),
          ring,
        };
      });
      if (!stop) break;
      stops.push(stop);
    }
    assert.ok(stops.length > 40, `only ${stops.length} stops`);
    assert.deepEqual(
      stops.filter(({ shown, ring }) => shown < 12 || !ring),
      [],
    );
  },

  async "has targets a finger can hit"({ open }) {
    const page = await open("/de/", {
      viewport: PHONE,
      hasTouch: true,
      reducedMotion: "reduce",
    });
    const small = await page.evaluate(() =>
      [...document.querySelectorAll("a, button, input, summary")]
        .filter((e) => e.checkVisibility({ visibilityProperty: true }))
        // Links within a sentence, and a number's note, are as tall as text.
        .filter((e) => !e.closest("p, sup, .lp-notes"))
        .map((e) => {
          const { width, height } = e.getBoundingClientRect();
          return {
            label: `${e.className || e.tagName} ${e.textContent.trim().slice(0, 20)}`,
            width: Math.round(width),
            height: Math.round(height),
          };
        })
        .filter(({ width, height }) => width < 24 || height < 44),
    );
    assert.deepEqual(small, []);
  },
};

async function checks(origin, browsers) {
  let failed = 0;
  for (const browserName of browsers) {
    const browser = await launch(browserName);
    for (const [name, check] of Object.entries(CHECKS)) {
      const contexts = [];
      const problems = [];
      const open = async (path, options = {}) => {
        const context = await browser.newContext({
          viewport: DESKTOP,
          ...options,
        });
        contexts.push(context);
        const page = await context.newPage();
        page.on("console", (message) => {
          if (message.type() === "error") problems.push(message.text());
        });
        page.on("pageerror", ({ message }) => problems.push(message));
        await page.goto(origin + path);
        if (options.javaScriptEnabled !== false)
          await page.evaluate(() => document.fonts.ready);
        return page;
      };
      try {
        await check({ open, browserName });
        assert.deepEqual(problems, []);
        console.log(`ok    ${browserName}: ${name}`);
      } catch (error) {
        failed++;
        console.log(`FAIL  ${browserName}: ${name}\n${error.message}\n`);
      }
      for (const context of contexts) await context.close();
    }
    await browser.close();
  }
  return failed;
}

const [what, ...rest] = process.argv.slice(2);
if (what !== "frames" && what !== "checks") {
  console.error("usage: preview.mjs frames [directory] | checks [browser …]");
  process.exit(2);
}
const { origin } = await serve({ port: 5390 });
if (what === "frames") await frames(origin, rest[0] ?? "dist/landing-frames");
else
  process.exitCode = (await checks(
    origin,
    rest.length ? rest : ["chromium", "firefox", "webkit"],
  ))
    ? 1
    : 0;
process.exit();
