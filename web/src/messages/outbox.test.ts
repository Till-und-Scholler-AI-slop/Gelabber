import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { storeSend, storedSends, type StoredSend } from "./outbox.ts";
import { stubLocalStorage } from "../storage.testing.ts";

let stored: Record<string, string> = {};
beforeEach(() => {
  stored = stubLocalStorage();
});
afterEach(() => vi.unstubAllGlobals());

describe("stored sends", () => {
  const send: StoredSend = {
    id: "tmp:a",
    channelId: "c",
    content: "leise",
    reply: { id: "o", deleted: true },
    replyMention: false,
    createdAt: 1,
    status: "queued",
    stage: "bind",
    retry: true,
    files: [],
  };

  it("keep whether a reply mentions the answered author (GEL-228)", () => {
    storeSend("u", send);
    expect(storedSends("u")).toEqual([send]);
  });

  it("read a reply stored before the switch as one that mentions", () => {
    const before: Partial<StoredSend> = { ...send };
    delete before.replyMention;
    stored[`gelabber:outbox:u:${encodeURIComponent(send.id)}`] =
      JSON.stringify(before);
    expect(storedSends("u")).toMatchObject([{ replyMention: true }]);
  });
});
