// A picture just sent (GEL-1022): who reads along gets its thumbnail and not
// the original, and the sender keeps seeing the own copy until then.
import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const { PIXEL } = vi.hoisted(() => ({
  PIXEL:
    "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
}));
vi.mock("./api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api.ts")>()),
  attachmentUrl: (id: string) => `${PIXEL}#${id}-original`,
  thumbnailUrl: (id: string) => `${PIXEL}#${id}-thumbnail`,
}));

import { scopeGeneration } from "../auth/scope.ts";
import { signIn } from "../auth/session.testing.ts";
import { AttachmentList } from "../components/Attachments.tsx";
import { renderMessagePane } from "../components/messagePane.testing.tsx";
import {
  awaitThumbnails,
  THUMBNAIL_WAIT_MS,
  thumbnailsCame,
} from "./freshPictures.ts";
import { addPending, confirmPending, resetPendingMessages } from "./pending.ts";
import { applyChannelEvent } from "./queries.ts";
import { fakeRead } from "./readState.testing.ts";
import type { Attachment, Message } from "./types.ts";

const photo = (id: string, patch: Partial<Attachment> = {}): Attachment => ({
  id,
  filename: `${id}.jpg`,
  content_type: "image/jpeg",
  size: 3_600_000,
  width: 4000,
  height: 3000,
  ...patch,
});
const message = (attachments: Attachment[], revision = 1): Message => ({
  id: "m1",
  channel_id: "c1",
  author: { id: "u1", name: "Ada", avatar_url: null },
  content: "",
  created_at: "2026-12-30T08:00:00.000Z",
  edited_at: null,
  attachments,
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision,
});

/** Every picture address that was drawn from, in order. */
let drawn: string[];
let watcher: MutationObserver;
const note = (image: Element) => {
  const src = image.getAttribute("src")!;
  const name = src.startsWith("blob:") ? "own copy" : src.split("#")[1];
  if (name && drawn.at(-1) !== name) drawn.push(name);
};
beforeEach(() => {
  drawn = [];
  watcher = new MutationObserver((changes) => {
    for (const { target, addedNodes } of changes) {
      if (target instanceof HTMLImageElement) note(target);
      for (const node of addedNodes)
        if (node instanceof HTMLImageElement) note(node);
        else if (node instanceof Element)
          node.querySelectorAll("[data-picture] img").forEach(note);
    }
  });
  watcher.observe(document.body, {
    subtree: true,
    childList: true,
    attributeFilter: ["src"],
  });
});
afterEach(() => {
  watcher.disconnect();
  vi.useRealTimers();
});
const box = () => document.querySelector<HTMLElement>("[data-picture]")!;

describe("who reads along", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  });

  it("gets the original where no thumbnail comes, in the same box", async () => {
    const files = [photo("lost")];
    awaitThumbnails(message(files));
    await render(<AttachmentList attachments={files} />);
    const waiting = box().getBoundingClientRect();
    expect(waiting.height).toBeGreaterThan(100);
    vi.advanceTimersByTime(THUMBNAIL_WAIT_MS - 1);
    expect(drawn).toEqual([]);
    vi.advanceTimersByTime(1);
    await expect.poll(() => drawn).toEqual(["lost-original"]);
    expect(box().getBoundingClientRect()).toEqual(waiting);
  });

  it("waits on for the rest of several while thumbnails keep coming", async () => {
    const files = [photo("one"), photo("two")];
    awaitThumbnails(message(files));
    const { rerender } = await render(<AttachmentList attachments={files} />);
    vi.advanceTimersByTime(THUMBNAIL_WAIT_MS - 1);
    // The server starts with the last one.
    const half = [files[0]!, photo("two", { thumbnail: true })];
    thumbnailsCame(message(half));
    await rerender(<AttachmentList attachments={half} />);
    vi.advanceTimersByTime(THUMBNAIL_WAIT_MS - 1);
    await expect.poll(() => drawn).toEqual(["two-thumbnail"]);
    // Any other change of the message gives no more time.
    thumbnailsCame(message(half));
    vi.advanceTimersByTime(1);
    await expect.poll(() => drawn).toEqual(["two-thumbnail", "one-original"]);
  });

  it.each([
    ["small", photo("small", { size: 90_000 })],
    ["moving", photo("moving", { content_type: "image/gif", animated: true })],
  ])("does not wait for a picture that is %s", async (_, file) => {
    awaitThumbnails(message([file]));
    await render(<AttachmentList attachments={[file]} />);
    await expect.poll(() => drawn).toEqual([`${file.id}-original`]);
  });

  it("does not wait for a picture from the history", async () => {
    await render(<AttachmentList attachments={[photo("old")]} />);
    await expect.poll(() => drawn).toEqual(["old-original"]);
  });
});

describe("in the open channel", () => {
  let client: QueryClient;
  const live = (t: "c" | "e", sent: Message) =>
    applyChannelEvent(client, "u1", scopeGeneration(), {
      t,
      c: "c1",
      i: sent.id,
      d: sent,
      r: sent.revision,
    });

  beforeEach(async () => {
    const read = fakeRead({ membership_at: "2025-11-01T00:00:00Z" });
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL) => {
        const { pathname } = new URL(String(input), location.href);
        return Promise.resolve(
          Response.json(
            pathname === "/api/channels/c1/messages"
              ? {
                  messages: [
                    { ...message([]), id: "m0", content: "Wer war dabei?" },
                  ],
                  has_more: false,
                }
              : pathname === "/api/channels/c1/read"
                ? read
                : [],
          ),
        );
      }),
    );
    signIn("u1", "Ada");
    client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    await renderMessagePane({}, { client });
    await expect.element(page.getByText("Wer war dabei?")).toBeVisible();
  });
  afterEach(() => {
    resetPendingMessages();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("draws only the thumbnail of someone's new picture", async () => {
    live("c", message([photo("p")]));
    await expect.poll(box).not.toBeNull();
    live("e", message([photo("p", { thumbnail: true })], 2));
    await expect.poll(() => drawn).toEqual(["p-thumbnail"]);
  });

  it("keeps the sender's own copy until the thumbnail shows, then lets go of it", async () => {
    const revoke = vi.spyOn(URL, "revokeObjectURL");
    const pixel = Uint8Array.from(atob(PIXEL.split(",")[1]!), (char) =>
      char.charCodeAt(0),
    );
    const copy = URL.createObjectURL(new Blob([pixel], { type: "image/gif" }));
    addPending("c1", {
      ...message([photo("tmp:p", { preview_url: copy })]),
      id: "tmp:m1",
    });
    await expect.poll(() => drawn).toEqual(["own copy"]);
    const sent = message([photo("p")]);
    confirmPending("c1", "tmp:m1", sent);
    live("c", sent);
    await expect.poll(() => box().dataset.picture).toBe("p");
    expect(revoke).not.toHaveBeenCalledWith(copy);
    live("e", message([photo("p", { thumbnail: true })], 2));
    await expect.poll(() => drawn).toEqual(["own copy", "p-thumbnail"]);
    await expect.poll(() => revoke.mock.calls.flat()).toContain(copy);
  });
});
