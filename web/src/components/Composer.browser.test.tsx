import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ mutate: vi.fn() }));
const gifs = vi.hoisted(() => ({ enabled: false }));
vi.mock("../messages/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/queries.ts")>()),
  useSendMessage: () => sent,
}));
vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: { enabled: gifs.enabled } }),
  useGifFeed: () => ({ isPending: true, isError: false, data: undefined }),
  useGifFavourites: () => ({ ready: false, gifs: [], full: false }),
  useStarGif: () => ({ mutate: () => {} }),
}));
const server = vi.hoisted(() => ({ messageContext: vi.fn() }));
vi.mock("../messages/search.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/search.ts")>()),
  messageContext: server.messageContext,
}));
// The real check measures this machine's emoji font.
vi.mock("./emojiSupport.ts", () => ({ useMissingEmoji: () => new Set() }));

import { createRef } from "react";
import { ApiError } from "../api/client.ts";
import {
  bindEmojiUsageAccount,
  recordEmojiUse,
  resetEmojiUsageForTests,
  useEmojiUsage,
} from "../messages/emojiUsage.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import {
  chooseEmojiTone,
  resetEmojiToneForTests,
} from "../messages/emojiTone.ts";
import { altTextOf } from "../messages/altText.ts";
import { fileNameOf } from "../messages/fileName.ts";
import { isSpoiler } from "../messages/spoilers.ts";
import {
  resetPendingMessages,
  saveAttempt,
  usePendingMessages,
  type SendAttempt,
} from "../messages/pending.ts";
import { setReplyTarget } from "../messages/replyTarget.ts";
import { replyTo, type Message } from "../messages/types.ts";
import { Composer } from "./Composer.tsx";
import { forwardTypingToComposer, openComposerTool } from "./composerFocus.ts";
import { MentionContext } from "./mentionContext.ts";
import { ServerEmojiContext } from "./serverEmojiContext.ts";
import { typed } from "./shortcutSheet.testing.ts";
import type { MentionMember, MentionMembers } from "../messages/mentions.ts";
import type { ServerEmoji } from "../servers/types.ts";
import type { ComposerHandle } from "./messagePaneContext.ts";
// The field's size comes from the stylesheet, with the app's box model
// (Tailwind's preflight) and its `sr-only`: the paperclip's file inputs take
// no room beside the field.
import "./chat.css";
import { signIn } from "../auth/session.testing.ts";
import { typeAcrossFrame } from "../messages/typing.testing.ts";
import { coarsePointer } from "./touch.testing.ts";

const boxes = document.createElement("style");
boxes.textContent = `
  *, ::before, ::after { box-sizing: border-box; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; }
`;
document.head.append(boxes);

let channel = 0;
let serverEmoji: readonly ServerEmoji[] = [];
beforeEach(() => {
  serverEmoji = [];
  gifs.enabled = false;
  sent.mutate.mockReset();
  // Drafts are kept per signed-in account.
  signIn("u1", "Ada");
  // A channel of its own per test: drafts outlive the component.
  channel += 1;
});

/** A conversation page as the workspace shows it: the sidebar's link, the
 * header's search, the pane `height` tall with the composer at its end. */
function Page({
  channelId,
  onSent = () => {},
  onEditLast,
  height,
  canSendFiles = true,
  serverId,
}: {
  channelId: string;
  serverId?: string;
  onSent?: () => void;
  onEditLast?: () => boolean;
  height?: number;
  canSendFiles?: boolean;
}) {
  return (
    <QueryClientProvider client={client}>
      <nav>
        <a href="#elsewhere">#anderswo</a>
      </nav>
      <input type="search" aria-label="Suche" />
      <button type="button">Glocke</button>
      <div
        className="lr-message-pane"
        style={
          height === undefined
            ? undefined
            : { display: "flex", flexDirection: "column", height }
        }
      >
        {height === undefined ? null : <div style={{ flex: 1 }} />}
        <ServerEmojiContext.Provider value={serverEmoji}>
          <Composer
            handle={handle}
            channelId={channelId}
            serverId={serverId}
            channelName="allgemein"
            canSend
            canSendFiles={canSendFiles}
            mention="#"
            author={{ id: "u1", name: "Ada", avatar_url: null }}
            attempts={[]}
            onSent={onSent}
            onShowAttempt={() => {}}
            onEditLast={onEditLast}
          />
        </ServerEmojiContext.Provider>
      </div>
    </QueryClientProvider>
  );
}
let client = new QueryClient();
const handle = createRef<ComposerHandle>();

async function renderComposer(
  height?: number,
  canSendFiles?: boolean,
  onEditLast?: () => boolean,
) {
  const onSent = vi.fn();
  client = new QueryClient();
  const screen = await render(
    <Page
      channelId={`c${channel}`}
      onSent={onSent}
      onEditLast={onEditLast}
      height={height}
      canSendFiles={canSendFiles}
    />,
  );
  const field = screen.getByRole("combobox", {
    name: "Nachricht an #allgemein",
  });
  // Past the frame in which opening it may move the keyboard (GEL-143).
  await frames();
  return { screen, field, onSent };
}

/** The frame the composer waits for, and one more to be sure it is over. */
async function frames() {
  for (let i = 0; i < 2; i += 1)
    await new Promise((done) => requestAnimationFrame(done));
}

/** Opens the next conversation in the same page, as the router does. */
async function open(screen: Awaited<ReturnType<typeof render>>) {
  channel += 1;
  await screen.rerender(<Page channelId={`c${channel}`} />);
  await frames();
}

const picture = (name: string) =>
  new File([new Uint8Array([137, 80, 78, 71])], name, { type: "image/png" });

function carrying(files: File[]): DataTransfer {
  const data = new DataTransfer();
  for (const file of files) data.items.add(file);
  return data;
}

// The store is keyed by the composer's channel, not this one.
const answered: Message = {
  id: "m1",
  channel_id: "c0",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: "Wer kommt mit?",
  created_at: "2026-11-27T18:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
};

/** A send that failed, or whose upload was cancelled. */
const unsent = (changes: Partial<SendAttempt>): SendAttempt => ({
  id: "tmp:a1",
  channelId: `c${channel}`,
  stamp: { generation: 0, userId: "u1" },
  content: "",
  files: [],
  createdAt: 0,
  status: "failed",
  stage: "upload",
  retry: true,
  replyMention: true,
  uploadedIds: [],
  uploadBreaks: 0,
  controller: new AbortController(),
  ...changes,
});

/** The files the one send carried, by name. */
function sentFiles(): string[] {
  expect(sent.mutate).toHaveBeenCalledOnce();
  const [input] = sent.mutate.mock.calls[0]!;
  return (input as { files: File[] }).files.map((file) => file.name);
}

describe("composer sending", () => {
  it("sends on Enter, keeps Shift+Enter for a new line, and empties the field", async () => {
    const { field, onSent } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(`Hallo${typed("newLine")}du`);
    expect(sent.mutate).not.toHaveBeenCalled();
    await userEvent.keyboard(typed("send"));

    expect(sent.mutate).toHaveBeenCalledOnce();
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
      content: "Hallo\ndu",
      files: [],
    });
    expect(onSent).toHaveBeenCalledOnce();
    await expect.element(field).toHaveValue("");
    // The keyboard stays in the field for the next message.
    expect(document.activeElement).toBe(field.element());
  });

  it("breaks the line on Enter inside a code block that is still open", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("```js{Enter}let a = 1;{Enter}");
    expect(sent.mutate).not.toHaveBeenCalled();
    await expect.element(field).toHaveValue("```js\nlet a = 1;\n");
    // Closed, the block is sent with the next Enter.
    await userEvent.keyboard("```{Enter}");
    expect(sent.mutate).toHaveBeenCalledOnce();
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
      content: "```js\nlet a = 1;\n```",
    });
  });

  it("does not send on the Enter that ends an input method's composition", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Kanji");
    field.element().dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Enter",
        isComposing: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    expect(sent.mutate).not.toHaveBeenCalled();
    // The next, plain Enter does send: the handler was listening.
    await userEvent.keyboard("{Enter}");
    expect(sent.mutate).toHaveBeenCalledOnce();
  });

  it("sends a reply to the message answered and closes its banner", async () => {
    setReplyTarget(`c${channel}`, answered);
    const { screen, field } = await renderComposer();
    const banner = screen.getByText(/^Antwort an/);
    await expect.element(banner).toBeVisible();
    expect(banner.element().textContent).toMatch(/^Antwort an Bea\b/);
    await userEvent.click(field);
    await userEvent.keyboard("Ich{Enter}");
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
      content: "Ich",
      replyTo: { original: { id: "m1" }, notify: true },
    });
    await expect.element(banner).not.toBeInTheDocument();
  });

  it("notifies the answered author unless the reply bar's switch is off (GEL-228)", async () => {
    setReplyTarget(`c${channel}`, answered);
    const { screen, field } = await renderComposer();
    const notify = screen.getByRole("switch", {
      name: "@ Bea benachrichtigen",
    });
    await expect.element(notify).toBeChecked();
    await userEvent.click(notify);
    await expect.element(notify).not.toBeChecked();
    await userEvent.click(field);
    await userEvent.keyboard("Leise{Enter}");
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
      content: "Leise",
      replyTo: { original: { id: "m1" }, notify: false },
    });
  });

  it("starts with the switch off after Shift+click, and offers none for one's own message (GEL-228)", async () => {
    setReplyTarget(`c${channel}`, answered, false);
    const { screen } = await renderComposer();
    await expect
      .element(screen.getByRole("switch", { name: "@ Bea benachrichtigen" }))
      .not.toBeChecked();
    setReplyTarget(`c${channel}`, {
      ...answered,
      id: "m2",
      author: { id: "u1", name: "Ada", avatar_url: null },
    });
    await expect.element(screen.getByText(/^Antwort an Ada/)).toBeVisible();
    expect(screen.getByRole("switch").query()).toBeNull();
  });

  // GEL-342: the draft as a reload finds it in the storage.
  describe("a stored reply draft", () => {
    const stored = () => `gelabber:chat-draft:u1:c${channel}`;
    const bar = (name = "") =>
      page.getByText(new RegExp(`^Antwort an ${name}`));
    const keep = (name = "Bea") =>
      localStorage.setItem(
        stored(),
        JSON.stringify({
          text: "Ich",
          at: Date.now(),
          reply: { id: "m1", author: { id: "u2", name }, notify: false },
        }),
      );
    beforeEach(() => {
      server.messageContext.mockReset();
    });

    it("comes back as a reply with its switch, under the author's current name", async () => {
      server.messageContext.mockResolvedValue({
        target_id: "m1",
        messages: [answered],
        before: "",
        after: "",
      });
      keep("Beate");
      const { field } = await renderComposer();
      await expect.element(field).toHaveValue("Ich");
      await expect.element(bar("Bea ")).toBeVisible();
      await expect.element(page.getByRole("switch")).not.toBeChecked();
      await userEvent.click(field);
      await userEvent.keyboard("{Enter}");
      expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
        content: "Ich",
        replyTo: {
          original: { id: "m1", excerpt: "Wer kommt mit?" },
          notify: false,
        },
      });
      expect(localStorage.getItem(stored())).toBeNull();
    });

    it.each([
      ["deleted", new ApiError("not_found", 404, "")],
      ["not readable", new ApiError("forbidden", 403, "")],
    ])("is a normal message once the original is %s", async (_, gone) => {
      server.messageContext.mockRejectedValue(gone);
      keep();
      const { field } = await renderComposer();
      await expect.element(bar()).not.toBeInTheDocument();
      await expect.element(field).toHaveValue("Ich");
      expect(localStorage.getItem(stored())).not.toContain("reply");
    });

    it("stays a reply while the server cannot be asked", async () => {
      server.messageContext.mockRejectedValue(new ApiError("network", 0, ""));
      keep();
      await renderComposer();
      await vi.waitFor(() => expect(server.messageContext).toHaveBeenCalled());
      await expect.element(bar("Bea ")).toBeVisible();
    });

    it("drops only the reply on Escape, in the storage too", async () => {
      server.messageContext.mockReturnValue(new Promise(() => {}));
      keep();
      const { field } = await renderComposer();
      await userEvent.click(field);
      await userEvent.keyboard(typed("cancelWriting"));
      await expect.element(bar()).not.toBeInTheDocument();
      await expect.element(field).toHaveValue("Ich");
      expect(JSON.parse(localStorage.getItem(stored())!)).toEqual({
        text: "Ich",
        at: expect.any(Number) as number,
      });
    });
  });

  it("sends nothing while the field is empty or blank", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("{Enter}");
    await userEvent.keyboard("   {Enter}");
    expect(sent.mutate).not.toHaveBeenCalled();
    await expect
      .element(screen.getByRole("button", { name: "Senden" }))
      .toBeDisabled();
  });

  it("attaches every pasted file and sends them with the text", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    field.element().dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData: carrying([picture("eins.png"), picture("zwei.png")]),
        bubbles: true,
        cancelable: true,
      }),
    );
    const list = screen.getByRole("list", { name: "Anhänge" });
    await expect.element(list.getByText("eins.png")).toBeVisible();
    await expect.element(list.getByText("zwei.png")).toBeVisible();

    await userEvent.keyboard("Zwei Bilder{Enter}");
    expect(sentFiles()).toEqual(["eins.png", "zwei.png"]);
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
      content: "Zwei Bilder",
    });
    await expect.element(list).not.toBeInTheDocument();
  });

  it("leaves out an empty file and a dropped folder before any upload", async () => {
    const { screen, field } = await renderComposer();
    const pane = field.element().closest(".lr-message-pane")!;
    const kept = picture("a.png");
    const empty = new File([], "leer.txt", { type: "text/plain" });
    // A real DataTransfer cannot hold a folder: this one reads like a drop
    // from the file manager, where the folder's entry says what it is.
    const folder = new File([], "Fotos");
    const entries: [File, boolean][] = [
      [kept, false],
      [empty, false],
      [folder, true],
    ];
    const data = {
      types: ["Files"],
      files: entries.map(([file]) => file),
      items: entries.map(([file, isDirectory]) => ({
        kind: "file",
        getAsFile: () => file,
        webkitGetAsEntry: () => ({ isDirectory }),
      })),
      dropEffect: "none",
    };
    for (const type of ["dragenter", "dragover", "drop"]) {
      const event = new DragEvent(type, { bubbles: true, cancelable: true });
      Object.defineProperty(event, "dataTransfer", { value: data });
      pane.dispatchEvent(event);
    }
    const list = screen.getByRole("list", { name: "Anhänge" });
    await expect.element(list.getByRole("listitem")).toHaveLength(1);
    await expect.element(list.getByText("a.png")).toBeVisible();
    await expect
      .element(screen.getByRole("alert"))
      .toHaveTextContent(
        "Ordner gehen nicht. Zieh die Dateien hierher. leer.txt ist leer.",
      );
  });

  it("attaches every file dropped on the conversation and sends them alone", async () => {
    const { screen, field } = await renderComposer();
    (document.activeElement as HTMLElement | null)?.blur();
    const pane = field.element().closest(".lr-message-pane")!;
    const files = carrying([
      picture("a.png"),
      picture("b.png"),
      picture("c.png"),
    ]);
    for (const type of ["dragenter", "dragover", "drop"])
      pane.dispatchEvent(
        new DragEvent(type, {
          dataTransfer: files,
          bubbles: true,
          cancelable: true,
        }),
      );
    const list = screen.getByRole("list", { name: "Anhänge" });
    await expect.element(list.getByRole("listitem")).toHaveLength(3);
    // The drop moved the keyboard to the field.
    expect(document.activeElement).toBe(field.element());

    // A file taken out again stays behind.
    await userEvent.click(
      screen.getByRole("button", { name: "b.png entfernen" }),
    );
    await userEvent.click(screen.getByRole("button", { name: "Senden" }));
    expect(sentFiles()).toEqual(["a.png", "c.png"]);
  });
});

describe("composer focus (GEL-143)", () => {
  it("takes the keyboard when the page opens on a conversation", async () => {
    const { field } = await renderComposer();
    expect(document.activeElement).toBe(field.element());
  });

  it("takes the keyboard when a conversation opens from the sidebar", async () => {
    const { screen, field } = await renderComposer();
    const link = screen.getByRole("link", { name: "#anderswo" });
    (link.element() as HTMLElement).focus();
    await open(screen);
    expect(document.activeElement).toBe(field.element());
  });

  it("leaves the keyboard in the search or another field", async () => {
    const { screen } = await renderComposer();
    const search = screen.getByRole("searchbox", { name: "Suche" });
    (search.element() as HTMLElement).focus();
    await open(screen);
    expect(document.activeElement).toBe(search.element());
  });

  it("does not open the on-screen keyboard of a touch screen", async () => {
    const { screen } = await renderComposer();
    const link = screen.getByRole("link", { name: "#anderswo" });
    (link.element() as HTMLElement).focus();
    const touch = coarsePointer();
    try {
      await open(screen);
    } finally {
      touch.mockRestore();
    }
    expect(document.activeElement).toBe(link.element());
  });

  it("gets what is typed while nothing else has the keyboard", async () => {
    const stop = forwardTypingToComposer();
    try {
      const { screen, field } = await renderComposer();
      (document.activeElement as HTMLElement | null)?.blur();
      expect(document.activeElement).toBe(document.body);
      await userEvent.keyboard("Hal");
      await expect.element(field).toHaveValue("Hal");
      expect(document.activeElement).toBe(field.element());

      // From the sidebar's link too, with Alt Gr's characters.
      const link = screen.getByRole("link", { name: "#anderswo" });
      (link.element() as HTMLElement).focus();
      await userEvent.keyboard("lo @");
      await expect.element(field).toHaveValue("Hallo @");

      // A button keeps its keys, and so does a key something else used.
      const bell = screen.getByRole("button", { name: "Glocke" });
      (bell.element() as HTMLElement).focus();
      await userEvent.keyboard("x");
      expect(document.activeElement).toBe(bell.element());
      (bell.element() as HTMLElement).blur();
      const taken = (event: KeyboardEvent) => event.preventDefault();
      window.addEventListener("keydown", taken);
      try {
        await userEvent.keyboard("k");
      } finally {
        window.removeEventListener("keydown", taken);
      }
      expect(document.activeElement).toBe(document.body);
      await expect.element(field).toHaveValue("Hallo @");
    } finally {
      stop();
    }
  });

  it("gets what is typed after a press on a Live, which keeps its zoom's keys (GEL-218)", async () => {
    const stop = forwardTypingToComposer();
    const live = document.createElement("figure");
    live.className = "voice-video-tile";
    live.dataset.zoomable = "true";
    live.tabIndex = 0;
    live.addEventListener("keydown", (event) => {
      if (event.key === "+") event.preventDefault();
    });
    document.body.append(live);
    try {
      const { field } = await renderComposer();
      live.focus();
      await userEvent.keyboard("+");
      expect(document.activeElement).toBe(live);
      await userEvent.keyboard("Hi");
      await expect.element(field).toHaveValue("Hi");
    } finally {
      live.remove();
      stop();
    }
  });
});

describe("composer ↑ (GEL-188)", () => {
  async function renderEditing() {
    const onEditLast = vi.fn(() => true);
    const { field } = await renderComposer(undefined, undefined, onEditLast);
    await userEvent.click(field);
    return { field, onEditLast };
  }

  it("asks for the last own message on ↑ in an empty field", async () => {
    const { onEditLast } = await renderEditing();
    await userEvent.keyboard(typed("editLast"));
    expect(onEditLast).toHaveBeenCalledOnce();
  });

  it("leaves ↑ to the field while it holds text", async () => {
    const { field, onEditLast } = await renderEditing();
    await userEvent.fill(field, "eins\nzwei");
    await userEvent.keyboard("{ArrowUp}");
    expect(onEditLast).not.toHaveBeenCalled();
    await userEvent.fill(field, " ");
    await userEvent.keyboard("{ArrowUp}");
    expect(onEditLast).not.toHaveBeenCalled();
    // Empty again, ↑ asks: the handler was listening.
    await userEvent.fill(field, "");
    await userEvent.keyboard("{ArrowUp}");
    expect(onEditLast).toHaveBeenCalledOnce();
  });

  it("leaves ↑ with a modifier alone", async () => {
    const { onEditLast } = await renderEditing();
    await userEvent.keyboard("{Shift>}{ArrowUp}{/Shift}{Alt>}{ArrowUp}{/Alt}");
    expect(onEditLast).not.toHaveBeenCalled();
    await userEvent.keyboard("{ArrowUp}");
    expect(onEditLast).toHaveBeenCalledOnce();
  });
});

describe("composer height (GEL-143)", () => {
  const height = (field: Element) => field.getBoundingClientRect().height;

  it("grows with the draft up to half the conversation, then scrolls", async () => {
    const { field } = await renderComposer(800);
    await userEvent.click(field);
    const element = field.element() as HTMLTextAreaElement;
    expect(height(element)).toBe(34);
    await userEvent.keyboard(
      "eins{Shift>}{Enter}{/Shift}zwei{Shift>}{Enter}{/Shift}drei",
    );
    // Two more lines of 22px.
    expect(height(element)).toBe(78);

    await userEvent.keyboard(
      "{Shift>}{Enter}{/Shift}noch eine Zeile".repeat(30),
    );
    // Half of the 800px pane, not the phone's 160px.
    expect(height(element)).toBe(400);
    expect(element.scrollHeight).toBeGreaterThan(element.clientHeight);
  });

  it("is at least 160px in a short conversation", async () => {
    const { field } = await renderComposer(240);
    await userEvent.click(field);
    const element = field.element() as HTMLTextAreaElement;
    await userEvent.keyboard("{Shift>}{Enter}{/Shift}Zeile".repeat(20));
    expect(height(element)).toBe(160);
  });
});

// GEL-219: this file's GIF status.
it("shows no GIF button where the instance has GIFs switched off", async () => {
  const { screen } = await renderComposer();
  await expect
    .element(screen.getByRole("button", { name: "Emoji einfügen" }))
    .toBeVisible();
  await frames();
  expect(page.getByRole("button", { name: "GIF senden" }).query()).toBeNull();
});

describe("emoji picker (GEL-181)", () => {
  beforeEach(() => {
    localStorage.clear();
    resetEmojiUsageForTests();
    bindEmojiUsageAccount("u1");
  });

  const dialog = page.getByRole("group", { name: "Emoji einfügen" });
  const emoji = (name: string) =>
    dialog.getByRole("button", { name, exact: true });

  async function openPicker(screen: Awaited<ReturnType<typeof render>>) {
    await userEvent.click(
      screen.getByRole("button", { name: "Emoji einfügen" }),
    );
    await expect
      .element(page.getByRole("searchbox", { name: "Emoji suchen" }))
      .toBeVisible();
  }

  it("Shift+click keeps the picker open and each emoji lands at the caret", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("ab{ArrowLeft}");
    await openPicker(screen);
    await userEvent.click(emoji("grinsendes Gesicht"), {
      modifiers: ["Shift"],
    });
    await frames();
    await userEvent.click(emoji("grinsendes Gesicht mit großen Augen"), {
      modifiers: ["Shift"],
    });
    await expect.element(dialog).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(dialog).not.toBeInTheDocument();
    await expect.element(field).toHaveValue("a😀😃b");
  });

  it("a plain pick closes the picker and counts as an insert", async () => {
    const { screen, field } = await renderComposer();
    await openPicker(screen);
    await userEvent.click(emoji("grinsendes Gesicht"));
    await expect.element(dialog).not.toBeInTheDocument();
    await expect.element(field).toHaveValue("😀");
    expect(useEmojiUsage.getState().usage["😀"]).toMatchObject({
      insert: 1,
      reaction: 0,
    });
  });

  it("Esc closes the picker without inserting", async () => {
    const { screen, field } = await renderComposer();
    await openPicker(screen);
    await userEvent.keyboard("{Escape}");
    await expect.element(dialog).not.toBeInTheDocument();
    await expect.element(field).toHaveValue("");
    expect(useEmojiUsage.getState().usage).toEqual({});
  });
});

it("inserts a picked role and sends its mention (GEL-107)", async () => {
  const role = {
    id: "0190f7a2-0000-7000-8000-00000000000d",
    name: "Artists",
    color: "blue" as const,
    mentionable: true,
    holders: [],
  };
  client = new QueryClient();
  const screen = await render(
    <MentionContext.Provider
      value={{
        members: [],
        mentionable: [],
        roles: [role],
        channels: [],
        me: "u1",
        keywords: false,
      }}
    >
      <Page channelId={`c${channel}`} />
    </MentionContext.Provider>,
  );
  const field = screen.getByRole("combobox", {
    name: "Nachricht an #allgemein",
  });
  await frames();
  await userEvent.click(field);
  await userEvent.keyboard("Hi @art");
  await expect
    .element(page.getByRole("listbox", { name: "Erwähnen" }))
    .toBeVisible();
  await userEvent.keyboard("{Enter}");
  await expect.element(field).toHaveValue("Hi @Artists ");
  await userEvent.keyboard("{Enter}");
  expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
    content: `Hi <@&${role.id}> `,
  });
});

describe("channel links and times (GEL-338)", () => {
  const PLANS = "0190f7a2-0000-7000-8000-0000000000c1";
  const PLANS_OLD = "0190f7a2-0000-7000-8000-0000000000c2";

  async function renderInServer() {
    client = new QueryClient();
    const screen = await render(
      <MentionContext.Provider
        value={{
          members: [],
          mentionable: [],
          roles: [],
          channels: [
            { id: PLANS, name: "pläne", kind: "text", category: "Projekte" },
            { id: PLANS_OLD, name: "pläne", kind: "text", category: "Archiv" },
          ],
          me: "u1",
          keywords: false,
        }}
      >
        <Page channelId={`c${channel}`} />
      </MentionContext.Provider>,
    );
    const field = screen.getByRole("combobox", {
      name: "Nachricht an #allgemein",
    });
    await frames();
    await userEvent.click(field);
    return field;
  }
  const content = () =>
    (sent.mutate.mock.calls[0]![0] as { content: string }).content;

  it("inserts the picked one of two channels with one name and sends its link", async () => {
    const field = await renderInServer();
    await userEvent.keyboard("Siehe #pl");
    const list = page.getByRole("listbox", { name: "Kanal verlinken" });
    await userEvent.click(list.getByRole("option", { name: "pläne Archiv" }));
    await expect.element(field).toHaveValue("Siehe #pläne ");
    await userEvent.keyboard("{Enter}");
    expect(content()).toBe(`Siehe <#${PLANS_OLD}> `);
  });

  it("offers no channels in a direct message", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("#pl");
    await expect.element(field).toHaveValue("#pl");
    await expect.element(page.getByRole("listbox")).not.toBeInTheDocument();
  });

  const insertTime = page.getByRole("option", { name: "Zeit einfügen" });
  const dialog = page.getByRole("dialog", { name: "Zeit einfügen" });

  it.each([
    ["@zeit", "Datum und Uhrzeit", "f"],
    ["@time", "Abstand zu jetzt", "R"],
  ])("asks for a time after %s and inserts it", async (typed, style, mark) => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(`Um ${typed}`);
    await userEvent.click(insertTime);
    await userEvent.fill(
      dialog.getByLabelText("Datum und Uhrzeit").first(),
      "2030-11-22T20:00",
    );
    const radio = dialog.getByRole("radio", { name: new RegExp(`^${style}`) });
    if (mark === "f") await expect.element(radio).toBeChecked();
    else await userEvent.click(radio);
    await userEvent.click(dialog.getByRole("button", { name: "Einfügen" }));
    const at = new Date(2030, 10, 22, 20, 0).getTime() / 1000;
    await expect.element(dialog).not.toBeInTheDocument();
    await expect.element(field).toHaveValue(`Um <t:${at}:${mark}> `);
    expect(sent.mutate).not.toHaveBeenCalled();
    await expect.element(field).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(content()).toBe(`Um <t:${at}:${mark}> `);
  });

  it("keeps the draft when the time is cancelled", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Um @zeit{Enter}");
    await userEvent.click(dialog.getByRole("button", { name: "Abbrechen" }));
    await expect.element(dialog).not.toBeInTheDocument();
    await expect.element(field).toHaveValue("Um @zeit");
    await expect.element(field).toHaveFocus();
    await expect.element(insertTime).not.toBeInTheDocument();
  });
});

describe("emoji by name (GEL-344)", () => {
  beforeEach(() => {
    localStorage.clear();
    resetEmojiUsageForTests();
    resetEmojiToneForTests();
    bindEmojiUsageAccount("u1");
    useInterfacePreferences.setState({ emoticons: false });
  });

  const list = page.getByRole("listbox", { name: "Emojis" });
  const option = (name: string) => list.getByRole("option", { name });
  const content = () =>
    (sent.mutate.mock.calls[0]![0] as { content: string }).content;

  it("lists up to 8 emoji after a colon and two letters, and Tab inserts one", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Hi :g");
    await expect.element(list).not.toBeInTheDocument();
    await userEvent.keyboard("ri");
    await expect
      .element(option("grinsendes Gesicht").first())
      .toHaveAttribute("aria-selected", "true");
    expect(list.getByRole("option").elements()).toHaveLength(8);
    await userEvent.keyboard("{ArrowDown}{Tab}");
    await expect.element(field).toHaveValue("Hi 😃 ");
    await expect.element(field).toHaveFocus();
    await expect.element(list).not.toBeInTheDocument();
    expect(sent.mutate).not.toHaveBeenCalled();
    expect(useEmojiUsage.getState().usage["😃"]).toMatchObject({ insert: 1 });
  });

  it("keeps the arrow key's row where the list opens under a resting pointer (GEL-658)", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(":gri");
    await expect.element(list).toBeVisible();
    const third = list.getByRole("option").nth(2).element();
    const { left, top, height } = third.getBoundingClientRect();
    await field.fill("");
    await expect.element(list).not.toBeInTheDocument();
    await userEvent.hover(page.elementLocator(document.documentElement), {
      position: { x: left + 20 + scrollX, y: top + height / 2 + scrollY },
    });
    // The row the browser reports the pointer in, without a move.
    const entered = new Promise<string | null>((resolve) =>
      document.addEventListener("pointerover", ({ target }) => {
        const row = (target as Element).closest('[role="option"]');
        if (row) resolve(row.textContent);
      }),
    );
    // Shown only after the key, so that report always comes behind it.
    const hidden = document.createElement("style");
    hidden.textContent = ".lr-mention-list { display: none }";
    document.head.append(hidden);
    await userEvent.keyboard(":gri{ArrowDown}");
    hidden.remove();
    expect(await entered).toBe(third.textContent);
    await userEvent.keyboard("{Tab}");
    await expect.element(field).toHaveValue("😃 ");
  });

  it("lights the row the mouse moves over, and a click inserts it", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(":gri");
    const second = option("grinsendes Gesicht mit großen Augen");
    await userEvent.hover(second);
    await expect.element(second).toHaveAttribute("aria-selected", "true");
    await userEvent.click(second);
    await expect.element(field).toHaveValue("😃 ");
  });

  it("shows all eight rows without scrolling", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(":gri");
    await expect.element(list).toBeVisible();
    const element = list.element();
    expect(element.scrollHeight).toBe(element.clientHeight);
  });

  it("Escape closes the list, and Enter then sends", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("so :gri");
    await expect.element(list).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(list).not.toBeInTheDocument();
    await userEvent.keyboard("{Enter}");
    expect(content()).toBe("so :gri");
  });

  it("offers what was used lately first", async () => {
    recordEmojiUse("😸", "reaction");
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(":gri");
    await expect.element(list).toBeVisible();
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue("😸 ");
  });

  it("offers an emoji once, in the skin tone chosen in the picker", async () => {
    chooseEmojiTone(4);
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(":waving_h");
    await expect.element(list).toBeVisible();
    expect(list.getByRole("option").elements()).toHaveLength(1);
    await userEvent.keyboard("{Tab}");
    await expect.element(field).toHaveValue("👋🏾 ");
    // A whole name typed out stays the emoji it names.
    await userEvent.keyboard(":waving_hand:{Enter}");
    expect(content()).toBe("👋🏾 👋");
  });

  it("keeps the order of what is typed right after a pick", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(":grinsendes_g");
    await expect.element(list).toBeVisible();
    // No frame is drawn between the pick and the next key.
    await typeAcrossFrame("{Tab}a", "b");
    await expect.element(field).toHaveValue("😀 ab");
  });

  it("opens no list for a time or in code", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("12:30 a:gri `x :gri");
    await frames();
    await userEvent.keyboard("` ");
    await expect.element(list).not.toBeInTheDocument();
    await userEvent.keyboard("```{Shift>}{Enter}{/Shift} :gri");
    await frames();
    await expect.element(list).not.toBeInTheDocument();
  });

  it("sends a :name: as its emoji, also right after it was pasted", async () => {
    const { field } = await renderComposer();
    await field.fill("Hi :smile: `:smile:`");
    await userEvent.keyboard("{Enter}");
    await vi.waitFor(() => expect(sent.mutate).toHaveBeenCalledOnce());
    expect(content()).toBe("Hi 😄 `:smile:`");
    await expect.element(field).toHaveValue("");
  });

  it("offers the server's own emoji first, and sends it as its token (GEL-349)", async () => {
    const id = "0b9cbb7a-5f10-4a6e-8b1c-1f6f3f0a9d01";
    serverEmoji = [
      {
        id,
        name: "Grillen",
        url: "data:,",
        uploader_id: null,
        created_at: "2026-12-19T10:00:00Z",
      },
    ];
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard(":gri");
    await expect
      .element(option(":Grillen:"))
      .toHaveAttribute("aria-selected", "true");
    expect(list.getByRole("option").elements()).toHaveLength(8);
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue(":Grillen: ");
    await userEvent.keyboard("{Enter}");
    await vi.waitFor(() => expect(sent.mutate).toHaveBeenCalledOnce());
    expect(content()).toBe(`<:Grillen:${id}> `);
    expect(useEmojiUsage.getState().usage).toEqual({});

    sent.mutate.mockReset();
    await field.fill("/spoiler heute :Grillen:");
    await userEvent.keyboard("{Enter}");
    expect(content()).toBe(`||heute <:Grillen:${id}>||`);
  });

  it("converts emoticons only where the setting is on", async () => {
    const { field } = await renderComposer();
    await field.fill("Hi :)");
    await userEvent.keyboard("{Enter}");
    expect(content()).toBe("Hi :)");
    sent.mutate.mockReset();
    useInterfacePreferences.setState({ emoticons: true });
    await field.fill("Hi :)");
    await userEvent.keyboard("{Enter}");
    expect(content()).toBe("Hi 🙂");
  });
});

describe("composer on a touch device (GEL-185)", () => {
  /** Runs `act` with a touch screen as the main pointer. */
  async function onTouch(act: () => unknown) {
    const touch = coarsePointer();
    try {
      await act();
    } finally {
      touch.mockRestore();
    }
  }

  it("keeps Enter from the on-screen keyboard as a line break and sends with the button", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Hallo");
    const enter = new KeyboardEvent("keydown", {
      key: "Enter",
      code: "",
      bubbles: true,
      cancelable: true,
    });
    await onTouch(() => field.element().dispatchEvent(enter));
    expect(enter.defaultPrevented).toBe(false);
    expect(sent.mutate).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("button", { name: "Senden" }));
    expect(sent.mutate).toHaveBeenCalledOnce();
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({ content: "Hallo" });
  });

  it("sends on a hardware keyboard's Enter on a touch device", async () => {
    const { field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Hallo");
    await onTouch(() => userEvent.keyboard("{Enter}"));
    expect(sent.mutate).toHaveBeenCalledOnce();
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({ content: "Hallo" });
  });
});

describe("formatting the selected text (GEL-333)", () => {
  const bar = page.getByRole("toolbar", { name: "Text formatieren" });
  const press = (key: string) =>
    userEvent.keyboard(`{ControlOrMeta>}${key}{/ControlOrMeta}`);

  /** The composer holding `text`, with `word` selected. */
  async function withSelection(text: string, word: string) {
    const composer = await renderComposer(400);
    const input = composer.field.element() as HTMLTextAreaElement;
    await userEvent.fill(composer.field, text);
    const at = text.indexOf(word);
    input.setSelectionRange(at, at);
    await userEvent.keyboard(
      `{Shift>}${"{ArrowRight}".repeat(word.length)}{/Shift}`,
    );
    return { ...composer, input };
  }
  const selected = (input: HTMLTextAreaElement) =>
    input.value.slice(input.selectionStart, input.selectionEnd);

  it.each([
    ["b", "ein **Wort** mehr"],
    ["i", "ein *Wort* mehr"],
    ["u", "ein __Wort__ mehr"],
  ])("sets and takes the marks with Strg/⌘+%s", async (key, marked) => {
    const { field, input } = await withSelection("ein Wort mehr", "Wort");
    await press(key);
    await expect.element(field).toHaveValue(marked);
    expect(selected(input)).toBe("Wort");
    await press(key);
    await expect.element(field).toHaveValue("ein Wort mehr");
  });

  it("is taken back by the field's undo", async () => {
    const { field } = await withSelection("ein Wort mehr", "Wort");
    await press("b");
    await expect.element(field).toHaveValue("ein **Wort** mehr");
    await press("z");
    await expect.element(field).toHaveValue("ein Wort mehr");
  });

  it("without a selection leaves the text alone, and Strg/⌘+I to the inbox", async () => {
    const { field, input } = await withSelection("Wort", "");
    const reached: string[] = [];
    const listen = (event: KeyboardEvent) => {
      if (event.key.length === 1 && !event.defaultPrevented)
        reached.push(event.key);
    };
    window.addEventListener("keydown", listen);
    try {
      for (const key of ["b", "u", "i"]) await press(key);
      input.setSelectionRange(0, 4);
      await press("i");
    } finally {
      window.removeEventListener("keydown", listen);
    }
    expect(reached).toEqual(["i"]);
    await expect.element(field).toHaveValue("*Wort*");
  });

  it("shows the bar above the selected text while there is some", async () => {
    const { input } = await withSelection("ein Wort mehr", "Wort");
    await expect.element(bar).toBeVisible();
    const field = input.getBoundingClientRect();
    const shown = bar.element().getBoundingClientRect();
    expect(shown.bottom).toBeLessThan(field.top + 11);
    expect(shown.left).toBeGreaterThan(field.left);
    await userEvent.keyboard("{ArrowLeft}");
    await expect.element(bar).not.toBeInTheDocument();
  });

  it.each([
    ["Fett", "**a b**"],
    ["Kursiv", "*a b*"],
    ["Unterstrichen", "__a b__"],
    ["Durchgestrichen", "~~a b~~"],
    ["Spoiler", "||a b||"],
    ["Code", "`a b`"],
    ["Zitat", "> a b"],
  ])(
    "sets and takes %s from the bar, with the keyboard still in the field",
    async (name, marked) => {
      const { field } = await withSelection("a b", "a b");
      const button = bar.getByRole("button", { name });
      await expect.element(button).toHaveAttribute("aria-pressed", "false");
      await userEvent.click(button);
      await expect.element(field).toHaveValue(marked);
      await expect.element(field).toHaveFocus();
      await expect.element(button).toHaveAttribute("aria-pressed", "true");
      await userEvent.click(button);
      await expect.element(field).toHaveValue("a b");
    },
  );

  it("is reached with Tab and moved through with the arrow keys", async () => {
    const { field } = await withSelection("a b", "a b");
    await expect.element(bar).toBeVisible();
    await userEvent.keyboard("{Tab}{ArrowLeft}");
    await expect
      .element(bar.getByRole("button", { name: "Zitat" }))
      .toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue("> a b");
    await expect.element(field).toHaveFocus();
  });

  it("opens from a button on a touch screen, above the field", async () => {
    const touch = coarsePointer();
    try {
      const { screen, field, input } = await withSelection("a b", "b");
      await expect.element(bar).not.toBeInTheDocument();
      await userEvent.click(
        screen.getByRole("button", { name: "Text formatieren" }),
      );
      await userEvent.click(bar.getByRole("button", { name: "Fett" }));
      await expect.element(field).toHaveValue("a **b**");
      // At a caret the marks go around what is typed next.
      input.setSelectionRange(0, 0);
      await userEvent.click(bar.getByRole("button", { name: "Kursiv" }));
      await userEvent.keyboard("x");
      await expect.element(field).toHaveValue("*x*a **b**");
    } finally {
      touch.mockRestore();
    }
  });
});

describe("composer long text (GEL-185)", () => {
  const asFile = { name: "Als Textdatei anhängen" };

  it("offers to send a draft over the limit as a text file", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.fill(field, "a".repeat(2000));
    const button = screen.getByRole("button", asFile);
    await expect.element(screen.getByText("0 Zeichen übrig")).toBeVisible();
    await expect.element(button).not.toBeInTheDocument();
    await userEvent.fill(field, "a".repeat(2001));
    await expect.element(button).toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Senden" }))
      .toBeDisabled();

    await userEvent.click(button);
    await expect.element(field).toHaveValue("");
    expect(document.activeElement).toBe(field.element());
    const list = screen.getByRole("list", { name: "Anhänge" });
    await expect.element(list.getByText("message.txt")).toBeVisible();
    await expect.element(button).not.toBeInTheDocument();
    expect(sent.mutate).not.toHaveBeenCalled();

    await userEvent.keyboard("Siehe Datei{Enter}");
    expect(sentFiles()).toEqual(["message.txt"]);
    const [input] = sent.mutate.mock.calls[0]! as [
      { content: string; files: File[] },
    ];
    expect(input.content).toBe("Siehe Datei");
    expect(input.files[0]!.type).toBe("text/plain");
    expect(await input.files[0]!.text()).toBe("a".repeat(2001));
  });

  it("counts no blank ends, which are not sent", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.fill(field, `${"a".repeat(2000)}\n `);
    await expect.element(screen.getByText("0 Zeichen übrig")).toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Senden" }))
      .toBeEnabled();
  });

  it("keeps the draft when the text file does not fit", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    field.element().dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData: carrying(
          Array.from({ length: 10 }, (_, i) => picture(`${i + 1}.png`)),
        ),
        bubbles: true,
        cancelable: true,
      }),
    );
    const files = screen
      .getByRole("list", { name: "Anhänge" })
      .getByRole("listitem");
    await expect.element(files).toHaveLength(10);
    await userEvent.fill(field, "a".repeat(2001));
    await userEvent.click(screen.getByRole("button", asFile));
    await expect
      .element(screen.getByRole("alert"))
      .toHaveTextContent(
        "Nicht angehängt: message.txt. Höchstens 10 Dateien pro Nachricht.",
      );
    await expect.element(field).toHaveValue("a".repeat(2001));
    await expect.element(files).toHaveLength(10);
  });

  it("offers nothing without the right to send files", async () => {
    const { screen, field } = await renderComposer(undefined, false);
    await userEvent.fill(field, "a".repeat(2001));
    await expect.element(screen.getByText("1 Zeichen zu viel")).toBeVisible();
    await expect
      .element(screen.getByRole("button", asFile))
      .not.toBeInTheDocument();
  });

  const long = "b".repeat(2001);
  const offer = "Der eingefügte Text ist zu lang für eine Nachricht.";
  const anyway = { name: "Trotzdem einfügen" };

  /** Pastes `text` into `field`; true when the composer held it back. */
  function pasteText(field: Element, text: string): boolean {
    const data = new DataTransfer();
    data.setData("text/plain", text);
    const paste = new ClipboardEvent("paste", {
      clipboardData: data,
      bubbles: true,
      cancelable: true,
    });
    field.dispatchEvent(paste);
    return paste.defaultPrevented;
  }

  it("holds back a paste over the limit and sends it as a text file", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Kommentar");
    expect(pasteText(field.element(), long)).toBe(true);
    await expect.element(screen.getByText(offer)).toBeVisible();
    await expect.element(field).toHaveValue("Kommentar");

    await userEvent.click(screen.getByRole("button", asFile));
    await expect.element(screen.getByText(offer)).not.toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Anhänge" });
    await expect.element(list.getByText("message.txt")).toBeVisible();
    await expect.element(field).toHaveValue("Kommentar");

    await userEvent.keyboard("{Enter}");
    expect(sentFiles()).toEqual(["message.txt"]);
    const [input] = sent.mutate.mock.calls[0]! as [
      { content: string; files: File[] },
    ];
    expect(input.content).toBe("Kommentar");
    expect(await input.files[0]!.text()).toBe(long);
  });

  it("inserts the pasted text at the caret on 'Trotzdem einfügen'", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("AB{ArrowLeft}");
    pasteText(field.element(), long);
    await userEvent.click(screen.getByRole("button", anyway));
    await expect.element(field).toHaveValue(`A${long}B`);
    await expect.element(screen.getByText(offer)).not.toBeInTheDocument();
    await expect.element(screen.getByRole("button", asFile)).toBeVisible();
  });

  it("makes one offer at a time: the paste held back, then the draft", async () => {
    const { screen, field } = await renderComposer();
    const draft = "a".repeat(2001);
    await userEvent.fill(field, draft);
    await expect
      .element(screen.getByText("Der Text ist zu lang für eine Nachricht."))
      .toBeVisible();
    pasteText(field.element(), long);
    await expect.element(screen.getByText(offer)).toBeVisible();

    await userEvent.click(screen.getByRole("button", asFile));
    const list = screen.getByRole("list", { name: "Anhänge" });
    await expect.element(list.getByText("message.txt")).toBeVisible();
    await expect.element(field).toHaveValue(draft);
    await expect
      .element(screen.getByText("Der Text ist zu lang für eine Nachricht."))
      .toBeVisible();
    await expect
      .element(screen.getByRole("button", anyway))
      .not.toBeInTheDocument();
  });

  it("leaves the caret after a pasted text with Windows line breaks", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("AB{ArrowLeft}");
    pasteText(field.element(), "b\r\n".repeat(1500));
    await userEvent.click(screen.getByRole("button", anyway));
    await expect.element(field).toHaveValue(`A${"b\n".repeat(1500)}B`);
    await frames();
    await userEvent.keyboard("x");
    await expect.element(field).toHaveValue(`A${"b\n".repeat(1500)}xB`);
  });

  it("leaves a paste that fits to the field", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Hallo ");
    expect(pasteText(field.element(), "a".repeat(1994))).toBe(false);
    await frames();
    expect(screen.getByText(offer).query()).toBeNull();
  });

  it("drops the offer when another conversation opens", async () => {
    const { screen, field } = await renderComposer();
    pasteText(field.element(), long);
    await expect.element(screen.getByText(offer)).toBeVisible();
    await open(screen);
    await expect.element(screen.getByText(offer)).not.toBeInTheDocument();
  });

  it("closes the offer when the draft is edited", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    pasteText(field.element(), long);
    await expect.element(screen.getByText(offer)).toBeVisible();
    await userEvent.keyboard("x");
    await expect.element(screen.getByText(offer)).not.toBeInTheDocument();
    await expect.element(field).toHaveValue("x");
  });

  it("closes the offer when the draft is sent", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Hallo");
    pasteText(field.element(), long);
    await expect.element(screen.getByText(offer)).toBeVisible();
    await userEvent.keyboard("{Enter}");
    expect(sent.mutate).toHaveBeenCalledOnce();
    await expect.element(screen.getByText(offer)).not.toBeInTheDocument();
  });

  it("offers nothing for a clipboard without text over a draft that is too long", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.fill(field, long);
    expect(pasteText(field.element(), "")).toBe(false);
    await frames();
    expect(screen.getByText(offer).query()).toBeNull();
  });

  it("closes the offer when a message that was not sent comes back", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    pasteText(field.element(), long);
    await expect.element(screen.getByText(offer)).toBeVisible();
    handle.current!.takeBack(unsent({ content: "Nochmal" }));
    await expect.element(field).toHaveValue("Nochmal");
    await expect.element(screen.getByText(offer)).not.toBeInTheDocument();
  });

  it("leaves a long paste to the field without the right to send files", async () => {
    const { screen, field } = await renderComposer(undefined, false);
    await userEvent.click(field);
    expect(pasteText(field.element(), long)).toBe(false);
    await frames();
    expect(screen.getByText(offer).query()).toBeNull();
  });
});

describe("composer alt text (GEL-185)", () => {
  it("saves a picture's alt text and keeps the draft and its files", async () => {
    const { screen, field } = await renderComposer();
    await userEvent.click(field);
    await userEvent.keyboard("Schau");
    field.element().dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData: carrying([picture("foto.png")]),
        bubbles: true,
        cancelable: true,
      }),
    );
    const list = screen.getByRole("list", { name: "Anhänge" });
    const dialog = screen.getByRole("dialog", { name: "Anhang bearbeiten" });
    // A form inside the composer's form: Chromium ends its submit event
    // there, React never sees it, and the page loads anew. That would also
    // take the test page away.
    let reloads = 0;
    const onNavigate = (event: Event) => {
      reloads += 1;
      event.preventDefault();
    };
    window.navigation.addEventListener("navigate", onNavigate);
    try {
      await userEvent.click(
        screen.getByRole("button", { name: "Anhang bearbeiten: foto.png" }),
      );
      await userEvent.fill(
        dialog.getByRole("textbox", { name: "Beschreibung (Alt-Text)" }),
        "Ein Hund am Strand",
      );
      await userEvent.click(dialog.getByRole("button", { name: "Speichern" }));
      await vi.waitUntil(() => reloads > 0 || dialog.query() === null);
    } finally {
      window.navigation.removeEventListener("navigate", onNavigate);
    }
    expect(reloads).toBe(0);
    expect(sent.mutate).not.toHaveBeenCalled();
    await expect.element(list.getByText("foto.png")).toBeVisible();
    await expect.element(field).toHaveValue("Schau");
    await userEvent.click(screen.getByRole("button", { name: "Senden" }));
    expect(sentFiles()).toEqual(["foto.png"]);
    const [input] = sent.mutate.mock.calls[0]! as [
      { content: string; files: File[] },
    ];
    expect(input.content).toBe("Schau");
    expect(altTextOf(input.files[0]!)).toBe("Ein Hund am Strand");
  });
});

describe("composer attachment names (GEL-307)", () => {
  const dialog = () => page.getByRole("dialog", { name: "Anhang bearbeiten" });
  const nameField = () => dialog().getByRole("textbox", { name: "Dateiname" });
  const attach = (...files: File[]) =>
    userEvent.upload(document.querySelector("input[type=file]")!, files);
  const edit = (name: string) =>
    page.getByRole("button", { name: `Anhang bearbeiten: ${name}` });

  it("types over the name, keeps the extension and saves on Enter", async () => {
    const { screen } = await renderComposer();
    await attach(new File(["Text"], "IMG_0815.pdf"));
    await edit("IMG_0815.pdf").click();
    await expect.element(nameField()).toHaveFocus();
    // No picture, so nothing to describe.
    await expect
      .element(
        dialog().getByRole("textbox", { name: "Beschreibung (Alt-Text)" }),
      )
      .not.toBeInTheDocument();
    await userEvent.keyboard("Rechnung{Enter}");
    await expect.element(dialog()).not.toBeInTheDocument();
    await expect
      .element(screen.getByText("Rechnung.pdf", { exact: true }))
      .toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Senden" }));
    const [input] = sent.mutate.mock.calls[0]! as [{ files: File[] }];
    expect(input.files.map(fileNameOf)).toEqual(["Rechnung.pdf"]);
  });

  it("marks a file as a spoiler and says so on it (GEL-112)", async () => {
    const { screen } = await renderComposer();
    await attach(new File(["Text"], "ende.pdf"), new File(["Text"], "b.pdf"));
    const mark = () =>
      dialog().getByRole("checkbox", { name: "Als Spoiler markieren" });
    await edit("ende.pdf").click();
    await mark().click();
    await dialog().getByRole("button", { name: "Speichern" }).click();
    await expect
      .element(page.getByRole("listitem").filter({ hasText: "ende.pdf" }))
      .toMatchTextContent(/, Spoiler/);
    await edit("b.pdf").click();
    await expect.element(mark()).not.toBeChecked();
    await dialog().getByRole("button", { name: "Abbrechen" }).click();
    await userEvent.click(screen.getByRole("button", { name: "Senden" }));
    const [input] = sent.mutate.mock.calls[0]! as [{ files: File[] }];
    expect(input.files.map(isSpoiler)).toEqual([true, false]);
  });

  it("refuses an empty name and says so", async () => {
    await renderComposer();
    await attach(new File(["Text"], "IMG_0815.pdf"));
    await edit("IMG_0815.pdf").click();
    const save = dialog().getByRole("button", { name: "Speichern" });
    await expect.element(nameField()).toHaveFocus();
    await userEvent.keyboard("{Backspace}");
    await expect.element(nameField()).toHaveValue(".pdf");
    await expect.element(nameField()).toBeInvalid();
    await expect
      .element(nameField())
      .toHaveAccessibleDescription("Gib einen Dateinamen ein.");
    await userEvent.keyboard("{Enter}");
    await expect.element(save).toBeDisabled();
    await userEvent.keyboard("{Home}Rechnung{Enter}");
    await expect.element(edit("Rechnung.pdf")).toBeVisible();
  });
});

describe("a message that was not sent coming back (GEL-307)", () => {
  const list = () => page.getByRole("list", { name: "Anhänge" });
  beforeEach(() => {
    server.messageContext.mockReset();
    server.messageContext.mockResolvedValue({
      target_id: "m1",
      messages: [answered],
      before: "",
      after: "",
    });
    resetPendingMessages();
  });
  const reply = { ...replyTo(answered), excerpt: "Wer?" };

  it("puts its text below a newer one, with its files and its reply", async () => {
    const { field } = await renderComposer();
    await field.fill("Neuer");
    const attempt = unsent({
      content: "Älter",
      files: [picture("a.png")],
      reply,
      replyMention: false,
    });
    saveAttempt(attempt);
    handle.current!.takeBack(attempt);
    await expect.element(field).toHaveValue("Neuer\nÄlter");
    await expect.element(list().getByText("a.png")).toBeVisible();
    await expect.element(page.getByText(/^Antwort an Bea/)).toBeVisible();
    await expect.element(page.getByRole("switch")).not.toBeChecked();
    expect(usePendingMessages.getState().attempts).toEqual({});
  });

  it("drops the reply once the server says the original is gone", async () => {
    server.messageContext.mockRejectedValue(new ApiError("not_found", 404, ""));
    const { field } = await renderComposer();
    handle.current!.takeBack(unsent({ content: "Älter", reply }));
    await expect.element(field).toHaveValue("Älter");
    await vi.waitFor(() =>
      expect(server.messageContext).toHaveBeenCalledWith(
        `c${channel}`,
        "m1",
        expect.anything(),
      ),
    );
    await expect.element(page.getByText(/^Antwort an/)).not.toBeInTheDocument();
  });

  it("keeps a reply chosen since", async () => {
    setReplyTarget(`c${channel}`, {
      ...answered,
      id: "m2",
      author: { id: "u3", name: "Cem", avatar_url: null },
    });
    const { field } = await renderComposer();
    handle.current!.takeBack(unsent({ content: "Älter", reply }));
    await expect.element(field).toHaveValue("Älter");
    await expect.element(page.getByText(/^Antwort an Cem/)).toBeVisible();
  });

  it("stays where it is when its files have no room here", async () => {
    const { field } = await renderComposer();
    await userEvent.upload(
      document.querySelector("input[type=file]")!,
      Array.from({ length: 9 }, (_, n) => picture(`${n}.png`)),
    );
    await expect.element(list().getByRole("listitem")).toHaveLength(9);
    const attempt = unsent({
      content: "Älter",
      files: [picture("a.png"), picture("b.png")],
    });
    saveAttempt(attempt);
    handle.current!.takeBack(attempt);
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Sende oder entferne zuerst, was hier angehängt ist.");
    await expect.element(list().getByRole("listitem")).toHaveLength(9);
    await expect.element(field).toHaveValue("");
    expect(Object.keys(usePendingMessages.getState().attempts)).toEqual([
      attempt.id,
    ]);
  });
});

// GEL-210: what the shell's Strg+Alt+O, +G and +A open here.
describe("the composer's tools by shortcut", () => {
  const dialog = (name: string) => page.getByRole("group", { name });
  /** Clicks on a file input, which would open the file dialog. */
  function fileDialogs() {
    const opened = vi.fn();
    vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (
      this: HTMLInputElement,
    ) {
      if (this.type === "file") opened(this.accept);
    });
    return opened;
  }
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("opens the emoji picker and the GIF search", async () => {
    gifs.enabled = true;
    await renderComposer();
    openComposerTool("emoji");
    await expect.element(dialog("Emoji einfügen")).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(dialog("Emoji einfügen")).not.toBeInTheDocument();
    openComposerTool("gif");
    await expect.element(dialog("GIF senden")).toBeVisible();
  });

  it("opens the file dialog for any file, without the paperclip's menu", async () => {
    const opened = fileDialogs();
    await renderComposer();
    openComposerTool("attach");
    expect(opened.mock.calls).toEqual([[""]]);
    await expect.element(page.getByRole("menu")).not.toBeInTheDocument();
  });

  it("does nothing where the button is off or the composer is gone", async () => {
    const opened = fileDialogs();
    // No right to send files; the instance has GIFs switched off.
    const { screen } = await renderComposer(undefined, false);
    openComposerTool("attach");
    openComposerTool("gif");
    await frames();
    expect(opened).not.toHaveBeenCalled();
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
    await screen.unmount();
    openComposerTool("emoji");
    await frames();
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  });
});

it("holds a message with an @ until all members are there (GEL-1013)", async () => {
  const MIA = "11111111-1111-4111-8111-111111111111";
  const everyone = [
    { id: "u1", name: "Ada" },
    { id: MIA, name: "Mia" },
  ];
  const channelId = `c${channel}`;
  const pageWith = (members: MentionMembers) => (
    <MentionContext.Provider
      value={{
        members,
        mentionable: members,
        roles: [],
        channels: [],
        me: "u1",
        keywords: false,
      }}
    >
      <Page channelId={channelId} />
    </MentionContext.Provider>
  );
  const some = Object.assign(everyone.slice(0, 1), { partial: true });
  const screen = await render(pageWith(some));
  const field = screen.getByRole("combobox", {
    name: "Nachricht an #allgemein",
  });
  await frames();
  await field.fill("bin da");
  await userEvent.keyboard("{Enter}");
  expect(sent.mutate).toHaveBeenCalledOnce();
  await field.fill("danke @Mia!");
  await userEvent.keyboard("{Enter}");
  expect(sent.mutate).toHaveBeenCalledOnce();
  await screen.rerender(pageWith(everyone));
  await expect.poll(() => sent.mutate.mock.calls.length).toBe(2);
  expect(sent.mutate.mock.calls[1]![0]).toMatchObject({
    content: `danke <@${MIA}>!`,
  });
});

describe("a message with an @ while the member list is on its way (GEL-1054)", () => {
  const MIA = "11111111-1111-4111-8111-111111111111";
  const ada = { id: "u1", name: "Ada" };
  const lookUp = vi.fn<(text: string) => void>();
  /** The composer, whose people and answer for the draft `set` changes. */
  async function open(keywords = false) {
    lookUp.mockClear();
    const channelId = `c${channel}`;
    const pageWith = (
      state: Pick<MentionMembers, "overdue" | "named">,
      found: MentionMember[] = [],
    ) => {
      const members = Object.assign([ada, ...found], {
        partial: true as const,
        ...state,
      });
      return (
        <MentionContext.Provider
          value={{
            members,
            mentionable: members,
            roles: [],
            channels: [],
            me: "u1",
            keywords,
            lookUp,
          }}
        >
          <Page channelId={channelId} serverId="s1" />
        </MentionContext.Provider>
      );
    };
    const screen = await render(pageWith({}));
    const field = screen.getByRole("combobox", {
      name: "Nachricht an #allgemein",
    });
    await frames();
    return {
      screen,
      write: async (text: string) => {
        await field.fill(text);
        await userEvent.keyboard("{Enter}");
      },
      set: (...args: Parameters<typeof pageWith>) =>
        screen.rerender(pageWith(...args)),
    };
  }

  it("goes out with the person the server found", async () => {
    const { write, set } = await open();
    await write("danke @Mia!");
    expect(lookUp).toHaveBeenCalledExactlyOnceWith("danke @Mia!");
    expect(sent.mutate).not.toHaveBeenCalled();
    await set({ named: { text: "danke @Mia!", memberCount: 9000 } }, [
      { id: MIA, name: "Mia" },
    ]);
    await expect.poll(() => sent.mutate.mock.calls.length).toBe(1);
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
      content: `danke <@${MIA}>!`,
    });
  });

  it("goes out as typed only once the list and the question have failed", async () => {
    const { write, set } = await open();
    const text = "danke @Mia!";
    await write(text);
    await set({ named: { text, memberCount: null } });
    await frames();
    await set({ overdue: true });
    await frames();
    expect(sent.mutate).not.toHaveBeenCalled();
    await set({ overdue: true, named: { text, memberCount: null } });
    await expect.poll(() => sent.mutate.mock.calls.length).toBe(1);
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({ content: text });
  });

  it("goes out at once where the @ names nobody", async () => {
    const { write } = await open();
    await write("schreib an mia@example.org");
    expect(sent.mutate).toHaveBeenCalledOnce();
    expect(lookUp).not.toHaveBeenCalled();
  });

  it("asks before an @everyone with the size of the server", async () => {
    const { screen, write, set } = await open(true);
    await write("Hallo @everyone!");
    await set({ named: { text: "Hallo @everyone!", memberCount: 9001 } });
    await expect.element(screen.getByText(/9.?000/)).toBeVisible();
    expect(sent.mutate).not.toHaveBeenCalled();
  });
});
