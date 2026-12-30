// GEL-225 in the real message pane: Shift+Esc says what it marked read
// and offers "Rückgängig"; "Als ungelesen markieren" moves "Neu" to the
// message it was chosen on.
import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { serverKeys } from "../servers/queries.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Message } from "../messages/types.ts";
import { clearToasts, useToasts } from "./toasts.ts";
import "./chat.css";
import { fakeServer } from "../servers/fixtures.testing.ts";
import { signIn } from "../auth/session.testing.ts";
import { renderMessagePane } from "./messagePane.testing.tsx";

const message = (order: number, content: string): Message => ({
  id: `m${order}`,
  channel_id: "c1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content,
  created_at: `2026-11-27T08:0${order}:00.000Z`,
  created_order: order,
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
});
const history = [
  message(1, "Erste"),
  message(2, "Zweite"),
  message(3, "Dritte"),
];
const read = (order: number): ReadState => ({
  suppress_everyone: false,
  content_hidden: false,
  channel_id: "c1",
  server_id: "s1",
  read_message_id: `m${order}`,
  read_at: "2026-11-27T09:00:00.000Z",
  read_order: order,
  membership_at: "2026-01-01T00:00:00.000Z",
  latest_order: 3,
  unread_count: 3 - order,
  mention_count: 0,
});

const spieleabend = fakeServer({
  id: "s1",
  name: "Spieleabend",
  owner_id: "u2",
  created_at: "2026-01-01T00:00:00.000Z",
  role: "member",
  permissions: [],
});

let unread: ReadState;
let refused: string | null;
let readStateHeld: Promise<void> | null;
const requests: { method: string; path: string; body: unknown }[] = [];

beforeEach(() => {
  signIn("u1", "Ada");
  // In the background: the pane marks nothing read by itself.
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  requests.length = 0;
  refused = null;
  readStateHeld = null;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      const body: unknown = init.body ? JSON.parse(String(init.body)) : null;
      requests.push({ method: init.method ?? "GET", path, body });
      const answers: Record<string, unknown> = {
        "/api/channels/c1/messages": { messages: history, has_more: false },
        "/api/messages/unread": [unread],
        "/api/servers/s1/read": [read(3)],
        "/api/channels/c1/unread": read(1),
        "/api/messages/read-restore": [read(1)],
      };
      if (path === "/api/messages/unread") await readStateHeld;
      return Response.json(answers[path] ?? [], {
        status: path === refused ? 500 : 200,
      });
    }),
  );
});

afterEach(() => {
  clearToasts();
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function renderPane() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(serverKeys.list("u1", scopeGeneration()), [spieleabend]);
  const screen = await renderMessagePane(
    {
      notify: {
        scope: "channel",
        id: "c1",
        name: "#planung",
        serverId: "s1",
      },
    },
    { client },
  );
  await expect.element(page.getByText("Dritte")).toBeVisible();
  return screen;
}

const sent = (path: string) =>
  requests
    .filter((request) => request.method === "PUT" && request.path === path)
    .map((request) => request.body);
const notices = () =>
  useToasts
    .getState()
    .toasts.map((toast) => [toast.message, toast.action?.label]);

it("offers no way to the newest message while it shows and the read state is on its way", async () => {
  unread = read(3);
  let answer = () => {};
  readStateHeld = new Promise((resolve) => {
    answer = resolve;
  });
  await renderPane();
  await expect
    .poll(() => requests.map((request) => request.path))
    .toContain("/api/messages/unread");
  const toLatest = page.getByRole("button", {
    name: "Zu den neuesten Nachrichten",
  });
  await expect.element(toLatest).not.toBeInTheDocument();
  answer();
  await expect.element(toLatest).not.toBeInTheDocument();
});

it("marks the server read on Shift+Esc, and Rückgängig puts the position back", async () => {
  unread = read(1);
  await renderPane();
  await userEvent.click(page.getByRole("heading", { level: 1 }));
  await userEvent.keyboard("{Shift>}{Escape}{/Shift}");
  await expect
    .poll(notices)
    .toEqual([["Spieleabend als gelesen markiert", "Rückgängig"]]);
  expect(sent("/api/servers/s1/read")).toHaveLength(1);

  useToasts.getState().toasts[0]!.action!.onClick();
  await expect
    .poll(() => sent("/api/messages/read-restore"))
    .toEqual([{ positions: [{ channel_id: "c1", read_order: 1 }] }]);
});

it("says so when Shift+Esc could not mark the server read", async () => {
  unread = read(1);
  refused = "/api/servers/s1/read";
  await renderPane();
  await userEvent.click(page.getByRole("heading", { level: 1 }));
  await userEvent.keyboard("{Shift>}{Escape}{/Shift}");
  await expect
    .poll(notices)
    .toEqual([
      ["Nicht als gelesen markiert. Etwas ist schiefgelaufen.", undefined],
    ]);
});

it("puts „Neu“ above the message marked unread", async () => {
  unread = read(3);
  await renderPane();
  expect(document.querySelector("[data-unread-start]")).toBeNull();

  await userEvent.click(page.getByText("Zweite"), { button: "right" });
  const menu = page.getByRole("menu", { name: "Nachricht von Bea" });
  await userEvent.click(menu.getByRole("menuitem", { name: "Mehr" }));
  await userEvent.click(
    menu.getByRole("menuitem", { name: "Als ungelesen markieren" }),
  );
  expect(sent("/api/channels/c1/unread")).toEqual([{ message_id: "m2" }]);
  await expect
    .poll(
      () =>
        document
          .querySelector("[data-unread-start]")
          ?.closest("[data-index]")
          ?.querySelector(".lr-message-text")?.textContent,
    )
    .toBe("Zweite");
});
