// What a finger held on or tapped at a part of a message does (GEL-343). The
// fingers are pointer events; smoke-phone-layout.mjs has the browser's own.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: () => new Promise(() => {}),
}));

import "../index.css";
import "./chat.css";
import { useSession } from "../auth/store.ts";
import { gifMediaUrl } from "../gifs/api.ts";
import { bindDraftAccount } from "../messages/drafts.ts";
import type { Message } from "../messages/types.ts";
import { MessageRow } from "./MessageRow.tsx";
import { useToasts } from "./toasts.ts";
import { finger } from "./touch.testing.ts";

const message: Message = {
  id: "m1",
  channel_id: "c1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: "Nimm `npm test`, siehe https://a.example/rules",
  created_at: "2026-11-27T18:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
};
const PIXEL =
  "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";
const withPicture: Partial<Message> = {
  content: "",
  attachments: [
    {
      id: "a1",
      filename: "Strand.JPEG",
      content_type: "image/jpeg",
      size: 1000,
      width: 400,
      height: 300,
      preview_url: PIXEL,
    },
  ],
};

let writeText: ReturnType<typeof vi.fn>;
let share: ReturnType<typeof vi.fn<(data: ShareData) => Promise<void>>>;
let canShare: ReturnType<typeof vi.fn<(data?: ShareData) => boolean>>;
beforeEach(async () => {
  await page.viewport(390, 700);
  bindDraftAccount(null);
  useToasts.setState({ toasts: [] });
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
  writeText = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  // Chromium has neither on every system.
  share = vi.fn(async () => {});
  canShare = vi.fn(() => true);
  Object.defineProperty(navigator, "share", {
    configurable: true,
    value: share,
  });
  Object.defineProperty(navigator, "canShare", {
    configurable: true,
    value: canShare,
  });
});
afterEach(async () => {
  vi.restoreAllMocks();
  Reflect.deleteProperty(navigator, "share");
  Reflect.deleteProperty(navigator, "canShare");
  await page.viewport(1280, 800);
});

async function renderRow(shown: Partial<Message> = {}) {
  const screen = await render(
    <QueryClientProvider client={new QueryClient()}>
      <MessageRow
        message={{ ...message, ...shown }}
        continued={false}
        mine={false}
        canSend
        canReact
        canDelete={false}
        onEdit={() => {}}
        onDelete={() => {}}
      />
    </QueryClientProvider>,
  );
  return screen;
}

const menu = page.getByRole("menu", { name: "Nachricht von Bea" });
const entry = (name: string) =>
  menu.getByRole("menuitem", { name, exact: true });
const entries = () =>
  menu
    .getByRole("menuitem")
    .elements()
    .map((item) => item.textContent)
    .filter((text) => !/^\p{Extended_Pictographic}|^$/u.test(text ?? ""));

/** Held until the menu is open. Lifted, the finger clicks nothing. */
async function hold(target: Element) {
  // An earlier one has to be gone, not on its way out.
  await expect.element(menu).not.toBeInTheDocument();
  const touch = finger(target);
  touch.down();
  await expect.element(menu).toBeVisible();
  touch.up();
}
/** The events of one tap, with the click that the browser adds. */
function tap(target: Element, pointerType = "touch") {
  const touch = finger(target);
  touch.down({ pointerType });
  touch.up();
  (target as HTMLElement).click();
}
const toasts = () => useToasts.getState().toasts.map((toast) => toast.message);

describe("a finger held on a link", () => {
  it("copies its address", async () => {
    const screen = await renderRow();
    await hold(screen.getByRole("link").element());
    await expect
      .element(menu.getByText("https://a.example/rules"))
      .toBeVisible();
    expect(entries().slice(0, 3)).toEqual([
      "Link kopieren",
      "Link öffnen",
      "Antworten",
    ]);
    await userEvent.click(entry("Link kopieren"));
    expect(writeText).toHaveBeenCalledExactlyOnceWith(
      "https://a.example/rules",
    );
    await expect.poll(toasts).toEqual(["Link kopiert."]);
  });

  it("opens a link of this instance at once", async () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const own = `${location.origin}/api/version`;
    const screen = await renderRow({ content: own });
    await hold(screen.getByRole("link").element());
    await userEvent.click(entry("Link öffnen"));
    expect(open).toHaveBeenCalledExactlyOnceWith(
      own,
      "_blank",
      "noopener,noreferrer",
    );
  });

  it("offers nothing more beside the link", async () => {
    const screen = await renderRow();
    await hold(screen.getByText("npm test").element());
    expect(entries()[0]).toBe("Antworten");
  });
});

describe("a finger held on a picture", () => {
  const picture = (blob = new Blob(["x"], { type: "image/jpeg" })) =>
    vi
      .spyOn(window, "fetch")
      .mockImplementation(async () => new Response(blob));
  const sharedFile = (call: number) => share.mock.calls[call][0].files?.[0];

  it("shares the file, not its address, which only members can open", async () => {
    picture();
    const screen = await renderRow(withPicture);
    await hold(screen.getByRole("link").element());
    expect(entries()).toEqual(
      [
        "Bild kopieren",
        "Link kopieren",
        "Original öffnen",
        "Bild speichern",
        "Teilen…",
        "Antworten",
      ].concat(entries().slice(6)),
    );
    await userEvent.click(entry("Teilen…"));
    await expect.element(menu).not.toBeInTheDocument();
    expect(share).toHaveBeenCalledOnce();
    expect(Object.keys(share.mock.calls[0][0])).toEqual(["files"]);
    expect(sharedFile(0)).toMatchObject({
      name: "Strand.JPEG",
      type: "image/jpeg",
    });
  });

  it("says that it loads, and shares the loaded file by a second tap when the first is too old", async () => {
    let load!: (response: Response) => void;
    const fetched = vi
      .spyOn(window, "fetch")
      .mockReturnValue(new Promise((resolve) => (load = resolve)));
    share.mockRejectedValueOnce(new DOMException("", "NotAllowedError"));
    const screen = await renderRow(withPicture);
    await hold(screen.getByRole("link").element());
    await userEvent.click(entry("Teilen…"));
    await expect.element(entry("Bild wird geladen…")).toBeVisible();
    load(new Response(new Blob(["x"], { type: "image/jpeg" })));
    await userEvent.click(entry("Zum Teilen noch einmal tippen"));
    await expect.element(menu).not.toBeInTheDocument();
    expect(fetched).toHaveBeenCalledOnce();
    expect(share).toHaveBeenCalledTimes(2);
    expect(sharedFile(1)).toBe(sharedFile(0));
    expect(toasts()).toEqual([]);
  });

  it("says when the picture cannot be shared", async () => {
    vi.spyOn(window, "fetch").mockResolvedValue(
      new Response(null, { status: 404 }),
    );
    const screen = await renderRow(withPicture);
    await hold(screen.getByRole("link").element());
    await userEvent.click(entry("Teilen…"));
    await expect
      .poll(toasts)
      .toEqual(["Das Bild konnte nicht geteilt werden."]);
    expect(share).not.toHaveBeenCalled();
  });

  it("shares nothing once its menu was closed while it loaded", async () => {
    let signal: AbortSignal | null | undefined;
    let load!: (response: Response) => void;
    vi.spyOn(window, "fetch").mockImplementation((_, init) => {
      signal = init?.signal;
      return new Promise((resolve) => (load = resolve));
    });
    const screen = await renderRow(withPicture);
    await hold(screen.getByRole("link").element());
    await userEvent.click(entry("Teilen…"));
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => signal?.aborted).toBe(true);
    load(new Response(new Blob(["x"], { type: "image/jpeg" })));
    await new Promise((resolve) => setTimeout(resolve));
    expect(share).not.toHaveBeenCalled();
  });

  it("offers no sharing where the browser shares no files", async () => {
    canShare.mockReturnValue(false);
    const screen = await renderRow(withPicture);
    await hold(screen.getByRole("link").element());
    await expect.element(entry("Bild speichern")).toBeVisible();
    await expect.element(entry("Teilen…")).not.toBeInTheDocument();
  });

  const gif = {
    provider: "klipy",
    slug: "hallo",
    title: "Hallo",
    width: 200,
    height: 100,
    url: "https://static.klipy.example/hallo.webp",
    still: null,
  };

  it("copies a GIF's address and shares it as a file with a picture's ending", async () => {
    const fetched = picture(new Blob(["x"], { type: "image/webp" }));
    const screen = await renderRow({ content: "", gif });
    const button = screen.getByRole("button", { name: /Animation/ });
    await hold(button.element());
    expect(entries().slice(0, 5)).toEqual([
      "Bild kopieren",
      "Link kopieren",
      "Bild speichern",
      "Teilen…",
      "Antworten",
    ]);
    await userEvent.click(entry("Link kopieren"));
    expect(writeText).toHaveBeenCalledExactlyOnceWith(gif.url);
    await hold(button.element());
    await userEvent.click(entry("Teilen…"));
    await expect.poll(() => share.mock.calls.length).toBe(1);
    expect(fetched.mock.lastCall?.[0]).toBe(gifMediaUrl(gif.url));
    expect(sharedFile(0)?.name).toBe("Hallo.webp");
  });

  it("shares a GIF's address where the browser shares no files", async () => {
    canShare.mockReturnValue(false);
    const screen = await renderRow({ content: "", gif });
    await hold(screen.getByRole("button", { name: /Animation/ }).element());
    await userEvent.click(entry("Teilen…"));
    expect(share).toHaveBeenCalledExactlyOnceWith({ url: gif.url });
  });

  it("offers a link preview's picture and then its link", async () => {
    const screen = await renderRow({
      content: "https://a.example/rules",
      previews: [
        {
          url: "https://a.example/rules",
          title: "Regeln",
          image: { url: "/api/previews/p/i", width: 800, height: 400 },
        },
      ],
    });
    await hold(screen.getByRole("button", { name: /vergrößern/ }).element());
    expect(entries().slice(0, 6)).toEqual([
      "Bild kopieren",
      "Bild speichern",
      "Teilen…",
      "Link kopieren",
      "Link öffnen",
      "Antworten",
    ]);
    await userEvent.click(entry("Link kopieren"));
    expect(writeText).toHaveBeenCalledExactlyOnceWith(
      "https://a.example/rules",
    );
  });
});

describe("a tap on the time", () => {
  const date = page.getByRole("dialog", { name: "Datum und Uhrzeit" });
  const time = (screen: Awaited<ReturnType<typeof renderRow>>) =>
    screen.container.querySelector("time")!;

  it("shows the full date until the next tap", async () => {
    const screen = await renderRow();
    tap(time(screen));
    await expect
      .element(date.getByText(/^Freitag, 27\. November 2026/))
      .toBeVisible();
    finger(screen.container).down();
    await expect.element(date).not.toBeInTheDocument();
    tap(time(screen));
    await expect.element(date).toBeVisible();
    tap(date.getByText(/^Freitag/).element());
    await expect.element(date).not.toBeInTheDocument();
  });

  it("does nothing by the mouse, which has the tooltip", async () => {
    const screen = await renderRow();
    tap(time(screen), "mouse");
    await expect
      .element(time(screen))
      .toHaveAttribute("title", expect.stringContaining("27. November 2026"));
    await expect.element(date).not.toBeInTheDocument();
  });
});

it("a double tap reacts on the text, not on the time or on inline code", async () => {
  const vibrate = vi.fn(() => true);
  vi.spyOn(navigator, "vibrate").mockImplementation(vibrate);
  const screen = await renderRow();
  const twice = (target: Element) => {
    for (let n = 0; n < 2; n++) {
      const touch = finger(target);
      touch.down();
      touch.up();
    }
  };
  twice(screen.container.querySelector("time")!);
  twice(screen.getByText("npm test").element());
  expect(vibrate).not.toHaveBeenCalled();
  twice(screen.container.querySelector(".lr-message-text")!);
  expect(vibrate).toHaveBeenCalledOnce();
});
