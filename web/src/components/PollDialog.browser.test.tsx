// Making a poll (GEL-90): the composer's paperclip, "/poll" and the dialog.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const server = vi.hoisted(() => ({
  create: vi.fn<(body: { nonce: string }) => Promise<unknown>>(),
}));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: (_path: string, init?: { method?: string; body: { nonce: string } }) =>
    init?.method === "POST" ? server.create(init.body) : new Promise(() => {}),
}));
vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: { enabled: false } }),
}));

import { createRef } from "react";
import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { loadDraft } from "../messages/drafts.ts";
import { setReplyTarget } from "../messages/replyTarget.ts";
import { useServerPolls } from "../serverVersion.ts";
import { Composer } from "./Composer.tsx";
import type { ComposerHandle } from "./messagePaneContext.ts";
import "./chat.css";

let channel = "";
let next = 0;
const onSent = vi.fn();
/** What the system's file dialog would have opened for. */
const picker = vi.spyOn(HTMLInputElement.prototype, "click");

async function composer(props: { canSendFiles?: boolean; canPoll?: boolean }) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <Composer
        handle={createRef<ComposerHandle>()}
        channelId={channel}
        channelName="allgemein"
        canSend
        canSendFiles
        mention="#"
        author={{ id: "u1", name: "Ada", avatar_url: null }}
        attempts={[]}
        onSent={onSent}
        onShowAttempt={() => {}}
        {...props}
      />
    </QueryClientProvider>,
  );
}

const field = () =>
  page.getByRole("combobox", { name: "Nachricht an #allgemein" });
const paperclip = () => page.getByRole("button", { name: "Anhängen" });
const entries = () =>
  page
    .getByRole("menuitem")
    .elements()
    .map((entry) => entry.textContent);
const dialog = () => page.getByRole("dialog", { name: "Umfrage erstellen" });
const input = (name: string) => dialog().getByRole("textbox", { name });
const create = () => dialog().getByRole("button", { name: "Erstellen" });

beforeEach(() => {
  // A channel of its own per test: drafts outlive the component.
  channel = `c${++next}`;
  onSent.mockReset();
  server.create.mockReset();
  picker.mockReset();
  picker.mockImplementation(() => {});
  useServerPolls.setState(true, true);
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
});
afterEach(() => useServerPolls.setState(false, true));

describe("the paperclip", () => {
  it("opens a menu of file and poll, works by keyboard and gets the focus back", async () => {
    await composer({});
    await paperclip().click();
    expect(entries()).toEqual(["Datei", "Umfrage"]);
    await expect
      .element(page.getByRole("menuitem", { name: "Datei" }))
      .toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(entries()).toEqual([]);
    await expect.element(paperclip()).toHaveFocus();
    await userEvent.keyboard("{Enter}{Enter}");
    expect(picker).toHaveBeenCalledOnce();

    await paperclip().click();
    await userEvent.keyboard("{ArrowDown}{Enter}");
    await expect.element(input("Frage")).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect.element(paperclip()).toHaveFocus();
  });

  it("offers only the poll without the right to send files", async () => {
    await composer({ canSendFiles: false });
    await paperclip().click();
    expect(entries()).toEqual(["Umfrage"]);
  });

  it("opens the file dialog at once where no poll can be made", async () => {
    const request = await composer({ canPoll: false });
    const attach = page.getByRole("button", { name: "Datei anhängen" });
    await attach.click();
    expect(picker).toHaveBeenCalledOnce();
    expect(entries()).toEqual([]);
    await request.unmount();

    // A server before v0.23.
    useServerPolls.setState(false, true);
    const older = await composer({});
    await attach.click();
    expect(picker).toHaveBeenCalledTimes(2);
    await older.unmount();

    await composer({ canSendFiles: false });
    expect(attach.query()).toBeNull();
    expect(paperclip().query()).toBeNull();
  });
});

describe("the dialog", () => {
  it("takes the question of /poll, leaves file and reply in the composer and makes the poll", async () => {
    setReplyTarget(channel, {
      id: "m1",
      channel_id: channel,
      author: { id: "u2", name: "Bea", avatar_url: null },
      content: "Wer kommt mit?",
      created_at: "2026-11-27T18:00:00Z",
      edited_at: null,
      attachments: [],
      reactions: [],
      mentions: [],
      mention_everyone: false,
    });
    await composer({});
    const clipboardData = new DataTransfer();
    clipboardData.items.add(new File(["x"], "plan.txt"));
    await field().click();
    field()
      .element()
      .dispatchEvent(
        new ClipboardEvent("paste", { clipboardData, bubbles: true }),
      );
    await expect.element(page.getByText("plan.txt")).toBeVisible();
    await userEvent.keyboard("/poll Pizza oder *Pasta*?{Enter}");

    await expect.element(input("Frage")).toHaveValue("Pizza oder *Pasta*?");
    await expect.element(create()).toBeDisabled();
    // Enter walks the fields and makes nothing.
    await userEvent.keyboard("{Enter} Pizza {Enter}");
    await expect.element(input("Antwort 2")).toHaveFocus();
    await expect.element(create()).toBeDisabled();
    await userEvent.keyboard("Pasta{Enter}");
    await expect.element(create()).toBeEnabled();
    // A third one that stays empty is left out.
    await dialog().getByRole("button", { name: "Antwort hinzufügen" }).click();
    await expect.element(input("Antwort 3")).toHaveFocus();
    await dialog()
      .getByRole("switch", { name: "Mehrere Antworten erlauben" })
      .click();
    await dialog()
      .getByRole("combobox", { name: "Dauer" })
      .selectOptions("3 Tage");
    server.create.mockResolvedValue({
      id: "p1",
      revision: 1,
      channel_id: channel,
      author: { id: "u1", name: "Ada", avatar_url: null },
      content: "Pizza oder *Pasta*?",
      created_at: "2026-11-27T18:00:00Z",
      edited_at: null,
      attachments: [],
      reactions: [],
      mentions: [],
      mention_everyone: false,
    });
    await create().click();
    await vi.waitFor(() => expect(onSent).toHaveBeenCalledOnce());
    expect(server.create.mock.calls).toEqual([
      [
        {
          poll: {
            question: "Pizza oder *Pasta*?",
            answers: ["Pizza", "Pasta"],
            multiple: true,
            duration_hours: 72,
          },
          nonce: expect.any(String),
        },
      ],
    ]);
    expect(dialog().query()).toBeNull();
    await expect.element(field()).toHaveFocus();
    const draft = loadDraft("u1", channel);
    expect(draft.text).toBe("");
    expect(draft.files).toHaveLength(1);
    expect(draft.reply?.original.id).toBe("m1");
  });

  it("holds the limits: two to ten answers, and how long each text may be", async () => {
    await composer({});
    await field().click();
    await userEvent.keyboard("/poll{Enter}");
    await input("Frage").fill("a".repeat(251));
    await expect.element(dialog().getByText("49 Zeichen übrig")).toBeVisible();
    await input("Antwort 1").fill("Ja");
    await input("Antwort 2").fill("ä".repeat(55));
    await expect.element(create()).toBeEnabled();
    await input("Antwort 2").fill("ä".repeat(56));
    await expect.element(input("Antwort 2")).toBeInvalid();
    await expect.element(create()).toBeDisabled();
    await input("Antwort 2").fill("Nein");
    await input("Frage").fill("a".repeat(301));
    await expect.element(input("Frage")).toBeInvalid();
    await expect.element(create()).toBeDisabled();

    const add = dialog().getByRole("button", { name: "Antwort hinzufügen" });
    for (let count = 2; count < 10; count += 1) await add.click();
    await expect.element(input("Antwort 10")).toHaveFocus();
    expect(add.query()).toBeNull();
    const remove = dialog().getByRole("button", { name: /entfernen$/ });
    expect(remove.elements()).toHaveLength(8);
    await input("Antwort 4").fill("Egal");
    await dialog().getByRole("button", { name: "Antwort 3 entfernen" }).click();
    await expect.element(input("Antwort 3")).toHaveValue("Egal");
    await expect.element(input("Antwort 2")).toHaveFocus();
    await expect.element(add).toBeVisible();
  });

  it("keeps what was typed when the server refuses it, and asks for the same poll again", async () => {
    await composer({});
    await field().click();
    await userEvent.keyboard("/poll Pizza?{Enter}");
    await input("Antwort 1").fill("Ja");
    await input("Antwort 2").fill("Nein");
    server.create.mockRejectedValue(new ApiError("network", 0, ""));
    await create().click();
    await expect.element(dialog().getByRole("alert")).toBeVisible();
    await expect.element(input("Antwort 2")).toHaveValue("Nein");
    await create().click();
    await vi.waitFor(() => expect(server.create).toHaveBeenCalledTimes(2));
    const [first, second] = server.create.mock.calls;
    expect(second).toEqual(first);
    expect(onSent).not.toHaveBeenCalled();
  });
});
