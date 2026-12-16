import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

type Request = { method: string; path: string; body: unknown };

const fixture = vi.hoisted(() => ({
  notify: vi.fn(),
  requests: [] as Request[],
  answer: null as unknown as (request: Request) => Response,
  sent: undefined as unknown,
}));
vi.mock("../components/toasts.ts", () => ({
  notify: fixture.notify,
  notifyError: vi.fn(),
}));
vi.mock("./queries.ts", () => ({
  useOfficialMessages: () => ({ data: fixture.sent, refetch: vi.fn() }),
}));

import "../components/ui/ui.css";
import {
  SendOfficialMessageDialog,
  SentOfficialMessagesDialog,
} from "./OfficialMessageDialogs.tsx";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

beforeEach(() => {
  fixture.requests = [];
  fixture.answer = () =>
    json(
      {
        id: "m1",
        content: "Hallo",
        created_at: "2026-12-16T10:00:00Z",
        sent_by: "op@example.test",
      },
      201,
    );
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const request = {
        method: init.method ?? "GET",
        path: new URL(String(input), location.origin).pathname,
        body: typeof init.body === "string" ? JSON.parse(init.body) : null,
      };
      fixture.requests.push(request);
      return fixture.answer(request);
    }),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

const tom = { id: "u1", name: "Tom" };

async function sendDialog() {
  const onClose = vi.fn();
  const onSent = vi.fn();
  await render(
    <SendOfficialMessageDialog
      account={tom}
      onClose={onClose}
      onSent={onSent}
    />,
  );
  const dialog = page.getByRole("dialog", {
    name: "Offizielle Nachricht an Tom",
  });
  return {
    dialog,
    text: dialog.getByLabelText("Nachricht", { exact: true }),
    submit: dialog.getByRole("button", { name: "Senden" }),
    onClose,
    onSent,
  };
}

// GEL-191: operators write to an account in the app, officially.
describe("sending an official message", () => {
  it("sends the Markdown text and says so", async () => {
    const { text, submit, onClose, onSent } = await sendDialog();
    await userEvent.fill(text, "  **Wartung** heute Abend\nab 22 Uhr  ");
    await userEvent.click(submit);
    await vi.waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(fixture.requests).toEqual([
      {
        method: "POST",
        path: "/api/operator/accounts/u1/messages",
        body: { content: "**Wartung** heute Abend\nab 22 Uhr" },
      },
    ]);
    expect(onSent).toHaveBeenCalledOnce();
    expect(fixture.notify).toHaveBeenCalledWith(
      "Die Nachricht an Tom ist gesendet.",
    );
  });

  it("counts the characters and refuses more than 2000", async () => {
    const { dialog, text, submit, onClose } = await sendDialog();
    await userEvent.fill(text, "ä".repeat(2000));
    await expect
      .element(dialog.getByText("2.000 / 2.000 Zeichen"))
      .toBeVisible();
    await userEvent.fill(text, "ä".repeat(2001));
    await userEvent.click(submit);
    await expect
      .element(text)
      .toHaveAccessibleDescription(/Höchstens 2\.000 Zeichen\./);
    expect(fixture.requests).toEqual([]);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("refuses an empty message", async () => {
    const { text, submit } = await sendDialog();
    await userEvent.fill(text, "   ");
    await userEvent.click(submit);
    await expect
      .element(text)
      .toHaveAccessibleDescription(/Eine Nachricht ist nötig\./);
    expect(fixture.requests).toEqual([]);
  });

  it("shows the API's refusal at the field", async () => {
    fixture.answer = () =>
      json(
        {
          error: "validation_failed",
          message: "",
          fields: { content: "invalid" },
        },
        422,
      );
    const { text, submit, onClose } = await sendDialog();
    await userEvent.fill(text, "Hallo");
    await userEvent.click(submit);
    await expect
      .element(text)
      .toHaveAccessibleDescription(/Nachricht: ungültige Angabe\./);
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe("the official messages sent", () => {
  it("lists them with their time and sender", async () => {
    fixture.sent = {
      messages: [
        {
          id: "m2",
          content: "Dein Server ist **gesperrt**.",
          created_at: "2026-12-16T10:00:00Z",
          sent_by: "system",
        },
        {
          id: "m1",
          content: "Hallo",
          created_at: "2026-12-15T10:00:00Z",
          sent_by: "op@example.test",
        },
      ],
    };
    await render(
      <SentOfficialMessagesDialog account={tom} onClose={vi.fn()} />,
    );
    const list = page.getByRole("list", { name: "Gesendete Nachrichten" });
    await expect.element(list).toBeVisible();
    const items = list.getByRole("listitem");
    expect(items.all()).toHaveLength(2);
    expect(items.first().element().textContent).toContain("von automatisch");
    // Markdown, as in messages.
    expect(items.first().getByText("gesperrt").element().tagName).toBe(
      "STRONG",
    );
    expect(items.last().element().textContent).toContain("von op@example.test");
  });
});
