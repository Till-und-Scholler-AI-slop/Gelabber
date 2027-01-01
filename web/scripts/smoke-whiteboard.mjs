// Two signed-in people on one server's whiteboard (GEL-284), in browsers of
// their own against a running local stack: what one draws is on the other's
// board within a second, with the cursor and its name; a reload shows the
// kept board; "Leeren" empties both. It makes accounts and a server, so never
// point it at production.
// Run in web/: npm run test:whiteboard-smoke
// GELABBER_SMOKE_URL names the stack: Compose (default http://127.0.0.1), or
// Vite in front of an API (http://127.0.0.1:5173).
/* global process, console, crypto, URL */
import assert from "node:assert/strict";
import { chromium } from "playwright";

const origin = new URL(process.env.GELABBER_SMOKE_URL ?? "http://127.0.0.1");
assert.ok(
  ["127.0.0.1", "localhost", "[::1]"].includes(origin.hostname),
  "only a local stack",
);
const nonce = crypto.randomUUID().slice(0, 8);
const LIVE_MS = 1_000;

const browser = await chromium.launch();

async function participant(name) {
  const context = await browser.newContext({ locale: "de-DE" });
  let csrf;
  const call = async (method, path, data) => {
    const response = await context.request.fetch(
      new URL(`/api${path}`, origin).href,
      { method, data, headers: csrf ? { "x-csrf-token": csrf } : {} },
    );
    const text = await response.text();
    assert.ok(response.ok(), `${method} ${path}: ${response.status()} ${text}`);
    const answer = text ? JSON.parse(text) : null;
    csrf = answer?.csrf_token ?? csrf;
    return answer;
  };
  await call("GET", "/auth/session");
  await call("POST", "/auth/register", {
    email: `whiteboard-${name.toLowerCase()}-${nonce}@example.test`,
    password: `Smoke-${nonce}-password`,
    name,
    username: `${name.toLowerCase()}.${nonce}`,
  });
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  return { call, page };
}

/** The board's own words for how much is on it. */
const holds = (page, elements, timeout) =>
  page
    .getByRole("img", { name: `Whiteboard, ${elements}`, exact: true })
    .waitFor({ timeout });

async function drag(page, tool, from, to) {
  await page.getByRole("button", { name: tool, exact: true }).click();
  const box = await page
    .getByRole("img", { name: /^Whiteboard, / })
    .boundingBox();
  await page.mouse.move(box.x + from[0], box.y + from[1]);
  await page.mouse.down();
  await page.mouse.move(box.x + to[0], box.y + to[1], { steps: 12 });
  await page.mouse.up();
}

try {
  const [ada, ben] = await Promise.all(["Ada", "Ben"].map(participant));
  const server = await ada.call("POST", "/servers", {
    name: "Zeichenrunde",
  });
  const invite = await ada.call("POST", `/servers/${server.id}/invites`, {});
  await ben.call("POST", `/invites/${invite.code}/join`);

  for (const { page } of [ada, ben]) {
    await page.goto(new URL(`/s/${server.id}`, origin).href);
    await page.getByRole("link", { name: "Whiteboard", exact: true }).click();
    await holds(page, "0 Elemente");
  }

  await drag(ada.page, "Stift", [200, 150], [360, 220]);
  await holds(ben.page, "1 Element", LIVE_MS);
  await ben.page
    .getByRole("list", { name: "Zeiger der anderen" })
    .getByText("Ada", { exact: true })
    .waitFor({ timeout: LIVE_MS });
  console.log("a stroke and its cursor arrive");

  await ben.page
    .getByRole("button", { name: "Notiz", exact: true })
    .press("Enter");
  await ben.page
    .getByRole("textbox", { name: "Text der Notiz" })
    .fill("Snacks holen");
  await ben.page.keyboard.press("Escape");
  const note = ada.page.getByRole("note", {
    name: "Notiz von Ben: Snacks holen",
  });
  await note.waitFor({ state: "attached", timeout: LIVE_MS });
  console.log("a note arrives");

  await ada.page.reload();
  await holds(ada.page, "2 Elemente");
  await note.waitFor({ state: "attached" });
  console.log("the board is kept");

  await ada.page
    .getByRole("button", { name: "Weitere Aktionen", exact: true })
    .click();
  await ada.page.getByRole("menuitem", { name: "Leeren", exact: true }).click();
  await ada.page
    .getByRole("alertdialog")
    .getByRole("button", { name: "Leeren", exact: true })
    .click();
  await holds(ada.page, "0 Elemente");
  await holds(ben.page, "0 Elemente", LIVE_MS);
  console.log("clearing empties both");
} finally {
  await browser.close();
}
