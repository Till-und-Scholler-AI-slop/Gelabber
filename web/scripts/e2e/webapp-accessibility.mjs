/* global process, document, window, console, getComputedStyle, requestAnimationFrame, setTimeout */
// Local native-browser keyboard and viewport acceptance. Fake capture is used
// for the real local call; this does not prove physical iOS/Omarchy behavior.
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { randomBytes } from "node:crypto";
import { chromium, firefox } from "playwright";
import { api, until, safeTarget } from "./harness.mjs";
import { browserLaunchOptions } from "./browser-options.mjs";
import { settle } from "./expected-failures.mjs";

// Known failures, each under the issue that ends it (expected-failures.mjs).
const EXPECTED_FAILURES = {};

// Tab presses from the page's first element to the call dock's "Verlassen"
// in a channel with a history (GEL-438). 39 in Chromium when it was set: of the
// message list only the newest message and its controls count (GEL-104),
// however long the history.
const TAB_STOPS_TO_LEAVE = 45;

const base = safeTarget(
  process.env.GELABBER_SMOKE_URL ?? "http://127.0.0.1:5174",
);
const output =
  process.env.GELABBER_ACCESSIBILITY_REPORT ??
  "/tmp/gelabber-webapp-accessibility";
await mkdir(output, { recursive: true });
const engine = process.env.GELABBER_A11Y_BROWSER ?? "chromium";
assert.ok(["chromium", "firefox"].includes(engine));
// Chromium plays a touch screen, Firefox a mouse.
const touch = engine === "chromium";
const browser = await { chromium, firefox }[engine].launch(
  browserLaunchOptions(engine),
);
const version = browser.version();
const suffix = randomBytes(6).toString("hex");
const password = randomBytes(20).toString("base64url");
const contexts = [],
  checks = [],
  screenshots = [],
  failures = [],
  errors = [];
let owner, member, server, escapeFocus;

async function actor(label) {
  // The labels below are German; the app follows the browser's language.
  const context = await browser.newContext({
    hasTouch: touch,
    locale: "de-DE",
  });
  contexts.push(context);
  // Told about the desktop app already: the room its toast takes for 10 s
  // would change the list's height under the checks that measure it.
  await context.addInitScript(() =>
    window.localStorage.setItem("gelabber.desktopApp.offered", "1"),
  );
  const page = await context.newPage();
  page.setDefaultTimeout(12_000);
  page.on("pageerror", (error) => errors.push(error.message));
  const who = {
    context,
    page,
    email: `a11y-${label}-${suffix}@example.test`,
    password,
  };
  await page.goto(`${base}/register`);
  await page.getByLabel("Name", { exact: true }).fill(`A11y ${label}`);
  await page
    .getByLabel("Benutzername")
    .fill(`a11y.${randomBytes(6).toString("hex")}`);
  await page.getByLabel("E-Mail-Adresse").fill(who.email);
  await page.getByLabel("Passwort", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Registrieren", exact: true }).click();
  await page.waitForURL((url) => !/(login|register)$/.test(url.pathname));
  return who;
}

async function capture(name) {
  const page = member.page;
  await page.screenshot({ path: `${output}/${name}.png` });
  const state = await page.evaluate(() => {
    const active = document.activeElement;
    const rect = (element) => {
      const r = element.getBoundingClientRect();
      return {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        bottom: r.bottom,
      };
    };
    return {
      text: document.body.innerText,
      viewport: { width: window.innerWidth, height: window.innerHeight },
      scrollWidth: document.documentElement.scrollWidth,
      focus: active
        ? {
            tag: active.tagName,
            label: active.getAttribute("aria-label") ?? active.textContent,
            ...rect(active),
          }
        : null,
      dialogs: [...document.querySelectorAll("dialog[open]")].map((d) => ({
        label: d.getAttribute("aria-labelledby"),
        ...rect(d),
      })),
      dock: document.querySelector(".voice-session-dock")
        ? rect(document.querySelector(".voice-session-dock"))
        : null,
      composer: document.querySelector("form textarea")
        ? rect(document.querySelector("form textarea"))
        : null,
      pane: document.querySelector(".lr-message-pane")
        ? {
            ...rect(document.querySelector(".lr-message-pane")),
            height: document.querySelector(".lr-message-pane").clientHeight,
            scrollHeight:
              document.querySelector(".lr-message-pane").scrollHeight,
            top: document.querySelector(".lr-message-pane").scrollTop,
            overflow: getComputedStyle(
              document.querySelector(".lr-message-pane"),
            ).overflowY,
            dockSpace: getComputedStyle(
              document.documentElement,
            ).getPropertyValue("--lr-media-space"),
          }
        : null,
    };
  });
  await writeFile(`${output}/${name}.json`, JSON.stringify(state, null, 2));
  screenshots.push(name);
  assert.ok(
    state.scrollWidth <= state.viewport.width,
    `${name}: horizontal document overflow`,
  );
  return state;
}
const focused = (locator) =>
  locator.evaluate((element) => document.activeElement === element);
async function tabTo(locator, limit = 100) {
  for (let i = 0; i <= limit; i++) {
    if (await focused(locator)) return i;
    if (i < limit) await member.page.keyboard.press("Tab");
  }
  throw new Error(
    `Keyboard cannot reach ${(await locator.getAttribute("aria-label")) ?? (await locator.textContent())} in ${limit} Tab presses`,
  );
}
async function check(name, run) {
  if (
    process.env.GELABBER_A11Y_ONLY &&
    !name.includes(process.env.GELABBER_A11Y_ONLY)
  )
    return;
  try {
    await run();
    checks.push(name);
    console.log(`PASS ${name}`);
  } catch (error) {
    failures.push({ name, message: error.message });
    await capture(`failure-${failures.length}`).catch(() => {});
    console.log(`FAIL ${name}: ${error.message}`);
  } finally {
    // Failure must not leave a native modal blocking the next phase.
    if (member && (await member.page.locator("dialog:modal").count()))
      await member.page.keyboard.press("Escape");
  }
}
const sizes = [
  [320, 740],
  [390, 844],
  [390, 400],
  [844, 390],
  [1280, 720],
];
async function matrix(prefix, ready) {
  for (const [width, height] of sizes) {
    await member.page.setViewportSize({ width, height });
    await ready();
    await capture(`${prefix}-${width}x${height}`);
  }
}

try {
  owner = await actor("owner");
  member = await actor("member");
  const created = await api(owner, "/servers", "POST", {
    name: `Accessibility ${suffix}`,
  });
  assert.equal(created.status, 201);
  server = created.body.id;
  const { id: textId, name: textName } = created.body.channels.find(
    (channel) => channel.kind === "text",
  );
  const voice = await api(owner, `/servers/${server}/channels`, "POST", {
    name: "keyboard-call",
    kind: "voice",
  });
  assert.equal(voice.status, 201);
  const invite = (await api(owner, `/servers/${server}/invites`, "POST", {}))
    .body.code;
  assert.equal(
    (await api(member, `/invites/${invite}/join`, "POST")).status,
    200,
  );
  const needle = `keyboardneedle ${suffix}`;
  const message = await api(owner, `/channels/${textId}/messages`, "POST", {
    content: needle,
  });
  assert.equal(message.status, 201);
  const chatPath = `/s/${server}/c/${textId}`,
    voicePath = `/s/${server}/c/${voice.body.id}`;
  const page = member.page;
  await page.goto(`${base}${chatPath}`);
  const log = page.getByRole("log", { name: "Nachrichten" });
  await log.getByText(needle, { exact: true }).waitFor();
  await check(
    "chat fits 320px, phone, short-height, rotation and desktop",
    () => matrix("01-chat", () => log.waitFor()),
  );

  await check(
    "navigation and members trap Tab and restore focus on Escape",
    async () => {
      await page.setViewportSize({ width: 320, height: 740 });
      const opener = page.getByRole("button", { name: /^Navigation öffnen/ });
      await opener.focus();
      await page.keyboard.press("Enter");
      const navigation = page.getByRole("dialog", {
        name: "Navigation",
        exact: true,
      });
      await navigation
        .locator(`a.channel-row-link[href="${chatPath}"]`)
        .waitFor();
      assert.ok(
        await navigation.evaluate((el) => el.contains(document.activeElement)),
      );
      for (let i = 0; i < 25; i++) {
        await page.keyboard.press("Tab");
        assert.ok(
          await navigation.evaluate(
            (el) =>
              el.contains(document.activeElement) ||
              document.activeElement === document.body,
          ),
          `Tab reached the background app from Navigation at ${i}`,
        );
      }
      await capture("02-navigation-tab");
      await page.keyboard.press("Escape");
      await navigation.waitFor({ state: "hidden" });
      assert.ok(await focused(opener));
      await capture("03-navigation-escape");
      // Not the drawer's own "Mitglieder schließen" while it slides out.
      const members = page.getByRole("button", {
        name: /^Mitglieder \(\d+\)$/,
      });
      await tabTo(members);
      await page.keyboard.press("Enter");
      const panel = page.getByRole("dialog", {
        name: "Mitglieder",
        exact: true,
      });
      await panel.waitFor();
      for (let i = 0; i < 10; i++) {
        await page.keyboard.press("Tab");
        assert.ok(
          await panel.evaluate(
            (el) =>
              el.contains(document.activeElement) ||
              document.activeElement === document.body,
          ),
        );
      }
      await capture("04-members-tab");
      await page.keyboard.press("Escape");
      assert.ok(await focused(members));
    },
  );

  await check(
    "reaction search, native Tab/Enter selection and Escape return focus",
    async () => {
      await page.setViewportSize({ width: 320, height: 740 });
      const row = log.locator(`[data-index]`).filter({ hasText: needle });
      const add = row.getByRole("button", {
        name: "Reaktion hinzufügen",
        exact: true,
      });
      // The usual ones open first, in a row that ends with all of them.
      const openPicker = async () => {
        await page.keyboard.press("Enter");
        await tabTo(
          page.getByRole("button", {
            name: "Andere Reaktion auswählen",
            exact: true,
          }),
          10,
        );
        await page.keyboard.press("Enter");
      };
      await add.focus();
      await openPicker();
      const picker = page.getByRole("dialog", {
        name: "Reaktion auswählen",
        exact: true,
      });
      const search = picker.getByRole("searchbox");
      // On a touch screen the keyboard would cover the emoji (GEL-347), so
      // the focus starts on the sheet's title, one Tab before the search.
      const start = touch
        ? picker.getByRole("heading", { name: "Reaktion auswählen" })
        : search;
      await until(() => focused(start), Boolean, "reaction-picker-focus");
      await page.keyboard.press("Escape");
      await picker.waitFor({ state: "hidden" });
      assert.ok(await focused(add), "first picker Escape lost opener focus");
      // The cached picker mounts its autofocus child in the same React commit.
      await openPicker();
      await until(
        () => focused(start),
        Boolean,
        "cached-reaction-picker-focus",
      );
      await page.keyboard.press("Escape");
      await picker.waitFor({ state: "hidden" });
      await capture("05a-cached-picker-escape");
      assert.ok(await focused(add), "cached picker Escape lost opener focus");
      await openPicker();
      await until(
        () => focused(start),
        Boolean,
        "selection-reaction-picker-focus",
      );
      await tabTo(search, 1);
      await page.keyboard.type("rotes Herz");
      const heart = picker.getByRole("button", {
        name: "rotes Herz",
        exact: true,
      });
      await heart.waitFor();
      await tabTo(heart);
      await capture("05-reaction-keyboard");
      await page.keyboard.press("Enter");
      await picker.waitFor({ state: "hidden" });
      await until(
        () => add.getAttribute("aria-disabled"),
        (value) => value !== "true",
        "selected-reaction-settled",
      );
      assert.ok(await focused(add));
      const own = row.getByRole("button", {
        name: "❤️: 1 Reaktion, du hast reagiert",
        exact: true,
      });
      await own.waitFor();
      await add.focus();
      await openPicker();
      await picker.waitFor();
      await page.keyboard.press("Escape");
      assert.ok(await focused(add));
      await capture("06-reaction-escape");
      await own.focus();
      await page.keyboard.press("Enter");
      await own.waitFor({ state: "detached" });
      await capture("06a-removed-chip-focus");
      assert.ok(
        await focused(add),
        "removing the last focused chip lost opener focus",
      );
    },
  );

  await check(
    "autofocus server dialog Escape restores its opener",
    async () => {
      await page.setViewportSize({ width: 1280, height: 720 });
      const opener = page.getByRole("button", {
        name: "Server hinzufügen",
        exact: true,
      });
      await opener.focus();
      await page.keyboard.press("Enter");
      // The rail's "+" asks first: create a server or join one.
      const choice = page
        .getByRole("dialog", { name: "Server hinzufügen", exact: true })
        .getByRole("button", { name: /^Server erstellen/ });
      await until(() => focused(choice), Boolean, "add-server-first-choice");
      await page.keyboard.press("Enter");
      const dialog = page.getByRole("dialog", {
        name: "Server erstellen",
        exact: true,
      });
      await until(
        () => focused(dialog.getByLabel("Name", { exact: true })),
        Boolean,
        "server-name-autofocus",
      );
      await capture("06a-server-autofocus");
      await page.keyboard.press("Escape");
      await dialog.waitFor({ state: "hidden" });
      await capture("06b-server-escape");
      assert.ok(
        await focused(opener),
        "server dialog Escape lost opener focus",
      );
    },
  );

  await check(
    "row menu opens by keyboard, walks its submenu and Escape restores focus",
    async () => {
      // A mouse and keyboard: on a touch screen the menu is a bottom sheet.
      const desk = await browser.newContext({
        storageState: await member.context.storageState(),
        viewport: { width: 1280, height: 720 },
      });
      contexts.push(desk);
      // A second device of the member's: closed with its check, or it stays
      // at the chat's end and reads what later checks need unread.
      try {
        const page = await desk.newPage();
        page.setDefaultTimeout(12_000);
        page.on("pageerror", (error) => errors.push(error.message));
        await page.goto(`${base}${chatPath}`);
        const link = page.locator(`a.channel-row-link[href="${chatPath}"]`);
        const entry = (name) =>
          page.getByRole("menuitem", { name, exact: true });
        const menu = page.getByRole("menu", { name: /^#/ });
        await link.focus();
        await page.keyboard.press("Shift+F10");
        await menu.waitFor();
        await until(
          () => focused(entry("Als gelesen markieren")),
          Boolean,
          "row-menu-first-entry",
        );
        await page.keyboard.press("ArrowDown");
        const mute = entry("Stummschalten");
        assert.ok(await focused(mute), "↓ did not reach Stummschalten");
        await page.keyboard.press("ArrowRight");
        await until(
          () => focused(entry("15 Minuten")),
          Boolean,
          "row-submenu-first-entry",
        );
        await page.keyboard.press("ArrowDown");
        assert.ok(await focused(entry("1 Stunde")), "↓ in the submenu");
        // Beside the menu, not held and clipped by it while it still grows.
        const [box, sub] = await Promise.all([
          menu.boundingBox(),
          page.getByRole("menu", { name: "Stummschalten" }).boundingBox(),
        ]);
        assert.ok(
          box && sub && sub.x >= box.x + box.width,
          "the submenu is not beside the menu",
        );
        await page.screenshot({
          path: `${output}/06c-row-submenu-keyboard.png`,
        });
        // Esc closes the submenu first, back on its entry; Ende and ↓ wrap.
        // A member's channel menu ends with "Kanal anheften" (GEL-182).
        await page.keyboard.press("Escape");
        await entry("15 Minuten").waitFor({ state: "hidden" });
        assert.ok(await focused(mute), "Esc lost the submenu's entry");
        await page.keyboard.press("End");
        assert.ok(
          await focused(entry("Kanal anheften")),
          "Ende did not reach the last entry",
        );
        await page.keyboard.press("ArrowDown");
        assert.ok(
          await focused(entry("Als gelesen markieren")),
          "↓ did not wrap to the first entry",
        );
        await page.keyboard.press("Escape");
        await menu.waitFor({ state: "hidden" });
        assert.ok(await focused(link), "Esc did not return focus to the row");
        // From the row's "…" too: the menu keys work anywhere in the row.
        await link.hover();
        const more = page.getByRole("button", { name: /^Aktionen für #/ });
        await more.focus();
        await page.keyboard.press("Shift+F10");
        await menu.waitFor();
        await page.keyboard.press("Escape");
        await menu.waitFor({ state: "hidden" });
        assert.ok(await focused(more), "Esc did not return focus to the …");
      } finally {
        await desk.close();
      }
    },
  );

  await check(
    "search jumps to a message by keyboard and Escape restores its button",
    async () => {
      // Strg+F opens the look-up at its field; typing searches in place.
      const field = page.getByRole("searchbox", {
        name: "In dieser Unterhaltung suchen",
        exact: true,
      });
      await page.keyboard.press("Control+f");
      await until(() => focused(field), Boolean, "search-field-focus");
      await page.keyboard.type(needle);
      const hit = page.getByRole("button", {
        name: `Zur Nachricht von A11y owner in #${textName}: ${needle}`,
        exact: true,
      });
      await hit.waitFor();
      await tabTo(hit);
      await capture("07-search-keyboard");
      await page.keyboard.press("Enter");
      const target = log.getByRole("article").filter({ hasText: needle });
      await until(() => focused(target), Boolean, "message-target-focus");
      await capture("08-found-message-keyboard");
      await page.keyboard.press("Control+f");
      await until(() => focused(field), Boolean, "search-field-again");
      await page.keyboard.press("Escape");
      if (await field.count()) await page.keyboard.press("Escape");
      await field.waitFor({ state: "hidden" });
      await capture("09-search-closed-focus");
      assert.ok(
        await focused(page.getByRole("button", { name: "Suche", exact: true })),
        "closing search lost keyboard focus",
      );
    },
  );

  await check(
    "settings areas are reachable with native Tab/Enter at short height",
    async () => {
      await page.goto(`${base}/settings`);
      await page
        .getByRole("heading", { name: "Einstellungen", exact: true })
        .waitFor();
      const nav = page.getByRole("navigation", {
        name: "Einstellungsbereiche",
        exact: true,
      });
      await matrix("10-settings", () =>
        page
          .getByRole("heading", { name: "Darstellung", exact: true })
          .waitFor(),
      );
      // A phone: the areas are a list, each area a page of its own with a
      // way back to the list.
      await page.setViewportSize({ width: 390, height: 400 });
      await page.goto(`${base}/settings`);
      const back = page.getByRole("button", {
        name: "Alle Einstellungen",
        exact: true,
      });
      for (const area of ["Themes", "Audio", "Video", "Benachrichtigungen"]) {
        const link = nav.getByRole("link", { name: area, exact: true });
        await link.waitFor();
        await tabTo(link);
        await page.keyboard.press("Enter");
        const heading = page.getByRole("heading", { name: area, exact: true });
        await heading.waitFor();
        await capture(`11-settings-${area}`);
        assert.ok(
          await focused(heading),
          `${area}: focus did not move to the area's heading`,
        );
        if (area === "Benachrichtigungen") break;
        await tabTo(back);
        await page.keyboard.press("Enter");
      }
      const firstControl = page
        .locator(
          ".settings-area input, .settings-area select, .settings-area button",
        )
        .first();
      await tabTo(firstControl);
      await capture("12-settings-control-focus");
      const box = await firstControl.boundingBox();
      assert.ok(
        box && box.y >= 0 && box.y + box.height <= 400,
        "focused settings control is obscured",
      );
    },
  );

  await check(
    "history PageDown/End works while picker and message actions preserve the anchor",
    async () => {
      await page.goto(`${base}${chatPath}`);
      await page.setViewportSize({ width: 1280, height: 720 });
      const own = (
        await api(member, `/channels/${textId}/messages`, "POST", {
          content: "Keyboard owned action target",
        })
      ).body;
      for (let i = 0; i < 25; i++) {
        assert.equal(
          (
            await api(owner, `/channels/${textId}/messages`, "POST", {
              content: `Keyboard history ${i}`,
            })
          ).status,
          201,
        );
      }
      await log.getByText("Keyboard history 24", { exact: true }).waitFor();
      const lastAdd = log
        .getByRole("button", { name: "Reaktion hinzufügen", exact: true })
        .last();
      await lastAdd.focus();
      await page.keyboard.press("Home");
      await until(
        () => log.evaluate((el) => el.scrollTop),
        (top) => top < 30,
        "native-history-home",
      );
      const oldRow = log.locator("[data-index]").filter({ hasText: needle });
      const add = oldRow.getByRole("button", {
        name: "Reaktion hinzufügen",
        exact: true,
      });
      await add.focus();
      const before = await log.evaluate((el) => el.scrollTop);
      await page.keyboard.press("Enter");
      const picker = page.getByRole("dialog", {
        name: "Reaktion auswählen",
        exact: true,
      });
      const emoji = picker.getByRole("button").first();
      await emoji.waitFor();
      await tabTo(emoji);
      await page.keyboard.press("End");
      await capture("12a-picker-end-history");
      assert.equal(
        await log.evaluate((el) => el.scrollTop),
        before,
        "End inside picker jumped canonical history",
      );
      await page.keyboard.press("PageDown");
      assert.equal(
        await log.evaluate((el) => el.scrollTop),
        before,
        "PageDown inside picker jumped canonical history",
      );
      await page.keyboard.press("Escape");
      const ownedRow = log
        .locator("[data-index]")
        .filter({ hasText: own.content });
      const edit = ownedRow.getByRole("button", {
        name: "Nachricht bearbeiten",
        exact: true,
      });
      await edit.focus();
      await page.keyboard.press("Enter");
      const input = ownedRow.locator("textarea");
      await until(() => focused(input), Boolean, "own-message-edit-focus");
      // The history's position once it has held still for a few frames.
      const stillTop = () =>
        log.evaluate(async (el) => {
          let still = 0;
          let last = el.scrollTop;
          while (still < 5) {
            await new Promise(requestAnimationFrame);
            still = el.scrollTop === last ? still + 1 : 0;
            last = el.scrollTop;
          }
          return last;
        });
      // The row grows into the editor and the list keeps its anchor.
      const editTop = await stillTop();
      // End belongs to the editor, not to the list, which ignores keys typed
      // in fields: the caret goes to the end and the history stays. The
      // caret's arrival shows the key was handled.
      await input.evaluate((el) => el.setSelectionRange(0, 0));
      await page.keyboard.press("End");
      await until(
        () => input.evaluate((el) => el.selectionStart === el.value.length),
        Boolean,
        "edit-end-caret",
      );
      assert.equal(
        await stillTop(),
        editTop,
        "editing keys jumped canonical history",
      );
      // PageDown in the edit field is left to the browser (GEL-439): Chromium
      // passes it from a field that cannot scroll on to the list, so the
      // history may move. The edit stays open, with its text and the focus.
      // The list renders its rows for where it came to rest.
      const editText = await input.inputValue();
      await page.keyboard.press("PageDown");
      await stillTop();
      assert.equal(await input.count(), 1, "edit PageDown closed the edit");
      assert.equal(
        await input.inputValue(),
        editText,
        "edit PageDown changed the edit text",
      );
      assert.ok(await focused(input), "edit PageDown lost the edit focus");
      await page.keyboard.press("Escape");
      await capture("12b-edit-escape");
      // Asserted in its own check below, so this one goes on.
      escapeFocus = await focused(edit);
      // The edit field's PageDown may have taken the history to its end;
      // Home brings it back, so the history's own PageDown has room to move.
      await page.keyboard.press("Home");
      await until(
        () => log.evaluate((el) => el.scrollTop),
        (top) => top < 30,
        "native-history-home-after-edit",
      );
      const homeTop = await stillTop();
      // From the first message the key goes to the last one in view; the
      // next press takes the history a screen further.
      await page.keyboard.press("PageDown");
      await stillTop();
      await page.keyboard.press("PageDown");
      await until(
        () => log.evaluate((el) => el.scrollTop),
        (top) => top > homeTop + 50,
        "native-history-pagedown",
      );
      const visibleAdd = log
        .getByRole("button", { name: "Reaktion hinzufügen", exact: true })
        .last();
      await visibleAdd.focus();
      await page.keyboard.press("End");
      await until(
        () =>
          log.evaluate(
            (el) => el.scrollHeight - el.scrollTop - el.clientHeight,
          ),
        (gap) => gap <= 16,
        "native-history-end",
      );
      await capture("12c-history-end");
    },
  );

  await check(
    "Esc while editing returns focus to the edit button",
    async () => {
      assert.ok(escapeFocus !== undefined, "the edit was not reached");
      assert.ok(escapeFocus, "edit Escape lost opener focus");
    },
  );
  await check(
    "a message is answered and deleted with the keyboard alone",
    async () => {
      await page.goto(`${base}${chatPath}`);
      await page.setViewportSize({ width: 1280, height: 720 });
      // The chat may open at the first unread message, not at the newest.
      await log.getByRole("article").first().waitFor();
      const composer = page.locator("form textarea").last();
      const message = (text) =>
        log.getByRole("article").filter({ hasText: text }).last();
      const onMessage = (text, name) =>
        until(() => focused(message(text)), Boolean, name);
      // Past the composer's own buttons into the list, at its stop.
      const intoList = async () => {
        for (let i = 0; i < 12; i++) {
          await page.keyboard.press("Shift+Tab");
          if (await log.evaluate((el) => el.contains(document.activeElement)))
            return;
        }
        throw new Error("Shift+Tab does not reach the message list");
      };
      await composer.focus();
      await intoList();
      await page.keyboard.press("End");
      await onMessage("Keyboard history 24", "keyboard-into-list");
      await page.keyboard.press("ArrowUp");
      await onMessage("Keyboard history 23", "keyboard-message-up");
      await page.keyboard.press("r");
      await until(() => focused(composer), Boolean, "keyboard-reply-composer");
      await page.keyboard.type("Keyboard only reply");
      await page.keyboard.press("Enter");
      const reply = message("Keyboard only reply");
      await reply.waitFor();
      await reply.getByText("Keyboard history 23").waitFor();
      const id = async () => {
        const { body } = await api(member, `/channels/${textId}/messages`);
        return body.messages.find((m) => m.content === "Keyboard only reply")
          ?.id;
      };
      assert.ok(await until(id, Boolean, "keyboard-reply-sent"));
      await intoList();
      await page.keyboard.press("End");
      await onMessage("Keyboard only reply", "keyboard-own-message");
      await page.keyboard.press("Delete");
      const question = page.getByRole("alertdialog", {
        name: "Nachricht löschen?",
      });
      await question.waitFor();
      await capture("12d-keyboard-delete");
      await tabTo(
        question.getByRole("button", { name: "Löschen", exact: true }),
        5,
      );
      await page.keyboard.press("Enter");
      await reply.waitFor({ state: "hidden" });
      await until(id, (found) => !found, "keyboard-reply-deleted");
      await page.keyboard.press("Escape");
      await until(
        () => focused(composer),
        Boolean,
        "keyboard-back-to-composer",
      );
    },
  );
  await check(
    "real local call dock remains reachable across chat and short-height navigation",
    async () => {
      await page.goto(`${base}${voicePath}`);
      const join = page.getByRole("button", { name: "Beitreten", exact: true });
      await join.waitFor();
      await join.focus();
      await page.keyboard.press("Enter");
      const dock = page.getByRole("region", {
        name: "Aktive Medien",
        exact: true,
      });
      // The link names the state, the channel and, after it, the server.
      await dock
        .getByRole("link", { name: /^Verbunden: keyboard-call( · |$)/ })
        .waitFor();
      // SPA navigation preserves the actual call and its dock ownership.
      await page.setViewportSize({ width: 1280, height: 720 });
      await page.locator(`a.channel-row-link[href="${chatPath}"]`).click();
      await log.waitFor();
      await matrix("13-call-dock", () => dock.waitFor());
      await page.setViewportSize({ width: 390, height: 400 });
      const composer = page.locator("form textarea").last();
      await composer.focus();
      await page.keyboard.type("Call dock keyboard send");
      const composerState = await capture("13b-call-composer-focus");
      assert.ok(
        composerState.composer.bottom <= composerState.dock.y,
        `focused composer is covered by dock: ${composerState.composer.bottom}>${composerState.dock.y}`,
      );
      await page.keyboard.press("Enter");
      await until(
        async () =>
          (
            await api(member, `/channels/${textId}/messages`)
          ).body.messages.some(
            (row) => row.content === "Call dock keyboard send",
          ),
        Boolean,
        "native-composer-send-with-call-dock",
      );
      // The next step needs a history with no room to show a message: take
      // the room the call bar and the composer leave it off the window.
      const room = await log.evaluate((el) => el.clientHeight);
      if (room > 16)
        await page.setViewportSize({ width: 390, height: 400 - room + 8 });
      await until(
        () => log.evaluate((el) => el.clientHeight),
        (height) => height <= 16,
        "fixture must have a clipped canonical viewport",
      );
      const unreadBefore = (await api(member, "/messages/unread")).body.find(
        (row) => row.channel_id === textId,
      ).unread_count;
      assert.equal(
        (
          await api(owner, `/channels/${textId}/messages`, "POST", {
            content: "Clipped viewport incoming message",
          })
        ).status,
        201,
      );
      await until(
        async () =>
          (await api(member, "/messages/unread")).body.find(
            (row) => row.channel_id === textId,
          ).unread_count,
        (count) => count === unreadBefore + 1,
        "clipped-message-viewport-remains-unread",
      );
      // A read goes out 600 ms after the list sees the newest
      // (useMarkRead), and nothing signals one that does not: hold the
      // clipped list 900 ms, the window search-context uses, and count again.
      await new Promise((resolve) => setTimeout(resolve, 900));
      assert.equal(
        (await api(member, "/messages/unread")).body.find(
          (row) => row.channel_id === textId,
        ).unread_count,
        unreadBefore + 1,
        "clipped-message-viewport-remains-unread: read while clipped",
      );
      await page.setViewportSize({ width: 390, height: 400 });
      await composer.fill("unsent short-height draft");
      const searchButton = page.getByRole("button", {
        name: "Suche",
        exact: true,
      });
      await searchButton.focus();
      await page.keyboard.press("Enter");
      const searchInput = page.getByRole("searchbox", {
        name: "Auf diesem Server suchen",
        exact: true,
      });
      await searchInput.fill("Call dock keyboard send");
      const hit = page.getByRole("button", {
        name: `Zur Nachricht von A11y member in #${textName}: Call dock keyboard send`,
        exact: true,
      });
      await hit.waitFor();
      await capture("13c-call-search-short");
      await hit.focus();
      await page.keyboard.press("Enter");
      const found = log
        .getByRole("article")
        .filter({ hasText: "Call dock keyboard send" });
      await until(() => focused(found), Boolean, "call-dock-found-message");
      assert.ok(
        await log.evaluate((el) => el.clientHeight >= 40),
        "short-height call chat has no readable message viewport",
      );
      assert.equal(await composer.inputValue(), "unsent short-height draft");
      // The clipped message's unread state was checked while the list had no
      // room; at 400 px it is on screen again and is read, as it should be.
      const mute = dock.getByRole("button", {
        name: "Stummschalten",
        exact: true,
      });
      await mute.focus();
      await page.keyboard.press("Enter");
      assert.equal(
        await dock
          .getByRole("button", { name: "Stummschalten", exact: true })
          .getAttribute("aria-pressed"),
        "true",
      );
      await page.keyboard.press("Enter");
      // #570: the avatar opens one account popover, a menu for the keys:
      // ↓ from the status field to the entries, round the ends, Esc back
      // to the avatar. The call goes on. Beside the sidebar: on a phone the
      // popover is a sheet that starts on its title.
      await page.setViewportSize({ width: 1280, height: 720 });
      const profile = page.locator(".user-panel-profile");
      await tabTo(profile);
      await page.keyboard.press("Enter");
      const account = page.getByRole("dialog", {
        name: "Benutzerkonto",
        exact: true,
      });
      await account.waitFor();
      const field = account.locator("#user-status-text");
      if (touch) {
        // A touch screen gets the bottom sheet, which starts on its title;
        // Tab leads over the emoji button into the status field. Elsewhere
        // it is the popover, which starts in the field.
        assert.ok(
          await focused(
            account.getByRole("heading", {
              name: "Benutzerkonto",
              exact: true,
            }),
          ),
          "the account sheet does not start on its title",
        );
        await page.keyboard.press("Tab");
        assert.ok(
          await focused(account.locator(".status-editor button").first()),
          "Tab from the title does not reach the emoji button",
        );
        await page.keyboard.press("Tab");
      }
      assert.ok(await focused(field), "the status field has no focus");
      // The entries: the presence modes (#590), then the account's own.
      const first = account
        .locator('[role="menuitem"], [role="menuitemradio"]')
        .first();
      await page.keyboard.press("ArrowDown");
      assert.ok(await focused(first), "↓ from the status field");
      await page.keyboard.press("End");
      assert.ok(
        await focused(
          account.getByRole("menuitem", { name: "Abmelden", exact: true }),
        ),
        "End",
      );
      await page.keyboard.press("ArrowDown");
      assert.ok(await focused(first), "↓ round the end");
      await capture("14-account-popover");
      await page.keyboard.press("Escape");
      await account.waitFor({ state: "hidden" });
      assert.ok(await focused(profile));
      // The gear opens the call's settings, Audio; the call bar stays.
      const gear = page.locator(".user-panel").getByRole("link", {
        name: "Einstellungen",
        exact: true,
      });
      await tabTo(gear);
      await page.keyboard.press("Enter");
      await page.waitForURL((url) => url.pathname === "/settings/audio");
      await dock.waitFor();
      await page.goBack();
      const leave = dock.getByRole("button", {
        name: "Verlassen",
        exact: true,
      });
      // From the page's first element, past the chat's history of about 30
      // messages: Tab enters the message list at one message and goes
      // through its controls only (GEL-438, GEL-104), so that history does
      // not add a press per message and action.
      await page.evaluate(() =>
        [...document.querySelectorAll("a[href], button, input, [tabindex]")]
          .find(
            (element) =>
              element.tabIndex >= 0 &&
              !element.disabled &&
              element.checkVisibility(),
          )
          .focus(),
      );
      const presses = await tabTo(leave, TAB_STOPS_TO_LEAVE);
      console.log(`Verlassen after ${presses} Tab presses from the top`);
      await capture("15-call-leave-focus");
      await page.keyboard.press("Enter");
      await dock.waitFor({ state: "hidden" });
    },
  );
  assert.deepEqual(errors, [], "uncaught browser errors");
} finally {
  if (member) {
    await member.page
      .evaluate(async () => {
        const { leaveVoice } = await import("/src/voice/session.ts");
        await leaveVoice();
      })
      .catch(() => {});
  }
  if (server && owner)
    await api(owner, `/servers/${server}`, "DELETE").catch(() => {});
  for (const context of contexts) await context.close();
  await browser.close();
  await writeFile(
    `${output}/report.json`,
    JSON.stringify(
      {
        base,
        engine,
        version,
        checks,
        failures,
        errors,
        screenshots,
        limits: [
          `local headless ${engine}; fake microphone/camera capture`,
          "viewports model widths, rotation and reduced height; physical iOS and Omarchy keyboard/suspend remain untested",
          "OS notification permission is outside this acceptance",
        ],
      },
      null,
      2,
    ),
  );
}
// settle() also fails a run in which no check passed, such as a filter that
// matches only an expected failure, or none.
assert.deepEqual(
  settle(EXPECTED_FAILURES, {
    passed: checks,
    failed: failures,
    included: (name) =>
      !process.env.GELABBER_A11Y_ONLY ||
      name.includes(process.env.GELABBER_A11Y_ONLY),
  }),
  [],
);
