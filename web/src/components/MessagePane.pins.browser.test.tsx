// Pinning a message and the pin list (GEL-116), in the real message pane
// against a server that keeps the pins.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set(["blocked"]),
}));

import { useSession } from "../auth/store.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Attachment, Message } from "../messages/types.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { useConfirm } from "./confirm.ts";
import { ConfirmHost } from "./ConfirmHost.tsx";
import { MessagePane } from "./MessagePane.tsx";
import { Toasts } from "./Toasts.tsx";
import { useToasts } from "./toasts.ts";
import "./chat.css";

const message = (
  id: string,
  author: string,
  content: string,
  attachments: Attachment[] = [],
): Message => ({
  id,
  channel_id: "c1",
  author: { id: author, name: author, avatar_url: null },
  content,
  created_at: "2025-11-27T08:00:00.000Z",
  edited_at: null,
  attachments,
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
  created_order: 1,
});
const rules = message("m1", "Bea", "Read **the rules** first");
const plan = message("m2", "Cem", "", [
  { id: "f1", filename: "plan.pdf", content_type: "text/plain", size: 2048 },
]);
const ending = message("m4", "Dora", "", [
  {
    id: "f2",
    filename: "ending.png",
    content_type: "image/png",
    size: 4096,
    spoiler: true,
  },
]);
const rude = message("m3", "blocked", "something rude");

/** Read to its end. Any other answer to "mark as read" puts a notice over the
 * chat 600 ms after it opened, which moves what a test is clicking. */
const read: ReadState = {
  channel_id: "c1",
  server_id: "s1",
  read_message_id: "m3",
  read_at: "2026-11-27T08:00:00Z",
  read_order: 1,
  membership_at: "2026-11-01T00:00:00Z",
  latest_order: 1,
  unread_count: 0,
  mention_count: 0,
  suppress_everyone: false,
  content_hidden: false,
};

/** The ids of the pinned messages, the newest pin first. */
let pinned: string[] = [];
let unseen = false;
let full = false;

function answer(method: string, path: string): Response {
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), {
      status,
      headers: { "Content-Type": "application/json" },
    });
  if (path === "/api/channels/c1/messages")
    return json({ messages: [rules, plan, rude], has_more: false });
  if (path === "/api/channels/c1/read") return json(read);
  if (path === "/api/channels/c1/pins")
    return json({
      pins: pinned.map((id) => ({
        message: [rules, plan, rude, ending].find((row) => row.id === id),
        pinned_at: "2026-12-19T08:00:00Z",
      })),
      unseen,
    });
  if (path === "/api/channels/c1/pins/seen") {
    unseen = false;
    return new Response(null, { status: 204 });
  }
  const id = /^\/api\/channels\/c1\/pins\/(.+)$/.exec(path)?.[1];
  if (!id) return json([]);
  if (full)
    return json({ error: "pins_full", message: "Full.", fields: {} }, 409);
  pinned = pinned.filter((row) => row !== id);
  if (method === "PUT") pinned.unshift(id);
  return new Response(null, { status: 204 });
}

beforeEach(() => {
  pinned = [];
  unseen = false;
  full = false;
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init?: RequestInit) =>
      Promise.resolve(
        answer(
          init?.method ?? "GET",
          new URL(String(input), location.href).pathname,
        ),
      ),
    ),
  );
});

afterEach(() => {
  useConfirm.setState({ pending: null });
  useToasts.setState({ toasts: [] });
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

function show({ canPin = true, dm = false } = {}) {
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>eins</h1>}
          channelId="c1"
          channelName="eins"
          path="/servers/s1/c1"
          canSend
          canReact
          canPin={canPin}
          peer={
            dm ? { id: "u2", name: "blocked", avatar_url: null } : undefined
          }
        />
      </div>
      <ConfirmHost />
      <Toasts />
    </QueryClientProvider>,
  );
}

const toggle = (name = "Angepinnte Nachrichten") =>
  page.getByRole("button", { name, exact: true });
const list = () => page.getByRole("region", { name: "Angepinnte Nachrichten" });
const entries = () =>
  list()
    .getByRole("article")
    .elements()
    .map((row) => row.querySelector("strong")!.textContent);
const item = (name: string) => page.getByRole("menuitem", { name });
/** Opens the menu of the message with this text. */
const menuOf = async (text: string) =>
  userEvent.click(page.getByRole("log").getByText(text), { button: "right" });

describe("pinned messages", () => {
  it("pins after asking which message, and unpins from the menu", async () => {
    await show();
    await menuOf("the rules");
    await item("Nachricht anpinnen").click();
    const question = page.getByRole("alertdialog", {
      name: "Nachricht anpinnen?",
    });
    await expect
      .element(question.getByText("Read the rules first"))
      .toBeVisible();
    await question.getByRole("button", { name: "Anpinnen" }).click();
    await vi.waitFor(() => expect(pinned).toEqual(["m1"]));

    await expect
      .poll(async () => {
        await menuOf("the rules");
        const offered = item("Nachricht abpinnen").query() !== null;
        if (!offered) await userEvent.keyboard("{Escape}");
        return offered;
      })
      .toBe(true);
    await item("Nachricht abpinnen").click();
    await vi.waitFor(() => expect(pinned).toEqual([]));
  });

  it("lists the pins with their files, jumps to one and unpins one", async () => {
    pinned = ["m2", "m1"];
    await show();
    await toggle().click();
    await expect.poll(entries).toEqual(["Cem", "Bea"]);
    await expect.element(list().getByText("plan.pdf")).toBeVisible();
    await expect
      .element(list().getByText("Read the rules first"))
      .toBeVisible();

    await list().getByRole("button", { name: "Abpinnen" }).first().click();
    await expect.poll(entries).toEqual(["Bea"]);
    await list().getByRole("button", { name: "Springen" }).click();
    await expect.element(list()).not.toBeInTheDocument();
    await expect
      .poll(
        () =>
          page
            .getByRole("log")
            .getByText("the rules")
            .element()
            .closest(".lr-message-highlight") !== null,
      )
      .toBe(true);
  });

  it("shows a dot until the list is opened, which Escape closes", async () => {
    pinned = ["m1"];
    unseen = true;
    await show();
    await toggle("Angepinnte Nachrichten, neu angepinnt").click();
    await expect.element(toggle()).toBeVisible();
    await vi.waitFor(() => expect(unseen).toBe(false));
    await userEvent.keyboard("{Escape}");
    await expect.element(list()).not.toBeInTheDocument();
    await expect.element(toggle()).toHaveFocus();
  });

  it("only lists the pins for who may not pin", async () => {
    pinned = ["m1"];
    await show({ canPin: false });
    await menuOf("the rules");
    await expect.element(item("Text kopieren")).toBeVisible();
    await expect.element(item("Nachricht abpinnen")).not.toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await toggle().click();
    await expect.poll(entries).toEqual(["Bea"]);
    await expect
      .element(list().getByRole("button", { name: "Abpinnen" }))
      .not.toBeInTheDocument();
  });

  it("folds what a blocked person wrote in a server, not in their DM", async () => {
    pinned = ["m3"];
    const screen = await show();
    await toggle().click();
    await expect
      .element(list().getByText("Blockierte Nachricht"))
      .toBeVisible();
    expect(entries()).toEqual([]);
    await list().getByRole("button", { name: "Anzeigen", exact: true }).click();
    await expect.poll(entries).toEqual(["blocked"]);
    await screen.unmount();
    await show({ dm: true });
    await toggle().click();
    await expect.poll(entries).toEqual(["blocked"]);
  });

  it("shows nothing of a spoiler file unless spoilers are always shown", async () => {
    pinned = ["m4"];
    const { spoilers } = useInterfacePreferences.getState();
    onTestFinished(() => useInterfacePreferences.setState({ spoilers }));
    await show();
    await toggle().click();
    await expect.element(list().getByText("Spoiler")).toBeVisible();
    expect(list().getByText("ending.png").query()).toBeNull();
    expect(list().element().querySelector("img")).toBeNull();
    useInterfacePreferences.setState({ spoilers: "always" });
    await expect.element(list().getByText("ending.png")).toBeVisible();
    expect(list().element().querySelector("img")).not.toBeNull();
  });

  it("says that the list is full", async () => {
    full = true;
    await show();
    await menuOf("the rules");
    await item("Nachricht anpinnen").click();
    await page.getByRole("button", { name: "Anpinnen", exact: true }).click();
    await expect
      .element(
        page.getByText(
          "Nachricht nicht angepinnt. Dieser Kanal hat schon 50 angepinnte Nachrichten. Pinne zuerst eine ab.",
        ),
      )
      .toBeVisible();
  });
});
