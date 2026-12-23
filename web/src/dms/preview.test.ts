// GEL-279: what a conversation's row says below the name, and when its last
// message was written.

import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { Attachment, Message } from "../messages/types.ts";
import { lastMessageOf, lastMessageTime, rowPreview } from "./preview.ts";
import type { DirectMessage, LastMessage } from "./types.ts";

afterEach(() => setLocale("de", { persist: false }));

const ADA = "00000000-0000-4000-8000-00000000000a";
const JONAS = "00000000-0000-4000-8000-00000000000b";
const ZOE = "00000000-0000-4000-8000-00000000000c";
const viewer = { id: ADA, name: "Ada" };
const dm = (
  last?: Partial<LastMessage>,
  status_text?: string,
  status_emoji?: string,
): DirectMessage => ({
  id: "dm-1",
  kind: "dm",
  callable: true,
  created_at: "2026-12-01T00:00:00Z",
  peer: {
    id: JONAS,
    name: "Jonas",
    avatar_url: null,
    ...(status_text === undefined ? {} : { status_text }),
    ...(status_emoji === undefined ? {} : { status_emoji }),
  },
  ...(last
    ? {
        last_message: {
          id: "m-1",
          author_id: JONAS,
          excerpt: "",
          kind: "text",
          created_at: "2026-12-21T10:00:00Z",
          ...last,
        },
      }
    : {}),
});

describe("the second line of a DM row", () => {
  it("shows the last message as plain text, with mentions as names", () => {
    expect(
      rowPreview(
        dm({ excerpt: `**Hallo** <@${ADA}>, kennst du <@${ZOE}>?` }),
        viewer,
        true,
      ),
    ).toEqual({
      kind: "message",
      own: false,
      text: "Hallo @Ada, kennst du @Unbekannt?",
    });
  });

  it("marks the viewer's own message, but not a line of the server", () => {
    expect(
      rowPreview(dm({ author_id: ADA, excerpt: "bis gleich" }), viewer, true),
    ).toEqual({ kind: "message", own: true, text: "bis gleich" });
    expect(
      rowPreview(
        dm({ author_id: ADA, kind: "system", excerpt: "Umfrage beendet" }),
        viewer,
        true,
      ),
    ).toEqual({ kind: "message", own: false, text: "Umfrage beendet" });
  });

  it.each([
    ["image", "Bild"],
    ["file", "Datei"],
    ["gif", "GIF"],
    ["voice", "Sprachnachricht"],
    ["poll", "Umfrage"],
    ["forward", "Weitergeleitete Nachricht"],
  ] as const)("names a %s without text", (kind, word) => {
    expect(rowPreview(dm({ kind }), viewer, true)).toEqual({
      kind: "message",
      own: false,
      text: word,
    });
  });

  it("keeps the text of a picture with words, and a poll's question", () => {
    expect(
      rowPreview(dm({ kind: "image", excerpt: "Urlaub" }), viewer, true),
    ).toMatchObject({ text: "Urlaub" });
    expect(
      rowPreview(dm({ kind: "poll", excerpt: "Pizza?" }), viewer, true),
    ).toMatchObject({ text: "Umfrage: Pizza?" });
  });

  it("shows the peer's status without a message, or with previews off", () => {
    expect(rowPreview(dm(undefined, "Im Urlaub"), viewer, true)).toEqual({
      kind: "status",
      text: "Im Urlaub",
    });
    expect(
      rowPreview(dm({ excerpt: "geheim" }, "Im Urlaub"), viewer, false),
    ).toEqual({ kind: "status", text: "Im Urlaub" });
  });

  it("puts the status emoji before the status text, or shows it alone (GEL-111)", () => {
    expect(rowPreview(dm(undefined, "Im Urlaub", "🏖️"), viewer, true)).toEqual({
      kind: "status",
      text: "🏖️ Im Urlaub",
    });
    expect(rowPreview(dm(undefined, undefined, "🎧"), viewer, true)).toEqual({
      kind: "status",
      text: "🎧",
    });
  });

  it("shows nothing without a message or a status", () => {
    expect(rowPreview(dm(), viewer, true)).toEqual({ kind: "none" });
    expect(rowPreview(dm({ excerpt: "geheim" }), viewer, false)).toEqual({
      kind: "none",
    });
    expect(rowPreview(dm(undefined, "  "), viewer, true)).toEqual({
      kind: "none",
    });
  });

  it("falls back to the status for a kind without text this client does not know", () => {
    const future = dm({ kind: "sticker" as LastMessage["kind"] }, "Da");
    expect(rowPreview(future, viewer, true)).toEqual({
      kind: "status",
      text: "Da",
    });
  });
});

describe("the time of a DM row", () => {
  const now = new Date(2026, 11, 21, 18, 0);
  const at = (y: number, m: number, d: number, h = 14, min = 32) =>
    new Date(y, m, d, h, min).toISOString();

  it("says the time today, Gestern, the day this year and the year before", () => {
    expect(lastMessageTime(at(2026, 11, 21), now)).toBe("14:32");
    expect(lastMessageTime(at(2026, 11, 21, 0, 1), now)).toBe("00:01");
    expect(lastMessageTime(at(2026, 11, 20, 23, 59), now)).toBe("Gestern");
    expect(lastMessageTime(at(2026, 10, 12), now)).toBe("12.11.");
    expect(lastMessageTime(at(2025, 10, 12), now)).toBe("12.11.25");
  });

  it("finds yesterday across a month's and a year's end", () => {
    const newYear = new Date(2027, 0, 1, 9, 0);
    expect(lastMessageTime(at(2026, 11, 31), newYear)).toBe("Gestern");
    expect(lastMessageTime(at(2026, 11, 30), newYear)).toBe("30.12.26");
  });

  it("writes it the British way in English", () => {
    setLocale("en", { persist: false });
    expect(lastMessageTime(at(2026, 11, 21), now)).toBe("14:32");
    expect(lastMessageTime(at(2026, 11, 20), now)).toBe("Yesterday");
    expect(lastMessageTime(at(2026, 10, 12), now)).toBe("12/11");
    expect(lastMessageTime(at(2025, 10, 12), now)).toBe("12/11/25");
  });
});

describe("a live message as the row's last one", () => {
  const file = (content_type: string, extra: Partial<Attachment> = {}) =>
    ({
      id: `f-${content_type}`,
      filename: "x",
      content_type,
      size: 1,
      ...extra,
    }) as Attachment;
  const message = (part: Partial<Message>): Message => ({
    id: "m-9",
    channel_id: "dm-1",
    author: { id: JONAS, name: "Jonas", avatar_url: null },
    content: "",
    created_at: "2026-12-21T10:00:00Z",
    edited_at: null,
    attachments: [],
    reactions: [],
    mentions: [],
    mention_everyone: false,
    ...part,
  });

  it("takes the message on one line, spoilers masked, as the server cuts it", () => {
    expect(
      lastMessageOf(message({ content: `Hallo\n\nsag ||nichts|| <@${ADA}>` })),
    ).toEqual({
      id: "m-9",
      author_id: JONAS,
      excerpt: `Hallo sag ▒▒▒ <@${ADA}>`,
      kind: "text",
      created_at: "2026-12-21T10:00:00Z",
    });
    expect(lastMessageOf(message({ content: "a".repeat(120) })).excerpt).toBe(
      `${"a".repeat(100)}…`,
    );
  });

  it("names what it is, the most specific first", () => {
    const kind = (part: Partial<Message>) => lastMessageOf(message(part)).kind;
    const voice = file("audio/ogg", {
      voice: { duration_ms: 3000 } as Attachment["voice"],
    });
    const gif = { slug: "g", url: "https://g.test/a.gif", width: 1, height: 1 };
    const forward = { created_at: "2026-12-01T00:00:00Z" };
    expect(
      kind({
        system: { kind: "poll_ended", params: {} },
        poll: {} as Message["poll"],
      }),
    ).toBe("system");
    expect(kind({ poll: {} as Message["poll"], attachments: [voice] })).toBe(
      "poll",
    );
    expect(kind({ attachments: [file("image/png"), voice] })).toBe("voice");
    expect(kind({ gif: gif as Message["gif"], forward })).toBe("gif");
    expect(
      kind({ attachments: [file("application/pdf"), file("image/png")] }),
    ).toBe("image");
    expect(kind({ attachments: [file("application/pdf")], forward })).toBe(
      "file",
    );
    expect(kind({ content: "weiter", forward })).toBe("forward");
    expect(kind({ content: "hallo" })).toBe("text");
  });
});
