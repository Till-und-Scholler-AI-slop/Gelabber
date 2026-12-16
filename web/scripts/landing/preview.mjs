// Looks at the landing page as the web container serves it (serve.mjs,
// GEL-604). Run in web/ after a change to the page:
//   node scripts/landing/preview.mjs frames [directory]
//       writes a picture of every part, in both languages, light and dark,
//       at four window sizes, to look at
//   node scripts/landing/preview.mjs checks [chromium|firefox|webkit …]
//       uses the page as visitors do, in the browsers Playwright installed
// GELABBER_PARITY_BROWSER names another Chromium binary.
/* global process, console, document, addEventListener, getComputedStyle, IntersectionObserver, setTimeout, innerWidth, innerHeight, requestAnimationFrame, scrollTo, scrollY */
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
/** Phones upright, from the smallest to the widest window that shows the
 * phone's page, as tall as the browser's own bars leave them. */
const PHONES = [
  { width: 320, height: 568 },
  { width: 360, height: 640 },
  { width: 390, height: 664 },
  { width: 430, height: 739 },
  { width: 759, height: 1000 },
];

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
    ["[data-memory]", "[data-terminal]", "[data-gather]"].every(
      (scene) => document.querySelector(scene).dataset.progress,
    ),
  );
}

/** Scrolls until the app has risen to the window's middle. */
const appAt = async (page) =>
  openingAt(
    page,
    await page.evaluate(
      () =>
        document.querySelector(".lp-app").offsetTop /
        (document.querySelector(".lp-opening").offsetHeight - innerHeight),
    ),
  );

/** Reads until `good` holds, and fails with what was read last. */
async function until(read, good, complaint) {
  const end = Date.now() + 15_000;
  for (;;) {
    const now = await read();
    if (good(now)) return now;
    if (Date.now() > end)
      assert.fail(`${complaint}: ${String(now).slice(0, 80)}`);
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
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
          ["2-themes", "#features"],
          ["3-features", ".lp-features"],
          ["4-memory", "[data-memory]"],
          ["5-compare", ".lp-compare"],
          ["6-open", ".lp-open"],
          ["7-host", "#host"],
          ["8-ending", ".lp-ending"],
          ["9-download", "#download"],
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

  async "leans the app back while the window cuts it off, then centres it"({
    open,
  }) {
    const look = (page) =>
      page.evaluate(() => {
        const bar = document.querySelector(".lp-bar").getBoundingClientRect();
        const app = document.querySelector(".lp-app .ga");
        const hint = document.querySelector(".lp-hint");
        const { top, bottom } = app.getBoundingClientRect();
        return {
          leans: getComputedStyle(app.parentElement).transform !== "none",
          cutOff: bottom > innerHeight,
          above: top - bar.bottom,
          below: innerHeight - hint.getBoundingClientRect().bottom,
        };
      });
    for (const viewport of [DESKTOP, { width: 2400, height: 1235 }, PHONE]) {
      const page = await open("/de/", { viewport });
      await openingAt(page, 0);
      const first = await look(page);
      assert.ok(first.cutOff && first.leans, JSON.stringify(first));
      await appAt(page);
      const then = await look(page);
      assert.ok(!then.cutOff && !then.leans, JSON.stringify(then));
      assert.ok(
        then.above >= 8 && Math.abs(then.above - then.below) < 4,
        JSON.stringify(then),
      );
      await page.close();
    }
    const tall = await open("/de/", { viewport: { width: 820, height: 1180 } });
    await openingAt(tall, 0);
    const { cutOff, leans } = await look(tall);
    assert.deepEqual({ cutOff, leans }, { cutOff: false, leans: false });
  },

  async "keeps the channels in a drawer on a phone"({ open }) {
    for (const viewport of PHONES) {
      const page = await open("/de/", { viewport, hasTouch: true });
      await appAt(page);
      const app = page.locator(".lp-app .ga");
      const chat = app.locator('[data-channel-button="general"]');
      const live = app.locator("[data-go-live]");
      /** Opens the drawer and waits until it has come in. */
      const openDrawer = async () => {
        await app.locator("[data-menu]").tap();
        await app.evaluate((element) =>
          Promise.all(
            element
              .getAnimations({ subtree: true })
              .filter((animation) => "transitionProperty" in animation)
              .map(({ finished }) => finished),
          ),
        );
        assert.ok(await chat.isVisible(), "the drawer stays shut");
      };
      const isShut = () => chat.waitFor({ state: "hidden" });
      await isShut();
      // A tap fails where something else covers what it aims at.
      await live.tap();
      await app
        .locator('[data-pane="sofa"] [data-live-of="you"][data-front]')
        .waitFor();
      await live.tap();
      await openDrawer();
      await page.keyboard.press("Escape");
      await isShut();
      await openDrawer();
      await chat.tap();
      await app
        .locator('[data-pane="general"] .ga-composer')
        .waitFor({ state: "visible" });
      await isShut();
      await openDrawer();
      // Beside the drawer lies the app; a tap there closes it.
      const { x, y, width } = await app.boundingBox();
      await page.touchscreen.tap(x + width - 12, y + 120);
      await isShut();
      await page.close();
    }
  },

  async "stands its text above the picture on a phone"({ open }) {
    for (const viewport of PHONES) {
      const page = await open("/de/", { viewport, hasTouch: true });
      await openingAt(page, 1);
      const { bar, text, picture, note } = await page.evaluate(() => {
        const box = (selector) => {
          const { top, bottom } = document
            .querySelector(selector)
            .getBoundingClientRect();
          return { top: Math.round(top), bottom: Math.round(bottom) };
        };
        return {
          bar: box(".lp-bar"),
          text: box(".lp-quality-text"),
          picture: box(".lp-quality-frame"),
          note: box(".lp-quality-note"),
        };
      });
      const order = [
        bar.bottom,
        text.top,
        text.bottom,
        picture.top,
        picture.bottom,
        note.top,
        note.bottom,
        viewport.height,
      ];
      assert.deepEqual(
        order,
        [...order].sort((a, b) => a - b),
        `${viewport.width}px wide`,
      );
      await page.close();
    }
  },

  async "pins nothing in a window too low for the app"({ open }) {
    const page = await open("/de/", {
      viewport: { width: 844, height: 340 },
      hasTouch: true,
    });
    const { app, pinned } = await page.evaluate(() => ({
      app: document.querySelector(".lp-app .ga").offsetWidth,
      pinned:
        getComputedStyle(document.querySelector(".lp-stage")).position ===
        "sticky",
    }));
    assert.ok(!pinned && app > 700, `${app}px wide, pinned: ${pinned}`);
  },

  async "keeps the app and the comparison when the phone is turned"({ open }) {
    const upright = { width: 390, height: 664 };
    // At the top the comparison is still hidden; at 0.7 it covers the app.
    for (const progress of [0, 0.7]) {
      const page = await open("/de/", { viewport: upright, hasTouch: true });
      await openingAt(page, progress);
      await page.setViewportSize({ width: 844, height: 340 });
      await page.waitForFunction(
        () => !("motion" in document.documentElement.dataset),
      );
      assert.ok(await page.isVisible(".lp-quality"), "the comparison is gone");
      await page.tap('.lp-app [data-channel-button="general"]');
      await page
        .locator('.lp-app [data-pane="general"] .ga-composer')
        .waitFor({ state: "visible" });
      await page.setViewportSize(upright);
      await page.waitForFunction(
        () => document.documentElement.dataset.motion === "on",
      );
      await openingAt(page, 1);
      assert.ok(await page.isVisible(".lp-quality"));
      await page.close();
    }
  },

  async "moves the points with the mouse, and lets them rest"({ open }) {
    const page = await open("/de/");
    const points = () =>
      page.$eval("[data-field]", (canvas) => canvas.toDataURL());
    /** Waits until two pictures in a row are the same. */
    const rest = async () => {
      let last = "";
      for (let i = 0; i < 80; i++) {
        const now = await points();
        if (now === last) return now;
        last = now;
        await page.waitForTimeout(150);
      }
      throw new Error("the points never rest");
    };
    const before = await rest();
    await page.mouse.move(200, 300);
    await page.mouse.move(420, 330, { steps: 8 });
    await until(points, (now) => now !== before, "the points ignore the mouse");
    assert.equal(await rest(), before, "the points don't return");
  },

  async "plays the app: focus, your own Live, a jump"({ open }) {
    const page = await open("/en/");
    await openingAt(page, 0.2);
    await page.click('[data-watch="ada"]');
    await page.waitForSelector(
      '.ga[data-view="focus"] [data-live-of="ada"][data-front]',
    );
    await page.click("[data-go-live]");
    await page.waitForSelector(
      '[data-live-of="you"][data-front] [data-playing]',
    );
    const picture = () =>
      page.$eval('[data-live-of="you"] canvas', (canvas) => canvas.toDataURL());
    const before = await picture();
    await page.keyboard.press("Space");
    await until(picture, (now) => now !== before, "the game stands still");
    // The space bar is the game's: the browser must not scroll with it.
    await page.evaluate(() => {
      const root = document.documentElement;
      addEventListener("keydown", ({ defaultPrevented }) => {
        root.dataset.spaceTaken = String(defaultPrevented);
      });
    });
    await page.keyboard.press("Space");
    assert.equal(
      await page.getAttribute("html", "data-space-taken"),
      "true",
      "space scrolls the page",
    );
  },

  async "puts the app beside the themes into the one you pick"({ open }) {
    const page = await open("/de/", { colorScheme: "dark" });
    await partAt(page, "#features");
    const look = () =>
      page.$eval("#features .ga", (app) => {
        const { backgroundColor, borderRadius, fontFamily } =
          getComputedStyle(app);
        return { backgroundColor, borderRadius, fontFamily };
      });
    const before = await look();
    await page.click('[data-theme-button="gruvbox"]');
    await page.waitForFunction(
      () => document.documentElement.dataset.theme === "gruvbox",
    );
    const after = await look();
    for (const part of Object.keys(before))
      assert.notEqual(after[part], before[part], `${part} stays`);
  },

  async "takes the noise out of the curve at once"({ open }) {
    const page = await open("/de/");
    await partAt(page, ".lp-part-noise");
    /** How far neighbouring points of the drawn curve lie apart, in px. */
    const jagged = () =>
      page.$eval('[data-voice="noise"]', (canvas) => {
        const { width, height } = canvas;
        const { data } = canvas
          .getContext("2d")
          .getImageData(0, 0, width, height);
        let drawn = 0;
        for (let i = 3; i < data.length; i += 4) drawn += data[i] > 0;
        return drawn / width;
      });
    await page.waitForFunction(
      () => document.querySelector('[data-voice="noise"]').width > 300,
    );
    const noisy = await jagged();
    await page.click("[data-noise]");
    await until(jagged, (now) => now < noisy * 0.8, `${noisy} before, then`);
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

    // A phone shows a third of the picture: 427 of 1280 pixels.
    const phone = await open("/de/", {
      viewport: PHONE,
      hasTouch: true,
      deviceScaleFactor: 3,
    });
    await openingAt(phone, 1);
    await until(
      () => phone.$eval(".lp-quality-soft canvas", (canvas) => canvas.width),
      (width) => width === 427,
      "the soft side's width in pixels",
    );
    const sharp = await phone.$eval(
      ".lp-quality-sharp canvas",
      (canvas) => canvas.width,
    );
    assert.ok(sharp > 427 * 2, `the phone's sharp side is ${sharp}px wide`);
    assert.ok(await phone.isVisible(".lp-quality-closer"));
  },

  async "holds push-to-talk with V and lets go"({ open }) {
    const page = await open("/de/");
    await partAt(page, ".lp-part-ptt");
    const pressed = () => page.getAttribute("[data-ptt]", "aria-pressed");
    // V only talks while the key is in view. The page's own observer is the
    // older one, so it has heard by the time this one does.
    await page.$eval(
      "[data-ptt]",
      (key) =>
        new Promise((resolve) => {
          new IntersectionObserver(([entry]) => {
            if (entry.isIntersecting) resolve();
          }).observe(key);
        }),
    );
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
    /** What came up shows once the containers run. */
    const result = () =>
      page.$eval(".lp-result", (e) => getComputedStyle(e).opacity);
    assert.equal(await result(), "0");
    await line.waitFor({ state: "visible", timeout: 20_000 });
    assert.match(
      await page.innerText("[data-screen]"),
      /gelabber-proxy-1 +Started/,
    );
    await page.waitForFunction(
      () =>
        getComputedStyle(document.querySelector(".lp-result")).opacity === "1",
    );
    await page.click("[data-run-memory]");
    await line.waitFor({ state: "hidden" });
    await line.waitFor({ state: "visible", timeout: 20_000 });
    assert.match(
      await page.innerText("[data-screen]"),
      /gelabber-web-1 +4\.812MiB/,
    );
  },

  async "shows the terminal's last line on a phone"({ open }) {
    for (const viewport of PHONES) {
      const page = await open("/de/", {
        viewport,
        hasTouch: true,
        reducedMotion: "reduce",
      });
      const { line, result } = await page.evaluate(() => ({
        line: document.querySelector("[data-waiting]").getBoundingClientRect()
          .bottom,
        result: document.querySelector(".lp-result").getBoundingClientRect()
          .top,
      }));
      assert.ok(
        line > 0 && line <= result,
        `${viewport.width}px wide: the line ends at ${line}px, the window starts at ${result}px`,
      );
      await page.close();
    }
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
        page.$$eval(
          "canvas:is([data-playing], [data-field], [data-glow])",
          (all) => all.map((canvas) => canvas.toDataURL()).join(),
        );
      const before = await pictures();
      await page.mouse.move(300, 300);
      await page.mouse.move(500, 400, { steps: 5 });
      await page.waitForTimeout(300);
      assert.equal(await pictures(), before, `a picture moves at ${selector}`);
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
        // The ring of a message field runs around its button as well.
        const ringed = element.closest(".ga-composer") ?? element;
        const ring = [element, ringed].some(
          (e) => getComputedStyle(e).outlineStyle !== "none",
        );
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
