// Editing a message down to nothing and deleting it (GEL-108), also with
// the keyboard alone (GEL-104), in the real message pane with the real
// question.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));

import { useSession } from "../auth/store.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Attachment, Message } from "../messages/types.ts";
import { useConfirm } from "./confirm.ts";
import { ConfirmHost } from "./ConfirmHost.tsx";
import { hasOpenEdits, resetEditDrafts } from "./editDrafts.ts";
import { MessagePane } from "./MessagePane.tsx";
import "./chat.css";

const BEA = "0197f1c2-3a4b-7c5d-8e6f-0123456789ab";
/** Not a text file: the preview of one loads after the message is drawn and
 * moves it away from the pointer (GEL-681). */
const file = (id: string, filename: string): Attachment => ({
  id,
  filename,
  content_type: "application/pdf",
  size: 2048,
});

/** The answer to "mark as read", 600 ms after the pane opened. Any other one
 * puts a notice over the chat, which moves the message away from the pointer
 * and hides its buttons (GEL-681). */
const read: ReadState = {
  channel_id: "c1",
  server_id: "s1",
  read_message_id: "m1",
  read_at: "2025-11-27T08:00:00Z",
  read_order: 1,
  membership_at: "2025-11-01T00:00:00Z",
  latest_order: 1,
  unread_count: 0,
  mention_count: 0,
  suppress_everyone: false,
  content_hidden: false,
};

let history: Message[] = [];
let requests: { method: string; path: string; body: unknown }[] = [];

const mine = (content: string, attachments: Attachment[] = []): Message => ({
  id: "m1",
  channel_id: "c1",
  author: { id: "u1", name: "Ada", avatar_url: null },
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

beforeEach(() => {
  requests = [];
  resetEditDrafts();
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
    vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
      const path = new URL(String(input), location.href).pathname;
      const method = init?.method ?? "GET";
      const body = init?.body ? (JSON.parse(String(init.body)) as unknown) : {};
      const json = (value: unknown) =>
        Promise.resolve(
          new Response(JSON.stringify(value), {
            headers: { "Content-Type": "application/json" },
          }),
        );
      if (path === "/api/messages/m1") {
        requests.push({ method, path, body });
        if (method === "DELETE") {
          history = history.filter(({ id }) => id !== "m1");
          return Promise.resolve(new Response(null, { status: 204 }));
        }
        const edit = body as {
          content: string;
          remove_attachment_ids?: string[];
        };
        history = history.map((message) => ({
          ...message,
          content: edit.content,
          edited_at: "2026-11-27T09:00:00.000Z",
          revision: 2,
          attachments: message.attachments.filter(
            ({ id }) => !edit.remove_attachment_ids?.includes(id),
          ),
        }));
        return json(history[0]);
      }
      if (path === "/api/channels/c1/read") return json(read);
      return json(
        path === "/api/channels/c1/messages"
          ? { messages: history, has_more: false }
          : [],
      );
    }),
  );
});

afterEach(() => {
  history = [];
  resetEditDrafts();
  useConfirm.setState({ pending: null });
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

async function renderPane(...messages: Message[]) {
  history = messages;
  await render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>planung</h1>}
          channelId="c1"
          channelName="planung"
          path="/s/s1/c/c1"
          canSend
          canReact
          members={[{ id: BEA, name: "Bea" }]}
        />
      </div>
      <ConfirmHost />
    </QueryClientProvider>,
  );
}

const question = () =>
  page.getByRole("alertdialog", { name: "Nachricht löschen?" });
const editor = () =>
  page.getByRole("combobox", { name: "Nachricht bearbeiten" });

/** The message's buttons show while the pointer is over it. */
async function press(name: string) {
  await userEvent.hover(page.getByRole("article"));
  await userEvent.click(page.getByRole("button", { name }));
}

async function openEditor() {
  await press("Nachricht bearbeiten");
  await expect.element(editor()).toHaveFocus();
}

it("asks to delete a message saved without text, and goes back to the editor", async () => {
  await renderPane(mine("Kann weg"));
  await openEditor();
  await userEvent.fill(editor(), "");
  await userEvent.keyboard("{Enter}");

  await expect.element(question()).toBeVisible();
  await expect.element(question()).toMatchTextContent(/Kann weg/);
  await userEvent.click(question().getByRole("button", { name: "Abbrechen" }));
  await expect.element(question()).not.toBeInTheDocument();
  await expect.element(editor()).toHaveFocus();
  await expect.element(editor()).toHaveValue("");
  expect(requests).toEqual([]);

  await userEvent.click(page.getByRole("button", { name: "Speichern" }));
  await userEvent.click(question().getByRole("button", { name: "Löschen" }));
  await expect.element(editor()).not.toBeInTheDocument();
  await vi.waitFor(() =>
    expect(requests).toEqual([
      { method: "DELETE", path: "/api/messages/m1", body: {} },
    ]),
  );
  expect(hasOpenEdits()).toBe(false);
});

it("shows which message goes: author, time, first lines and files", async () => {
  await renderPane(
    mine(`**Eins** für <@${BEA}>\n\nzwei ||geheim||\ndrei\nvier`, [
      file("a1", "plan.pdf"),
      file("a2", "liste.pdf"),
    ]),
  );
  await press("Weitere Aktionen");
  await userEvent.click(page.getByRole("menuitem", { name: "Löschen" }));

  const shown = question();
  await expect.element(shown).toMatchTextContent(/Ada/);
  await expect
    .element(shown.getByRole("time"))
    .toMatchTextContent(/27\.11\.2025/);
  // Three lines, the third cut off from the fourth.
  const text = shown.getByText(/^Eins für @Bea/);
  await expect.element(text).toBeVisible();
  expect((text.element() as HTMLElement).innerText).toBe(
    "Eins für @Bea\nzwei ▒▒▒\ndrei…",
  );
  await expect.element(shown).toMatchTextContent(/2 Anhänge/);
  await expect
    .element(shown)
    .toMatchTextContent(/Das lässt sich nicht rückgängig machen\./);
  await expect
    .element(shown)
    .toMatchTextContent(
      /Halte Umschalt gedrückt, um diese Frage zu überspringen\./,
    );
  // A screen reader hears it with the question.
  await expect
    .element(shown)
    .toHaveAccessibleDescription(expect.stringContaining("Eins für @Bea"));
});

it("takes one attachment off on save, and puts it back before", async () => {
  await renderPane(
    mine("Pläne", [file("a1", "falsch.pdf"), file("a2", "richtig.pdf")]),
  );
  await openEditor();
  const files = page.getByRole("list", { name: "Anhänge" });
  await userEvent.click(
    files.getByRole("button", { name: "richtig.pdf entfernen" }),
  );
  await userEvent.click(
    files.getByRole("button", { name: "richtig.pdf behalten" }),
  );
  await userEvent.click(
    files.getByRole("button", { name: "falsch.pdf entfernen" }),
  );
  await expect
    .element(files.getByText("Wird beim Speichern entfernt"))
    .toBeVisible();
  expect(files.getByText("falsch.pdf").element().tagName).toBe("S");
  expect(requests).toEqual([]);

  await userEvent.click(page.getByRole("button", { name: "Speichern" }));
  await vi.waitFor(() =>
    expect(requests).toEqual([
      {
        method: "PATCH",
        path: "/api/messages/m1",
        body: { content: "Pläne", remove_attachment_ids: ["a1"] },
      },
    ]),
  );
  await expect.element(page.getByText("falsch.pdf")).not.toBeInTheDocument();
  await expect.element(page.getByText("richtig.pdf")).toBeVisible();
});

it("marks a file as a spoiler, and one no more (GEL-112)", async () => {
  await renderPane(
    mine("Pläne", [
      file("a1", "ende.pdf"),
      { ...file("a2", "alt.pdf"), spoiler: true },
      file("a3", "offen.pdf"),
    ]),
  );
  await openEditor();
  const mark = (name: string) =>
    page.getByRole("checkbox", { name: `Als Spoiler markieren: ${name}` });
  await expect.element(mark("alt.pdf")).toBeChecked();
  await mark("ende.pdf").click();
  await mark("alt.pdf").click();
  // Back to what it was: nothing to save about it.
  await mark("offen.pdf").click();
  await mark("offen.pdf").click();
  await userEvent.click(page.getByRole("button", { name: "Speichern" }));
  await vi.waitFor(() =>
    expect(requests).toEqual([
      {
        method: "PATCH",
        path: "/api/messages/m1",
        body: {
          content: "Pläne",
          attachment_spoilers: { a1: true, a2: false },
        },
      },
    ]),
  );
});

it("forgets the removal with „Abbrechen“", async () => {
  await renderPane(mine("Pläne", [file("a1", "falsch.pdf")]));
  await openEditor();
  await userEvent.click(
    page.getByRole("button", { name: "falsch.pdf entfernen" }),
  );
  await userEvent.click(page.getByRole("button", { name: "Abbrechen" }));
  await openEditor();
  await expect
    .element(page.getByRole("button", { name: "falsch.pdf entfernen" }))
    .toBeVisible();
});

it("asks to delete once the last attachment and the text are gone", async () => {
  await renderPane(mine("", [file("a1", "falsch.pdf")]));
  await openEditor();
  await userEvent.click(
    page.getByRole("button", { name: "falsch.pdf entfernen" }),
  );
  await userEvent.click(page.getByRole("button", { name: "Speichern" }));
  await expect.element(question()).toMatchTextContent(/1 Anhang/);
  expect(requests).toEqual([]);
});

it("replies to a message and deletes one without the mouse (GEL-104)", async () => {
  const bea: Message = {
    ...mine("Kommst du?"),
    id: "m0",
    author: { id: BEA, name: "Bea", avatar_url: null },
    created_at: "2025-11-27T07:00:00.000Z",
    created_order: 0,
  };
  await renderPane(bea, mine("Kann weg"));
  const composer = page.getByRole("combobox", { name: /#planung/ });
  const row = (text: string) =>
    page.getByRole("article").filter({ hasText: text });
  await expect.element(row("Kann weg")).toBeVisible();
  (composer.element() as HTMLElement).focus();

  // Up from the composer to the messages, with its end on the newest.
  while (!document.activeElement?.closest('[role="log"]'))
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
  await expect.element(row("Kann weg")).toHaveFocus();
  await userEvent.keyboard("{ArrowUp}");
  await expect.element(row("Kommst du?")).toHaveFocus();
  await userEvent.keyboard("r");
  await expect.element(composer).toHaveFocus();
  await expect
    .element(page.getByRole("button", { name: "Antworten abbrechen" }))
    .toBeVisible();
  await expect.element(composer).toHaveValue("");

  // Back on Bea's message: not mine to delete. Esc goes to the composer.
  while (!document.activeElement?.closest('[role="log"]'))
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
  await expect.element(row("Kommst du?")).toHaveFocus();
  await userEvent.keyboard("{Delete}");
  await expect.element(question()).not.toBeInTheDocument();
  await userEvent.keyboard("{Escape}");
  await expect.element(composer).toHaveFocus();

  while (!document.activeElement?.closest('[role="log"]'))
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
  await userEvent.keyboard("{ArrowDown}{Delete}");
  await expect.element(question()).toMatchTextContent(/Kann weg/);
  await userEvent.keyboard("{Escape}");
  await expect.element(row("Kann weg")).toHaveFocus();
  expect(requests).toEqual([]);
  await userEvent.keyboard("{Delete}");
  // The question opens on "Abbrechen".
  await userEvent.keyboard("{Tab}");
  await expect
    .element(question().getByRole("button", { name: "Löschen" }))
    .toHaveFocus();
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(requests).toEqual([
      { method: "DELETE", path: "/api/messages/m1", body: {} },
    ]),
  );
  await expect.element(row("Kann weg")).not.toBeInTheDocument();
  await expect.element(row("Kommst du?")).toHaveFocus();
});
