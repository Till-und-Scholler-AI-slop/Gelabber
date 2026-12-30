import { afterEach, describe, expect, it, vi } from "vitest";

import {
  addPending,
  confirmPending,
  displayPending,
  localCopy,
  releaseCopy,
  removePending,
  resetPendingMessages,
  usePendingMessages,
} from "./pending.ts";
import type { Message } from "./types.ts";

function row(id: string, preview?: string): Message {
  return {
    id,
    channel_id: "c",
    author: { id: "a", name: "Ada", avatar_url: null },
    content: id,
    created_at: "2026-09-28T00:00:00Z",
    edited_at: null,
    reactions: [],
    mentions: [],
    mention_everyone: false,
    attachments: [
      {
        id: `${id}-file`,
        filename: "a.png",
        content_type: "image/png",
        size: 1,
        preview_url: preview,
      },
    ],
  };
}
const rows = () => usePendingMessages.getState().byChannel.c ?? [];
afterEach(() => {
  resetPendingMessages();
  vi.restoreAllMocks();
});

describe("pending overlay lifetime", () => {
  it("releases a confirmed send whose channel is not shown and revokes its preview", () => {
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
    addPending("c", row("tmp:image", "blob:image"));
    confirmPending("c", "tmp:image", row("server"));
    expect(rows()).toEqual([]);
    expect(revoke).toHaveBeenCalledWith("blob:image");
  });

  it("keeps a confirmed row while shown and releases it on leaving", () => {
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
    const hide = displayPending("c");
    addPending("c", row("tmp:image", "blob:image"));
    addPending("c", row("tmp:failed", "blob:failed"));
    confirmPending("c", "tmp:image", row("server"));
    expect(rows().map((m) => m.id)).toEqual(["server", "tmp:failed"]);
    expect(revoke).not.toHaveBeenCalled();
    hide();
    // The unconfirmed row still belongs to a recoverable attempt.
    expect(rows().map((m) => m.id)).toEqual(["tmp:failed"]);
    expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:image");
  });
});

// The page's row has no preview of its own: it asks for the sender's copy.
describe("the sender's copy of a sent picture (GEL-1022)", () => {
  const send = () => {
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
    const hide = displayPending("c");
    addPending("c", row("tmp:image", "blob:image"));
    confirmPending("c", "tmp:image", row("server"));
    // The page has the message now.
    removePending("c", "server");
    expect(localCopy("server-file")).toBe("blob:image");
    expect(revoke).not.toHaveBeenCalled();
    return { revoke, hide };
  };
  afterEach(() => vi.useRealTimers());

  it.each<[string, (hide: () => void) => void]>([
    ["once its thumbnail shows", () => releaseCopy("server-file")],
    ["on leaving the channel", (hide) => hide()],
    ["on signing out", () => resetPendingMessages()],
  ])("is released %s, once", (_, end) => {
    const { revoke, hide } = send();
    end(hide);
    expect(localCopy("server-file")).toBeUndefined();
    hide();
    resetPendingMessages();
    expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:image");
  });

  it("stays as long as the page has not taken the message over", () => {
    vi.useFakeTimers();
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
    const hide = displayPending("c");
    addPending("c", row("tmp:image", "blob:image"));
    confirmPending("c", "tmp:image", row("server"));
    vi.advanceTimersByTime(60_000);
    expect(revoke).not.toHaveBeenCalled();
    removePending("c", "server");
    hide();
    expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:image");
  });

  it("is released after a minute where no thumbnail comes", () => {
    vi.useFakeTimers();
    const { revoke, hide } = send();
    vi.advanceTimersByTime(60_000);
    expect(localCopy("server-file")).toBeUndefined();
    expect(revoke).toHaveBeenCalledExactlyOnceWith("blob:image");
    hide();
  });
});
