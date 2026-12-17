import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { storeSend, storedSends, type StoredSend } from "./outbox.ts";

let stored: Record<string, string> = {};
beforeEach(() => {
  stored = {};
  vi.stubGlobal(
    "localStorage",
    new Proxy(
      {
        getItem: (key: string) => stored[key] ?? null,
        setItem: (key: string, value: string) => {
          stored[key] = value;
        },
        removeItem: (key: string) => {
          delete stored[key];
        },
      },
      {
        ownKeys: () => Object.keys(stored),
        getOwnPropertyDescriptor: () => ({
          enumerable: true,
          configurable: true,
        }),
      },
    ),
  );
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
