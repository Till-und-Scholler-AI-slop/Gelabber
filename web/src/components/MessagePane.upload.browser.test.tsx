// "Abbrechen" on an uploading message (GEL-307): the real message pane, its
// composer and the send queue, against a server whose storage never answers.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../blocks/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../blocks/queries.ts")>()),
  useBlockedIds: () => new Set<string>(),
}));

import { useSession } from "../auth/store.ts";
import {
  resetPendingMessages,
  usePendingMessages,
} from "../messages/pending.ts";
import type { ReadState } from "../messages/readState.ts";
import { MessagePane } from "./MessagePane.tsx";
import "./chat.css";

const user = {
  id: "u1",
  email: "ada@example.com",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00.000Z",
  locale: "de" as const,
};
const question = {
  id: "m1",
  channel_id: "c1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: "Wer kommt mit?",
  created_at: "2026-11-27T08:00:00.000Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
};
/** The answer to "mark as read", 600 ms after the pane opened. Any other one
 * puts a notice over the chat, which moves the message away from the pointer
 * and hides its buttons (GEL-681). */
const read: ReadState = {
  channel_id: "c1",
  server_id: "s1",
  read_message_id: "m1",
  read_at: "2026-11-27T08:00:00Z",
  read_order: 1,
  membership_at: "2025-11-01T00:00:00Z",
  latest_order: 1,
  unread_count: 0,
  mention_count: 0,
  suppress_everyone: false,
  content_hidden: false,
};
let presigned: unknown[];
let posts: number;

beforeEach(() => {
  presigned = [];
  posts = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const { pathname } = new URL(String(input), location.href);
      let body: unknown = [];
      if (pathname === "/api/channels/c1/messages") {
        if (init.method === "POST") posts += 1;
        body = { messages: [question], has_more: false };
      }
      if (pathname.startsWith("/api/channels/c1/messages/"))
        body = {
          target_id: "m1",
          messages: [question],
          before: "",
          after: "",
        };
      if (pathname === "/api/channels/c1/read") body = read;
      if (pathname === "/api/channels/c1/attachments") {
        presigned.push(JSON.parse(String(init.body)));
        body = {
          id: `upload-${presigned.length}`,
          upload_url: "https://objects.test/put",
          headers: {},
        };
      }
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
  // The upload goes out and stays on its way.
  vi.spyOn(XMLHttpRequest.prototype, "send").mockImplementation(() => {});
  resetPendingMessages();
  // Not `login`: it would sign the test pages beside this one out.
  useSession.setState({ status: "authenticated", user });
});

afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  resetPendingMessages();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const field = () =>
  page.getByRole("combobox", { name: "Nachricht an #planung" });
const chips = () => page.getByRole("list", { name: "Anhänge" });
const cancel = () =>
  page.getByRole("button", { name: "Abbrechen", exact: true });
const attach = (...files: File[]) =>
  userEvent.upload(document.querySelector("input[type=file]")!, files);
const text = (name: string) => new File(["Text"], name, { type: "text/plain" });

async function openPane() {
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
          canSendFiles
          canReact
        />
      </div>
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Wer kommt mit?")).toBeVisible();
}

it("brings text, renamed files and reply back below a newer text", async () => {
  await openPane();
  await page.getByText("Wer kommt mit?").hover();
  await page.getByRole("button", { name: "Antworten", exact: true }).click();
  await attach(text("IMG_1.txt"));
  await page
    .getByRole("button", { name: "Anhang bearbeiten: IMG_1.txt" })
    .click();
  await page.getByRole("textbox", { name: "Dateiname" }).fill("plan.md");
  await userEvent.keyboard("{Enter}");
  await field().fill("Ich");
  await page.getByRole("button", { name: "Senden", exact: true }).click();
  await expect
    .poll(() => presigned)
    // The type stays the file's own.
    .toEqual([{ filename: "plan.md", content_type: "text/plain", size: 4 }]);
  await field().fill("Und danach?");

  await cancel().click();
  await expect.element(field()).toHaveValue("Und danach?\nIch");
  await expect.element(chips().getByText("plan.md")).toBeVisible();
  await expect.element(page.getByText(/^Antwort an Bea/)).toBeVisible();
  await expect.element(cancel()).not.toBeInTheDocument();
  expect(usePendingMessages.getState().attempts).toEqual({});
  expect(posts).toBe(0);
});

it("leaves the message as not sent where the composer has no room", async () => {
  await openPane();
  await attach(text("eins.txt"));
  await page.getByRole("button", { name: "Senden", exact: true }).click();
  await expect.element(cancel()).toBeVisible();
  await attach(...Array.from({ length: 10 }, (_, n) => text(`neu-${n}.txt`)));
  await expect.element(chips().getByRole("listitem")).toHaveLength(10);

  await cancel().click();
  await expect
    .element(
      page.getByText("Sende oder entferne zuerst, was hier angehängt ist."),
    )
    .toBeVisible();
  await expect.element(page.getByText("Nicht gesendet")).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Erneut senden" }))
    .toBeVisible();
  await expect.element(chips().getByRole("listitem")).toHaveLength(10);
  expect(posts).toBe(0);
});
