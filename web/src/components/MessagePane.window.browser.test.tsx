// GEL-1045: a conversation with more unread messages than the server counts
// opens at the first of them, read with one request, and reads on both ways
// from there until it is the loaded history again. The real message pane
// against a server of 500 messages.
import { onlineManager, QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));

import { scopeGeneration } from "../auth/scope.ts";
import { signIn } from "../auth/session.testing.ts";
import { saveDraft } from "../messages/drafts.ts";
import { requestMessageJump } from "../messages/messageJump.ts";
import {
  applyMessageCreated,
  applyMessageDeleted,
  applyMessageEdited,
} from "../messages/queries.ts";
import { usePendingMessages } from "../messages/pending.ts";
import type { Message } from "../messages/types.ts";
import "./chat.css";
import { renderMessagePane } from "./messagePane.testing.tsx";

// The utility classes the layout uses: tests run without Tailwind.
const layout = `
  .relative { position: relative; }
  .absolute { position: absolute; }
  .inset-0 { inset: 0; }
  .inset-x-0 { left: 0; right: 0; }
  .flex { display: flex; }
  .flex-col { flex-direction: column; }
  .flex-1 { flex: 1 1 0%; }
  .min-h-0 { min-height: 0; }
  .overflow-y-auto { overflow-y: auto; }
  .mt-auto { margin-top: auto; }
  .w-full { width: 100%; }
  .shrink-0 { flex-shrink: 0; }
  .invisible { visibility: hidden; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
`;

const COUNT = 500;
const message = (i: number, mine = false): Message => ({
  id: `m${i}`,
  channel_id: "c1",
  author: mine
    ? { id: "u1", name: "Ada", avatar_url: null }
    : { id: `u${2 + (i % 3)}`, name: `Bea ${i % 3}`, avatar_url: null },
  content: `Nachricht ${i}.${" Text".repeat((i * 7) % 60)}`,
  created_at: new Date(Date.UTC(2026, 10, 1, 8, i)).toISOString(),
  created_order: i,
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
});
/** The server's messages, oldest first. */
let all: Message[];
/** The last message read, or none since joining as message `joined`. */
let read: number | null;
let joined: number;
/** Reads of the conversation, in order. */
let reads: string[];
let marked: unknown[];
let fail: (url: URL) => boolean;
let hold: (url: URL) => Promise<void> | undefined;

const cursor = (m: Message) => `${m.created_at}|${m.id}`;
const place = (value: string) => {
  const split = value.lastIndexOf("|");
  return { at: Date.parse(value.slice(0, split)), id: value.slice(split + 1) };
};
const order = (id: string) =>
  id.startsWith("m") ? Number(id.slice(1)) : id.startsWith("f") ? 1e9 : -1;
const compare = (m: Message, c: { at: number; id: string }) =>
  Date.parse(m.created_at) - c.at || order(m.id) - order(c.id);

function answer(url: URL): Response {
  const at = url.pathname.match(
    /^\/api\/channels\/c1\/messages\/(\w+)\/context/,
  );
  if (at) {
    const index = all.findIndex((m) => m.id === at[1]);
    if (index < 0)
      return Response.json(
        { error: "not_found", message: "" },
        { status: 404 },
      );
    const rows = all.slice(Math.max(0, index - 30), index + 31);
    return Response.json({
      target_id: at[1],
      messages: rows,
      before: cursor(rows[0]!),
      after: cursor(rows.at(-1)!),
    });
  }
  if (url.pathname === "/api/messages/unread") {
    const from = read ?? joined - 1;
    return Response.json([
      {
        suppress_everyone: false,
        content_hidden: false,
        channel_id: "c1",
        server_id: "s1",
        read_message_id: read === null ? null : `m${read}`,
        read_at: read === null ? null : message(read).created_at,
        read_order: read,
        membership_at: message(joined).created_at,
        latest_order: all.at(-1)!.created_order,
        unread_count: Math.min(
          100,
          all.filter((m) => m.created_order! > from && m.author.id !== "u1")
            .length,
        ),
        mention_count: 0,
      },
    ]);
  }
  if (url.pathname !== "/api/channels/c1/messages") return Response.json([]);
  const limit = Number(url.searchParams.get("limit"));
  const before = url.searchParams.get("before"),
    after = url.searchParams.get("after");
  if (after) {
    const rows = all.filter((m) => compare(m, place(after)) > 0);
    return Response.json({
      messages: rows.slice(0, limit),
      has_more: rows.length > limit,
    });
  }
  const rows = before ? all.filter((m) => compare(m, place(before)) < 0) : all;
  return Response.json({
    messages: rows.slice(-limit),
    has_more: rows.length > limit,
  });
}

beforeEach(() => {
  all = Array.from({ length: COUNT }, (_, i) => message(i));
  read = 199;
  joined = 0;
  reads = [];
  marked = [];
  fail = () => false;
  hold = () => undefined;
  signIn("u1", "Ada");
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const url = new URL(String(input), location.href);
      if (url.pathname.startsWith("/api/channels/c1/messages"))
        reads.push(`${url.pathname.slice(25)}${url.search}`);
      if (url.pathname === "/api/channels/c1/read") marked.push(init.body);
      await hold(url);
      if (fail(url))
        return Response.json(
          { error: "internal", message: "" },
          { status: 500 },
        );
      return answer(url);
    }),
  );
});
afterEach(() => {
  onlineManager.setOnline(true);
  saveDraft("u1", "c1", { text: "", files: [] });
  usePendingMessages.setState(usePendingMessages.getInitialState(), true);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const open = async (client = newClient()) => ({
  client,
  screen: await renderMessagePane(
    {},
    { client, beside: <style>{layout}</style> },
  ),
});
const newClient = () =>
  new QueryClient({ defaultOptions: { queries: { retry: false } } });
const list = () => document.querySelector<HTMLElement>('[role="log"]')!;
const line = () => list().querySelector<HTMLElement>("[data-unread-start]");
/** The numbers of the messages in view, top to bottom. */
const inView = () => {
  const box = list().getBoundingClientRect();
  return [...list().querySelectorAll<HTMLElement>("[data-index]")]
    .map((row) => ({ row, at: row.getBoundingClientRect() }))
    .filter(({ at }) => at.bottom > box.top + 1 && at.top < box.bottom - 1)
    .sort((a, b) => a.at.top - b.at.top)
    .map(({ row }) => Number(row.textContent.match(/Nachricht (\d+)/)?.[1]));
};
/** How far below the list's top message `i` stands. */
const topOf = (i: number) => {
  const row = [...list().querySelectorAll<HTMLElement>("[data-index]")].find(
    (row) => row.textContent.includes(`Nachricht ${i}.`),
  );
  return row
    ? Math.round(
        row.getBoundingClientRect().top - list().getBoundingClientRect().top,
      )
    : null;
};
const opened = async (first: number) => {
  await expect.poll(line).not.toBeNull();
  await expect
    .poll(() => line()!.parentElement!.textContent)
    .toContain(`Nachricht ${first}.`);
  expect(inView()).toContain(first);
};
const latest = () =>
  page.getByRole("button", { name: /Zu den neuesten|neue Nachricht/ });
const signed = () => ["u1", scopeGeneration(), "c1"] as const;
const paused = () => new Promise((done) => setTimeout(done, 100));
/** One turn of the wheel at a time until `done`, checking each frame. */
async function scroll(by: number, done: () => boolean, check = () => {}) {
  for (let turns = 0; turns < 400 && !done(); turns++) {
    list().dispatchEvent(
      new WheelEvent("wheel", { deltaY: by, bubbles: true }),
    );
    list().scrollTop += by;
    await new Promise((frame) => requestAnimationFrame(frame));
    await new Promise((frame) => requestAnimationFrame(frame));
    check();
  }
  expect(done()).toBe(true);
}
const atEnd = () =>
  list().scrollTop + list().clientHeight >= list().scrollHeight - 1;
/** The rows on screen follow each other without a hole. */
const noHole = () => {
  const rows = inView();
  for (let i = 1; i < rows.length; i++)
    if (rows[i] !== rows[i - 1]! + 1) throw new Error(`hole: ${rows}`);
};

it("opens at the first unread message with one request around it", async () => {
  await open();
  await opened(200);
  await paused();
  expect(reads.filter((url) => url.includes("context"))).toEqual([
    "/m199/context",
  ]);
  expect(reads.filter((url) => url.includes("before="))).toEqual([]);
  expect(topOf(200)).toBeGreaterThan(100);
  expect(topOf(200)).toBeLessThan(320);
  await expect.element(latest()).toBeVisible();
  await expect.element(page.getByText(/99\+ neue Nachrichten/)).toBeVisible();
});

it("keeps the messages on screen until the first unread one is there", async () => {
  const state = Promise.withResolvers<void>();
  const around = Promise.withResolvers<void>();
  hold = (url) =>
    url.pathname.endsWith("/unread")
      ? state.promise
      : url.pathname.endsWith("/context")
        ? around.promise
        : undefined;
  await open();
  await expect.poll(() => inView().at(-1)).toBe(COUNT - 1);
  state.resolve();
  await expect
    .poll(() => reads.some((url) => url.includes("context")))
    .toBe(true);
  await paused();
  expect(inView().at(-1)).toBe(COUNT - 1);
  around.resolve();
  await opened(200);
  expect(marked).toEqual([]);
});

it("leaves a reader alone who scrolls before the first unread one is there", async () => {
  const state = Promise.withResolvers<void>();
  const around = Promise.withResolvers<void>();
  hold = (url) =>
    url.pathname.endsWith("/unread")
      ? state.promise
      : url.pathname.endsWith("/context")
        ? around.promise
        : undefined;
  await open();
  await expect.poll(() => inView().at(-1)).toBe(COUNT - 1);
  state.resolve();
  await expect
    .poll(() => reads.some((url) => url.includes("context")))
    .toBe(true);
  await scroll(-300, () => inView().at(-1)! < COUNT - 5);
  await paused();
  const [first] = inView();
  around.resolve();
  await new Promise((done) => setTimeout(done, 300));
  expect(inView()[0]).toBe(first);
});

it("opens at the same place on each visit, also after reading on", async () => {
  const client = newClient();
  const first = await open(client);
  await opened(200);
  await paused();
  const before = topOf(200);
  await scroll(400, () => inView()[0]! > 300);
  await first.screen.unmount();
  const second = await open(client);
  await opened(200);
  await expect.poll(() => topOf(200)).toBe(before);
  await second.screen.unmount();
  await open();
  await opened(200);
  await expect.poll(() => topOf(200)).toBe(before);
  expect(marked).toEqual([]);
});

it("reads down to the newest message without a hole, and only then marks it read", async () => {
  await open();
  await opened(200);
  await scroll(600, () => inView().at(-1)! >= 350, noHole);
  await paused();
  expect(marked).toEqual([]);
  await scroll(600, () => inView().at(-1) === COUNT - 1 && atEnd(), noHole);
  await expect.element(latest()).not.toBeInTheDocument();
  await expect
    .poll(() => marked, { timeout: 3000 })
    .toEqual([JSON.stringify({ message_id: `m${COUNT - 1}` })]);
});

it("reads up to older messages without a hole", async () => {
  await open();
  await opened(200);
  await scroll(-600, () => inView()[0] === 0, noHole);
});

it("goes to the newest message with the button, and marks it read", async () => {
  await open();
  await opened(200);
  await latest().click();
  await expect.poll(() => inView().at(-1)).toBe(COUNT - 1);
  await expect.poll(() => marked, { timeout: 3000 }).toHaveLength(1);
});

it("keeps the reader's place while messages arrive, and counts them", async () => {
  const { client } = await open();
  await opened(200);
  await scroll(300, () => inView()[0]! >= 220);
  await paused();
  const [first] = inView();
  const before = topOf(first!);
  for (let i = COUNT; i < COUNT + 3; i++) {
    all.push(message(i));
    applyMessageCreated(client, ...signed(), message(i));
  }
  await expect.element(page.getByText("3 neue Nachrichten")).toBeVisible();
  expect(topOf(first!)).toBe(before);
  await scroll(600, () => inView().at(-1) === COUNT + 2, noHole);
});

it("stands at the end of what is loaded without taking it for the newest", async () => {
  fail = (url) => url.searchParams.has("after");
  await open();
  await opened(200);
  await scroll(600, () => inView().at(-1) === 229);
  await expect
    .element(page.getByText("Neuere Nachrichten nicht geladen."))
    .toBeVisible();
  await new Promise((done) => setTimeout(done, 800));
  expect(marked).toEqual([]);
  await expect.element(latest()).toBeVisible();
  fail = () => false;
  await page.getByRole("button", { name: "Erneut laden" }).click();
  await scroll(300, () => inView().at(-1)! > 240, noHole);
});

it("shows edits and deletions in the middle", async () => {
  const { client } = await open();
  await opened(200);
  applyMessageEdited(client, ...signed(), {
    ...message(201),
    content: "Geändert.",
    edited_at: "2026-12-01T00:00:00.000Z",
    revision: 2,
  });
  await expect.element(page.getByText("Geändert.")).toBeVisible();
  applyMessageDeleted(client, ...signed(), "m201", 3);
  await expect.element(page.getByText("Geändert.")).not.toBeInTheDocument();
  expect(inView()).toContain(202);
});

it("opens after the last message read when that was deleted", async () => {
  all = all.filter((m) => m.id !== "m199");
  await open();
  await opened(200);
  expect(inView()).toContain(198);
});

it("opens at the first message since joining when none was read", async () => {
  read = null;
  joined = 300;
  await open();
  await opened(300);
  expect(inView()).toContain(299);
});

it("opens a never read conversation at its start", async () => {
  read = null;
  await open();
  await opened(0);
  await expect.element(latest()).toBeVisible();
});

it("goes to the newest message as an own one is sent", async () => {
  await open();
  await opened(200);
  await userEvent.fill(page.getByRole("combobox"), "Hallo");
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => list().textContent).toContain("Hallo");
  await expect.poll(() => list().textContent).toContain("Nachricht 499.");
});

it("reads as today below the server's count", async () => {
  read = COUNT - 80;
  await open();
  await opened(COUNT - 79);
  expect(reads.some((url) => url.includes("context"))).toBe(false);
});

it("opens as today when the first unread message cannot be read", async () => {
  fail = (url) => url.pathname.endsWith("/context");
  await open();
  await opened(200);
  expect(reads.filter((url) => url.includes("before=")).length).toBe(6);
});

it("comes back to the reader's place from a linked message", async () => {
  await open();
  await opened(200);
  await paused();
  const before = topOf(200);
  requestMessageJump({ channelId: "c1", messageId: "m400" });
  await expect.element(page.getByLabelText("Nachrichtenkontext")).toBeVisible();
  await page.getByRole("button", { name: /vorherigen Stelle/ }).click();
  await expect
    .element(page.getByLabelText("Nachrichtenkontext"))
    .not.toBeInTheDocument();
  await expect.poll(() => topOf(200)).toBe(before);
});

it("goes back up to the first unread message with the bar and the keyboard", async () => {
  await open();
  await opened(200);
  await scroll(600, () => inView()[0]! > 300);
  await page.getByRole("button", { name: "Springen" }).click();
  await expect.poll(inView).toContain(200);
  await scroll(600, () => inView()[0]! > 300);
  await userEvent.keyboard("{Shift>}{PageUp}{/Shift}");
  await expect.poll(inView).toContain(200);
});

it("reads the place again after a lost connection and stays there", async () => {
  const { client } = await open();
  await opened(200);
  await scroll(300, () => inView()[0]! >= 240);
  await paused();
  const [, second] = inView();
  const before = topOf(second!);
  all = all.filter((m) => m.id !== "m205" && m.id !== `m${second! + 1}`);
  for (let i = COUNT; i < COUNT + 130; i++) all.push(message(i));
  await client.invalidateQueries();
  await expect.poll(inView).not.toContain(second! + 1);
  await expect.poll(() => topOf(second!)).toBe(before);
  await scroll(600, () => inView().at(-1) === COUNT + 129);
});

it("reads one stretch on the next visit after a reconnect far from it", async () => {
  const client = newClient();
  const { screen } = await open(client);
  await opened(200);
  await scroll(600, () => inView()[0]! > 300);
  await paused();
  await client.invalidateQueries();
  await paused();
  await screen.unmount();
  reads = [];
  await open(client);
  await opened(200);
  await paused();
  expect(reads.filter((url) => url !== "?limit=50")).toEqual(["/m199/context"]);
});

it("reads on without a hole after a whole page was deleted", async () => {
  const { client } = await open();
  await opened(200);
  await scroll(600, () => inView().at(-1)! >= 250);
  await paused();
  // The page after the 61 messages around the last one read.
  for (let i = 230; i < 280; i++) {
    all = all.filter((m) => m.id !== `m${i}`);
    applyMessageDeleted(client, ...signed(), `m${i}`, 3);
  }
  const seen = new Set<number>();
  await scroll(
    300,
    () => inView().at(-1) === COUNT - 1 && atEnd(),
    () => inView().forEach((i) => seen.add(i)),
  );
  const missing = all.filter((m) => m.created_order! >= 280);
  expect(missing.filter((m) => !seen.has(m.created_order!))).toEqual([]);
});

it("reads both sides at once when the last message read was deleted", async () => {
  all = all.filter((m) => m.id !== "m199");
  await open();
  await opened(200);
  await paused();
  expect(reads.filter((url) => url.includes("before="))).toHaveLength(1);
});

it("shows what changed while the first unread message was loading", async () => {
  const around = Promise.withResolvers<void>();
  hold = (url) =>
    url.pathname.endsWith("/context") ? around.promise : undefined;
  const { client } = await open();
  await expect
    .poll(() => reads.some((url) => url.includes("context")))
    .toBe(true);
  // The server read its answer before both.
  applyMessageEdited(client, ...signed(), {
    ...message(201),
    content: "Geändert.",
    edited_at: "2026-12-01T00:00:00.000Z",
    revision: 2,
  });
  applyMessageDeleted(client, ...signed(), "m202", 3);
  around.resolve();
  await opened(200);
  await expect.element(page.getByText("Geändert.")).toBeVisible();
  expect(inView()).not.toContain(202);
});

it("opens without a connection at the messages it has", async () => {
  const client = newClient();
  const around = Promise.withResolvers<void>();
  hold = (url) =>
    url.pathname.endsWith("/context") ? around.promise : undefined;
  const { screen } = await open(client);
  await expect
    .poll(() => reads.some((url) => url.includes("context")))
    .toBe(true);
  // Left before the first unread message came.
  await screen.unmount();
  await paused();
  onlineManager.setOnline(false);
  await open(client);
  await expect.poll(() => inView().at(-1)).toBe(COUNT - 1);
});

it("reads the stretch again on the next visit after a change in between", async () => {
  const client = newClient();
  const { screen } = await open(client);
  await opened(200);
  await paused();
  await screen.unmount();
  // Events were missed, then one came.
  all = all.filter((m) => m.id !== "m202");
  await client.invalidateQueries();
  applyMessageEdited(client, ...signed(), { ...message(201), revision: 2 });
  await open(client);
  await opened(200);
  await expect.poll(inView).not.toContain(202);
});

it("goes to a linked message that only the conversation's end has", async () => {
  await open();
  await opened(200);
  requestMessageJump({ channelId: "c1", messageId: "m480" });
  await expect.poll(inView).toContain(480);
});

it("goes back to the newest message from the first unread one", async () => {
  await open();
  await opened(200);
  await latest().click();
  await expect.poll(() => inView().at(-1)).toBe(COUNT - 1);
  requestMessageJump({ channelId: "c1", messageId: "m480" });
  const back = page.getByRole("button", { name: /vorherigen Stelle/ });
  await expect.element(back).toBeVisible();
  await userEvent.keyboard("{Shift>}{PageUp}{/Shift}");
  await opened(200);
  await back.click();
  await expect.poll(() => inView().at(-1)).toBe(COUNT - 1);
});
