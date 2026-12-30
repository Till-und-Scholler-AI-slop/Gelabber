// Local real API/browser acceptance; creates disposable accounts and messages.
// Start an isolated migrated API + Vite first. Never point this at production.
/* global process, console, document, window, URL, crypto */
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { chromium, firefox } from "playwright";
const origin = new URL(
  process.env.GELABBER_REACTIONS_URL ?? "http://127.0.0.1:5173",
);
assert.ok(["127.0.0.1", "localhost", "[::1]"].includes(origin.hostname));
assert.ok(
  !origin.username && !origin.password && !origin.search && !origin.hash,
);
const output =
  process.env.GELABBER_REACTIONS_OUTPUT ?? "/tmp/gelabber-reactions-browser";
await mkdir(output, { recursive: true });
const results = [];
for (const engine of [chromium, firefox]) {
  const browser = await engine.launch();
  try {
    const contexts = await Promise.all(
      [1280, 390, 320].map((width) =>
        browser.newContext({
          viewport: { width, height: 844 },
          locale: "de-DE",
        }),
      ),
    );
    const pages = await Promise.all(
      contexts.map((context) => context.newPage()),
    );
    const errors = [];
    pages.forEach((page) =>
      page.on("pageerror", (error) => errors.push(error.message)),
    );
    const tokens = new Map();
    async function request(index, method, path, body, expected = 200) {
      const response = await contexts[index].request.fetch(
        new URL(`/api${path}`, origin).href,
        {
          method,
          ...(body !== undefined ? { data: body } : {}),
          headers: tokens.has(index)
            ? { "x-csrf-token": tokens.get(index) }
            : {},
        },
      );
      const value = response.status() === 204 ? null : await response.json();
      assert.equal(
        response.status(),
        expected,
        `${method} ${path}: ${JSON.stringify(value)}`,
      );
      if (value?.csrf_token) tokens.set(index, value.csrf_token);
      return value;
    }
    const nonce = crypto.randomUUID();
    const accounts = [];
    for (let i = 0; i < contexts.length; i++) {
      await request(i, "GET", "/auth/session");
      accounts.push(
        (
          await request(
            i,
            "POST",
            "/auth/register",
            {
              email: `${nonce}-${i}@test.invalid`,
              password: "local-test-password",
              name: `Reactions ${i}`,
              username: `reactions.${nonce.slice(0, 8)}.${i}`,
            },
            201,
          )
        ).user,
      );
    }
    const server = await request(
      0,
      "POST",
      "/servers",
      { name: "Reaction acceptance" },
      201,
    );
    const channel = server.channels.find(
      (channel) => channel.kind === "text",
    ).id;
    const invite = await request(
      0,
      "POST",
      `/servers/${server.id}/invites`,
      {},
      201,
    );
    await request(1, "POST", `/invites/${invite.code}/join`);
    const message = await request(
      0,
      "POST",
      `/channels/${channel}/messages`,
      { content: `Reaction-${nonce}` },
      201,
    );
    const target = new URL(`/s/${server.id}/c/${channel}`, origin).href;
    await Promise.all(pages.slice(0, 2).map((page) => page.goto(target)));
    const member = pages[1];
    const row = (page) =>
      page.locator(".lr-message-row").filter({ hasText: `Reaction-${nonce}` });
    await row(member)
      .getByRole("button", { name: "Reaktion hinzufügen", exact: true })
      .waitFor();
    // The add button sits in the row's hover toolbar.
    await row(member).hover();
    await row(member)
      .getByRole("button", { name: "Reaktion hinzufügen", exact: true })
      .click();
    // First the usual ones in a row, then all of them.
    await member
      .getByRole("button", { name: "Andere Reaktion auswählen", exact: true })
      .click();
    const dialog = member.getByRole("dialog", { name: "Reaktion auswählen" });
    await dialog.getByRole("searchbox").fill("rotes Herz");
    let releaseReaction;
    const heldReaction = new Promise((resolve) => {
      releaseReaction = resolve;
    });
    const reactionRoute = "**/api/messages/*/reactions/*";
    await member.route(reactionRoute, async (route) => {
      await heldReaction;
      await route.continue();
    });
    const composer = member.locator("form textarea").last();
    try {
      await dialog
        .getByRole("button", { name: "rotes Herz", exact: true })
        .press("Enter");
      await dialog.waitFor({ state: "hidden" });
      await member.waitForFunction(
        () =>
          document.activeElement?.getAttribute("aria-label") ===
          "Reaktion hinzufügen",
        null,
        { timeout: 3000 },
      );
      await composer.focus();
      await composer.fill("typing while the reaction is pending");
    } finally {
      releaseReaction();
    }
    await member.waitForFunction(
      () =>
        document
          .querySelector('[aria-label="❤️: 1 Reaktion, du hast reagiert"]')
          ?.getAttribute("aria-pressed") === "true",
    );
    await member.waitForFunction(
      () =>
        document
          .querySelector('[aria-label="❤️: 1 Reaktion, du hast reagiert"]')
          ?.getAttribute("aria-disabled") === null,
    );
    assert.equal(
      await composer.evaluate((element) => document.activeElement === element),
      true,
      "settled reaction must not steal a later composer focus",
    );
    await composer.fill("");
    await member.unroute(reactionRoute);
    // Removing the last vote must also survive the Redis cjson [] -> {} shape.
    await row(member)
      .getByRole("button", {
        name: "❤️: 1 Reaktion, du hast reagiert",
        exact: true,
      })
      .press("Enter");
    await row(member)
      .getByRole("button", {
        name: "❤️: 1 Reaktion, du hast reagiert",
        exact: true,
      })
      .waitFor({ state: "detached" });
    await row(pages[0])
      .getByRole("button", { name: "❤️: 1 Reaktion", exact: true })
      .waitFor({ state: "detached" });
    assert.equal(
      await member.evaluate(() =>
        document.activeElement?.getAttribute("aria-label"),
      ),
      "Reaktion hinzufügen",
      "removed last chip returns focus to Add",
    );
    const heart = `/messages/${message.id}/reactions/${encodeURIComponent("❤️")}`;
    await request(1, "PUT", heart);
    await row(member)
      .getByRole("button", {
        name: "❤️: 1 Reaktion, du hast reagiert",
        exact: true,
      })
      .waitFor();
    await request(0, "PUT", heart);
    await row(member)
      .getByRole("button", {
        name: "❤️: 2 Reaktionen, du hast reagiert",
        exact: true,
      })
      .waitFor();
    const thumb = `/messages/${message.id}/reactions/${encodeURIComponent("👍")}`;
    await request(0, "PUT", thumb);
    await row(member)
      .getByRole("button", { name: "👍: 1 Reaktion", exact: true })
      .click();
    await row(member)
      .getByRole("button", {
        name: "👍: 2 Reaktionen, du hast reagiert",
        exact: true,
      })
      .waitFor();
    const snapshot = (
      await request(1, "GET", `/channels/${channel}/messages`)
    ).messages.find((entry) => entry.id === message.id);
    assert.equal(snapshot.content, message.content);
    assert.equal(snapshot.edited_at, null);
    assert.equal(snapshot.reactions.length, 2);
    // The add button sits in the row's hover toolbar.
    await row(member).hover();
    await row(member)
      .getByRole("button", { name: "Reaktion hinzufügen", exact: true })
      .click();
    await member
      .getByRole("button", { name: "Andere Reaktion auswählen", exact: true })
      .click();
    await dialog.getByRole("searchbox").waitFor();
    await member.keyboard.press("Escape");
    assert.equal(
      await member.evaluate(() =>
        document.activeElement?.getAttribute("aria-label"),
      ),
      "Reaktion hinzufügen",
    );
    await member.screenshot({
      path: `${output}/${engine.name()}-mobile.png`,
      fullPage: true,
    });
    // A held finger on a chip shows who reacted (GEL-100), on a phone's
    // width; a profile opens over the list and goes back to it.
    const given = row(member).getByRole("button", {
      name: "👍: 2 Reaktionen, du hast reagiert",
      exact: true,
    });
    const chipBox = await given.boundingBox();
    assert.ok(chipBox);
    await given.dispatchEvent("pointerdown", {
      pointerType: "touch",
      isPrimary: true,
      clientX: chipBox.x + 5,
      clientY: chipBox.y + 5,
    });
    const reactors = member.getByRole("dialog", {
      name: "Reaktionen",
      exact: true,
    });
    await reactors
      .getByRole("tab", { name: "👍: 2 Reaktionen", selected: true })
      .waitFor();
    const dialogBox = await reactors.boundingBox();
    assert.ok(
      dialogBox && dialogBox.x >= 0 && dialogBox.x + dialogBox.width <= 390,
      "the list of people fits a phone",
    );
    await member.screenshot({ path: `${output}/${engine.name()}-people.png` });
    await reactors.getByRole("button", { name: "Reactions 0" }).click();
    const card = member
      .getByRole("dialog")
      .filter({ hasText: `@reactions.${nonce.slice(0, 8)}.0` });
    await card.waitFor();
    await member.keyboard.press("Escape");
    await card.waitFor({ state: "detached" });
    await reactors
      .getByRole("button", { name: "Reaktion 👍 entfernen" })
      .click();
    await reactors.getByRole("tab", { name: "👍: 1 Reaktion" }).waitFor();
    await member.keyboard.press("Escape");
    await row(member)
      .getByRole("button", { name: "👍: 1 Reaktion", exact: true })
      .waitFor();
    await member.setViewportSize({ width: 320, height: 520 });
    // The add button sits in the row's hover toolbar.
    await row(member).hover();
    await row(member)
      .getByRole("button", { name: "Reaktion hinzufügen", exact: true })
      .click();
    await member
      .getByRole("button", { name: "Andere Reaktion auswählen", exact: true })
      .click();
    await dialog.getByRole("searchbox").fill("Katze");
    assert.equal(
      await member.evaluate(
        () => document.documentElement.scrollWidth > window.innerWidth,
      ),
      false,
    );
    assert.equal(
      await dialog.evaluate(
        (element) => element.scrollWidth > element.clientWidth + 1,
      ),
      false,
    );
    await member.screenshot({
      path: `${output}/${engine.name()}-picker-320.png`,
      fullPage: true,
    });
    await member.keyboard.press("Escape");
    // Remote chips can wrap and resize an already measured virtual row. The
    // reader's visible message must stay put while reading older history.
    const history = await request(
      0,
      "POST",
      `/servers/${server.id}/channels`,
      { name: "reaction-history", kind: "text" },
      201,
    );
    const historyMessages = [];
    for (let i = 0; i < 40; i++) {
      historyMessages.push(
        await request(
          0,
          "POST",
          `/channels/${history.id}/messages`,
          { content: `History-anchor-${i}` },
          201,
        ),
      );
    }
    // Read up to here: the reader comes back to the end of a read channel
    // (one never read opens at its first message, GEL-122).
    await request(1, "PUT", `/channels/${history.id}/read`, {});
    await member.goto(new URL(`/s/${server.id}/c/${history.id}`, origin).href);
    const log = member.getByRole("log", { name: "Nachrichten" });
    await log
      .locator(".lr-message-row")
      .filter({ hasText: "History-anchor-39" })
      .waitFor();
    const logBox = await log.boundingBox();
    assert.ok(logBox);
    await member.mouse.move(
      logBox.x + logBox.width / 2,
      logBox.y + logBox.height / 2,
    );
    await member.mouse.wheel(0, -400);
    await member.waitForFunction(() => {
      const element = document.querySelector('[role="log"]');
      return (
        element &&
        element.scrollHeight - element.scrollTop - element.clientHeight > 200
      );
    });
    const geometry = await log.evaluate((element) => {
      const top = element.getBoundingClientRect().top;
      const rows = [...element.querySelectorAll(".lr-message-row")].map(
        (row) => ({
          index: Number(
            row
              .querySelector(".lr-message-text")
              ?.textContent?.match(/History-anchor-(\d+)/)?.[1],
          ),
          top: row.getBoundingClientRect().top,
          height: row.getBoundingClientRect().height,
        }),
      );
      return {
        anchor: rows.find((row) => row.top >= top),
        above: rows.filter((row) => row.top + row.height <= top).at(-1),
      };
    });
    assert.ok(
      geometry.anchor && geometry.above,
      "fixture needs a visible anchor and an overscan row above it",
    );
    const anchorRow = log.locator(".lr-message-row").filter({
      has: member.getByText(`History-anchor-${geometry.anchor.index}`, {
        exact: true,
      }),
    });
    const growingRow = log.locator(".lr-message-row").filter({
      has: member.getByText(`History-anchor-${geometry.above.index}`, {
        exact: true,
      }),
    });
    const emojis = [
      "😀",
      "😂",
      "😅",
      "😇",
      "🙂",
      "🙃",
      "😉",
      "😊",
      "😍",
      "🥰",
      "😘",
      "😋",
      "😎",
      "🤔",
      "😴",
      "😮",
      "😢",
      "😡",
      "👍",
      "❤️",
    ];
    for (const emoji of emojis) {
      await request(
        0,
        "PUT",
        `/messages/${historyMessages[geometry.above.index].id}/reactions/${encodeURIComponent(emoji)}`,
      );
    }
    await growingRow
      .getByRole("button", { name: "❤️: 1 Reaktion", exact: true })
      .waitFor();
    await member.waitForFunction(
      ({ index, oldHeight }) => {
        const row = [...document.querySelectorAll(".lr-message-row")].find(
          (row) =>
            row.querySelector(".lr-message-text")?.textContent ===
            `History-anchor-${index}`,
        );
        return row && row.getBoundingClientRect().height > oldHeight + 30;
      },
      { index: geometry.above.index, oldHeight: geometry.above.height },
    );
    // Wait for the browser's native measurement/scroll adjustment, not a
    // programmatic scrollTo that would hide a jump.
    await member.waitForFunction(
      ({ index, top }) => {
        const row = [...document.querySelectorAll(".lr-message-row")].find(
          (row) =>
            row.querySelector(".lr-message-text")?.textContent ===
            `History-anchor-${index}`,
        );
        return row && Math.abs(row.getBoundingClientRect().top - top) <= 3;
      },
      { index: geometry.anchor.index, top: geometry.anchor.top },
    );
    await member.waitForTimeout(300);
    const finalAnchor = await anchorRow.boundingBox();
    assert.ok(
      finalAnchor && Math.abs(finalAnchor.y - geometry.anchor.top) <= 3,
      "visible history anchor must remain stable after ResizeObserver settles",
    );
    assert.ok(
      await log.evaluate(
        (element) =>
          element.scrollHeight - element.scrollTop - element.clientHeight > 200,
      ),
    );
    await member.screenshot({
      path: `${output}/${engine.name()}-history-anchor.png`,
      fullPage: true,
    });
    await member.goto(target);
    await row(member)
      .getByRole("button", {
        name: "❤️: 2 Reaktionen, du hast reagiert",
        exact: true,
      })
      .waitFor();
    await request(0, "PATCH", `/messages/${message.id}`, {
      content: `Reaction-${nonce} edited`,
    });
    await row(member)
      .getByText(`Reaction-${nonce} edited`, { exact: false })
      .waitFor();
    await row(member)
      .getByRole("button", {
        name: "❤️: 2 Reaktionen, du hast reagiert",
        exact: true,
      })
      .waitFor();
    const readOnlyMessage = await request(
      0,
      "POST",
      `/channels/${channel}/messages`,
      { content: `Focus-only-${nonce}` },
      201,
    );
    await request(
      1,
      "PUT",
      `/messages/${readOnlyMessage.id}/reactions/${encodeURIComponent("❤️")}`,
    );
    // Without writing or reacting, but still seeing the channels: since
    // GEL-103, "Kanäle sehen" is a permission of its own.
    await request(0, "PATCH", `/servers/${server.id}`, {
      member_permissions: ["view_channels", "send_files", "join_voice"],
    });
    await member.reload();
    await row(member)
      .getByRole("button", {
        name: "❤️: 2 Reaktionen, du hast reagiert",
        exact: true,
      })
      .waitFor();
    assert.equal(
      await row(member)
        .getByRole("button", { name: "Reaktion hinzufügen", exact: true })
        .count(),
      0,
    );
    await row(member)
      .getByRole("button", {
        name: "❤️: 2 Reaktionen, du hast reagiert",
        exact: true,
      })
      .press("Enter");
    await row(member)
      .getByRole("button", { name: "❤️: 1 Reaktion", exact: true })
      .waitFor();
    assert.equal(
      await row(member)
        .getByRole("button", { name: "❤️: 1 Reaktion", exact: true })
        .isDisabled(),
      true,
    );
    const readOnlyRow = member
      .locator(".lr-message-row")
      .filter({ hasText: `Focus-only-${nonce}` });
    await readOnlyRow
      .getByRole("button", {
        name: "❤️: 1 Reaktion, du hast reagiert",
        exact: true,
      })
      .press("Enter");
    await readOnlyRow
      .getByRole("button", {
        name: "❤️: 1 Reaktion, du hast reagiert",
        exact: true,
      })
      .waitFor({ state: "detached" });
    assert.equal(
      await readOnlyRow.evaluate(
        (element) => document.activeElement === element,
      ),
      true,
      "read-only removal of last chip returns focus to its message row",
    );
    await request(0, "DELETE", `/messages/${message.id}`, undefined, 204);
    await row(member).waitFor({ state: "detached" });
    // Between people who are no friends a first DM is a message request
    // (#563), which the recipient cannot react to before accepting.
    await request(
      0,
      "POST",
      "/friends/requests",
      { user_id: accounts[1].id },
      201,
    );
    const friends = await request(
      1,
      "POST",
      "/friends/requests",
      { user_id: accounts[0].id },
      200,
    );
    assert.equal(friends.status, "friends");
    const dm = await request(
      0,
      "POST",
      "/dms",
      { user_id: accounts[1].id },
      201,
    );
    const dmMessage = await request(
      0,
      "POST",
      `/channels/${dm.id}/messages`,
      { content: "DM reaction" },
      201,
    );
    await member.goto(new URL(`/d/${dm.id}`, origin).href);
    const dmRow = member
      .locator(".lr-message-row")
      .filter({ hasText: "DM reaction" });
    // The add button sits in the row's hover toolbar.
    await dmRow.hover();
    await dmRow
      .getByRole("button", { name: "Reaktion hinzufügen", exact: true })
      .click();
    await member
      .getByRole("button", { name: "Andere Reaktion auswählen", exact: true })
      .click();
    await member.getByRole("dialog").getByRole("searchbox").fill("Daumen hoch");
    // The chip shows the pending vote while its request runs, and a reload
    // aborts a request still running: the reload below waits for the answer.
    // Waiter and action together: a failed click leaves no waiter unheard.
    const [saved] = await Promise.all([
      member.waitForResponse(
        (response) =>
          response.request().method() === "PUT" &&
          response.url().includes(`/api/messages/${dmMessage.id}/reactions/`),
      ),
      (async () => {
        await member
          .getByRole("dialog")
          .getByRole("button", { name: "Daumen hoch", exact: true })
          .click();
        await dmRow
          .getByRole("button", {
            name: "👍: 1 Reaktion, du hast reagiert",
            exact: true,
          })
          .waitFor();
      })(),
    ]);
    assert.equal(saved.status(), 200, "the DM reaction was not saved");
    const foreign = await contexts[2].request.put(
      new URL(
        `/api/messages/${dmMessage.id}/reactions/${encodeURIComponent("👍")}`,
        origin,
      ).href,
      { headers: { "x-csrf-token": tokens.get(2) } },
    );
    assert.equal(foreign.status(), 404);
    await member.reload();
    await dmRow
      .getByRole("button", {
        name: "👍: 1 Reaktion, du hast reagiert",
        exact: true,
      })
      .waitFor();
    assert.deepEqual(errors, []);
    results.push({
      browser: engine.name(),
      status: "passed",
      checks: [
        "multi-emoji",
        "counts + own",
        "WS edit/delete",
        "read-only removal",
        "DM privacy",
        "reload",
        "keyboard + Escape focus",
        "320px picker",
        "who reacted on a phone's width",
        "remote wrapping chips preserve the visible history anchor",
      ],
      physicalDevice: false,
    });
    await Promise.all(contexts.map((context) => context.close()));
    console.log(`${engine.name()}: reaction acceptance passed`);
  } finally {
    await browser.close();
  }
}
await writeFile(`${output}/report.json`, JSON.stringify(results, null, 2));
