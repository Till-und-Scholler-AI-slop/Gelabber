import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "./client.ts";
import {
  isMemberJoin,
  isMessage,
  isPostCard,
  isReadState,
  isReadSync,
  isServerDetail,
  isUser,
  reportMalformed,
  resetMalformedReports,
  whole,
  wholeAuditPage,
  wholePage,
  wholePostPage,
  wholeRows,
} from "./wire.ts";

const message = {
  id: "m1",
  channel_id: "c1",
  author: { id: "u1", name: "Ada", avatar_url: null },
  content: "Hallo",
  created_at: "2026-11-27T18:00:00Z",
  edited_at: null,
  revision: 1,
  created_order: 1,
  attachments: [],
  reactions: [{ emoji: "👍", user_ids: ["u2"] }],
  mentions: [],
  mention_everyone: false,
};
const without = (value: object, key: string) =>
  Object.fromEntries(Object.entries(value).filter(([k]) => k !== key));

afterEach(() => {
  vi.restoreAllMocks();
  resetMalformedReports();
});

describe("what the server hands over", () => {
  it("takes a message only with every field its type promises", () => {
    expect(isMessage(message)).toBe(true);
    for (const key of [
      "mentions",
      "mention_everyone",
      "reactions",
      "attachments",
      "edited_at",
      "revision",
    ])
      expect(isMessage(without(message, key)), key).toBe(false);
    expect(isMessage({ ...message, reactions: [{ emoji: "👍" }] })).toBe(false);
  });

  it("takes a message with or without role mentions (GEL-107)", () => {
    expect(isMessage(message)).toBe(true);
    expect(isMessage({ ...message, mention_roles: ["r1"] })).toBe(true);
    expect(isMessage({ ...message, mention_roles: [1] })).toBe(false);
  });

  it("takes a poll and a line of the server whole or not at all (GEL-90)", () => {
    const poll = {
      answers: [{ text: "Pizza", votes: 1 }],
      multiple: false,
      voters: 1,
      ends_at: "2026-12-20T10:00:00Z",
      ended_at: null,
    };
    expect(isMessage({ ...message, poll })).toBe(true);
    expect(isMessage({ ...message, poll: { ...poll, mine: [0] } })).toBe(true);
    expect(isMessage({ ...message, poll: without(poll, "answers") })).toBe(
      false,
    );
    expect(isMessage({ ...message, system: { kind: "x", params: {} } })).toBe(
      true,
    );
    expect(isMessage({ ...message, system: { kind: "x" } })).toBe(false);
  });

  it("leaves an audit entry out whose person is not whole", () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const ada = { id: "u1", name: "Ada", avatar_url: null };
    const entry = (id: number, actor: unknown) => ({
      id,
      action: "member_kick",
      actor,
      user: null,
      target: null,
      changes: null,
      reason: null,
      created_at: "2026-11-27T18:00:00Z",
    });
    const entries = [
      entry(1, ada),
      entry(2, null),
      entry(3, without(ada, "name")),
      entry(4, "Ada"),
    ];
    expect(
      wholeAuditPage({ entries, next: null }).entries.map(({ id }) => id),
    ).toEqual([1, 2]);
  });

  it("leaves a malformed row out of a page and keeps the others", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const broken = { ...without(message, "mentions"), id: "m2" };
    const page = { messages: [message, broken], has_more: false };
    expect(wholePage(page).messages).toEqual([message]);
    // Told once per row, not on every refetch.
    wholePage(page);
    expect(warn).toHaveBeenCalledTimes(1);
    expect(() => wholePage({ messages: [message] })).toThrow(ApiError);
  });

  it("fails a single answer that is not whole", () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const detail = {
      default_notify_level: "all",
      afk_channel_id: null,
      afk_timeout_s: 900,
      system_channel_id: null,
      banner_url: null,
      description: "",
      role_choice: false,
      join_approval: false,
      join_request_prompt: null,
      join_message_required: false,
      needs_rules: false,
      rail_folder: null,
      stats_since: "2026-12-21T00:00:00Z",
      adult: false,
      adult_notice: false,
      accent: null,
      whiteboard: true,
      webhooks: true,
      id: "s1",
      name: "Wohnzimmer",
      owner_id: "u1",
      icon_url: null,
      created_at: "2026-01-01T00:00:00Z",
      role: "owner",
      permissions: [],
      member_permissions: [],
      blocked: false,
      timeout_until: null,
      waiting_until: null,
      joins_pause: null,
      categories: [],
      channels: [],
      members: [],
      roles: [],
      emoji: [],
      welcome: null,
      directory_join_mode: null,
      channel_notices: [],
      forums: true,
      rules: null,
    };
    expect(whole(detail, isServerDetail, "server detail")).toBe(detail);
    for (const [welcome, ok] of [
      [null, true],
      [{ text: "Hallo", updated_at: "2026-12-22T10:00:00Z" }, true],
      [{ text: "Hallo" }, false],
    ] as const)
      expect(isServerDetail({ ...detail, welcome })).toBe(ok);
    for (const [rules, ok] of [
      [null, true],
      [{ text: "Seid nett", required: true, version: 1 }, true],
      [{ text: "Seid nett", required: true }, false],
    ] as const)
      expect(isServerDetail({ ...detail, rules })).toBe(ok);
    // A v0.35 server sends none of these.
    const { whiteboard, webhooks, forums, ...later } = detail;
    expect([whiteboard, webhooks, forums]).toEqual([true, true, true]);
    expect(isServerDetail(later)).toBe(true);
    expect(() =>
      whole(without(detail, "roles"), isServerDetail, "server detail"),
    ).toThrow(ApiError);
    expect(
      isUser({
        id: "u1",
        email: "ada@example.test",
        name: "Ada",
        username: "ada",
        username_chosen: true,
        avatar_url: null,
        created_at: "2026-01-01T00:00:00Z",
      }),
    ).toBe(false);
  });

  it("drops read rows without their position", () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const row = {
      channel_id: "c1",
      server_id: null,
      read_message_id: null,
      read_at: null,
      read_order: null,
      membership_at: "2026-01-01T00:00:00Z",
      latest_order: 3,
      unread_count: 2,
      mention_count: 0,
    };
    expect(
      wholeRows([row, without(row, "membership_at")], isReadSync, "read sync"),
    ).toEqual([row]);
  });
  it("keeps a member's join source only in a shape its `via` allows (GEL-166)", () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const invite = {
      user_id: "u1",
      via: "invite",
      invite_code: "abc123",
      invited_by: { id: "u9", name: "Lena" },
    };
    const inviterGone = { ...invite, user_id: "u2", invited_by: null };
    const directory = {
      user_id: "u3",
      via: "directory",
      invite_code: null,
      invited_by: null,
    };
    expect(
      wholeRows(
        [
          invite,
          inviterGone,
          directory,
          { ...invite, invite_code: null },
          { ...directory, invite_code: "abc123" },
          { ...directory, via: "magic" },
        ],
        isMemberJoin,
        "member join",
      ),
    ).toEqual([invite, inviterGone, directory]);
  });
});

describe("a forum's posts (GEL-272)", () => {
  const post = {
    id: "p1",
    server_id: "s1",
    forum_id: "f1",
    title: "Wie viele Karten?",
    author: { id: "u1", name: "Ada", avatar_url: null },
    created_at: "2026-12-01T00:00:00Z",
    last_activity_at: "2026-12-01T00:00:00Z",
    first_message_id: null,
    excerpt: null,
    files: 0,
    tag_ids: ["t1"],
    reply_count: 3,
    pinned: false,
    closed: false,
    following: true,
    unread_count: 1,
  };

  it("takes a post only with every field its type promises", () => {
    expect(isPostCard(post)).toBe(true);
    for (const key of Object.keys(post))
      expect(isPostCard(without(post, key)), key).toBe(false);
  });

  it("leaves a malformed post out of a page and keeps the others", () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    vi.spyOn(console, "error").mockImplementation(() => {});
    expect(
      wholePostPage({ pinned: [], posts: [post, { id: "p2" }], next: "x" }),
    ).toEqual({ pinned: [], posts: [post], next: "x" });
    expect(() => wholePostPage({ posts: [post] })).toThrow();
  });
});

describe("paging past left-out rows", () => {
  it("goes on from the oldest row the server sent, even if none was kept", async () => {
    const { olderCursor } = await import("../messages/pages.ts");
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const broken = (id: string, created_at: string) => ({
      ...without(message, "mentions"),
      id,
      created_at,
    });
    const page = wholePage({
      messages: [
        broken("m1", "2026-11-27T18:00:00Z"),
        broken("m2", "2026-11-27T18:01:00Z"),
      ],
      has_more: true,
    });
    expect(page.messages).toEqual([]);
    expect(olderCursor(page)).toBe("2026-11-27T18:00:00Z|m1");
  });
});

describe("everything a server sends, filled in", () => {
  // One object per type with every field the backend's structs serialise,
  // optional ones included.
  it("takes a message with every optional part", () => {
    const full = {
      ...message,
      edited_at: "2026-11-27T18:05:00Z",
      nonce: "00000000-0000-4000-8000-000000000009",
      attachments: [
        {
          id: "a1",
          filename: "bild.png",
          content_type: "image/png",
          size: 2048,
          width: 640,
          height: 480,
          placeholder: "#336699",
          placeholder_version: 1,
          animated: true,
          thumbnail: true,
          description: "Ein Hund am Strand",
        },
        {
          id: "a2",
          filename: "Sprachnachricht.webm",
          content_type: "audio/webm",
          size: 2048,
          voice: { duration_ms: 42_000, waveform: "AAAA" },
        },
      ],
      reactions: [{ emoji: "❤️", user_ids: ["u2", "u3"] }],
      mentions: ["u2"],
      mention_everyone: true,
      mention_roles: ["r1"],
      gif: {
        provider: "klipy",
        slug: "dog",
        title: "Hund",
        width: 200,
        height: 150,
        url: "https://static.klipy.com/dog.webp",
        still: "https://static.klipy.com/dog.png",
      },
      reply: {
        id: "m0",
        deleted: false,
        author: { id: "u2", name: "Bea" },
        excerpt: "Wer kommt mit?",
        has_attachment: true,
        has_gif: true,
      },
      previews: [
        {
          url: "https://example.test/artikel",
          title: "Artikel",
          description: "Ein Text",
          site_name: "Example",
          image: { url: "/api/previews/p1", width: 1200, height: 630 },
          youtube_id: "dQw4w9WgXcQ",
        },
      ],
    };
    expect(isMessage(full)).toBe(true);
  });

  it("takes a server detail with roles, a limited channel and full members", () => {
    const full = {
      default_notify_level: "all",
      afk_channel_id: null,
      afk_timeout_s: 900,
      system_channel_id: null,
      banner_url: null,
      description: "",
      role_choice: false,
      join_approval: false,
      join_request_prompt: null,
      join_message_required: false,
      needs_rules: false,
      rail_folder: null,
      stats_since: "2026-12-21T00:00:00Z",
      adult: false,
      adult_notice: false,
      accent: null,
      whiteboard: true,
      webhooks: true,
      id: "s1",
      name: "Wohnzimmer",
      owner_id: "u1",
      icon_url: "/api/server-icons/s1",
      created_at: "2026-01-01T00:00:00Z",
      role: "member",
      permissions: ["send_messages", "join_voice"],
      member_permissions: ["send_messages"],
      blocked: true,
      timeout_until: null,
      waiting_until: null,
      joins_pause: null,
      categories: [
        {
          id: "k1",
          server_id: "s1",
          name: "Plaudern",
          created_at: "2026-01-01T00:00:00Z",
        },
      ],
      channels: [
        {
          id: "c1",
          server_id: "s1",
          category_id: "k1",
          name: "spiele",
          kind: "text",
          created_at: "2026-01-01T00:00:00Z",
          limited: true,
          role_ids: ["r1"],
          user_limit: null,
          audio_quality: "standard",
          topic: null,
          content_warning: null,
        },
      ],
      members: [
        {
          user_id: "u2",
          name: "Bea",
          username: "bea",
          avatar_url: "/api/avatars/u2",
          joined_at: "2026-01-02T00:00:00Z",
          deactivated: false,
          bot: false,
          status_text: "Im Urlaub",
          accent_color: "#336699",
          avatar_decoration: "ring",
          role: "member",
          role_ids: ["r1"],
        },
      ],
      roles: [
        {
          id: "r1",
          server_id: "s1",
          name: "Moderation",
          color: "blue",
          permissions: ["moderate_members"],
          position: 0,
          hoist: true,
          mentionable: true,
          self_assignable: false,
          description: null,
          created_at: "2026-01-01T00:00:00Z",
        },
      ],
      emoji: [],
      welcome: null,
      directory_join_mode: null,
      channel_notices: [],
      forums: true,
      rules: null,
    };
    expect(isServerDetail(full)).toBe(true);
    const banner = { banner_url: "/api/server-banners/s1/b", description: "" };
    expect(isServerDetail({ ...full, ...banner })).toBe(true);
    expect(isServerDetail({ ...full, description: null })).toBe(false);
    // The folder on the account's rail (GEL-192).
    for (const [folder, ok] of [
      [null, true],
      [{ id: "f1", name: null, color: null }, true],
      [{ id: "f1", name: "Spiele", color: "teal" }, true],
      [{ id: "f1", name: "Spiele" }, false],
      ["f1", false],
      [undefined, false],
    ])
      expect(isServerDetail({ ...full, rail_folder: folder })).toBe(ok);
    // The directory (GEL-168).
    for (const mode of [null, "open", "request"])
      expect(isServerDetail({ ...full, directory_join_mode: mode })).toBe(true);
    expect(isServerDetail({ ...full, directory_join_mode: "closed" })).toBe(
      false,
    );
    const emoji = {
      id: "e1",
      name: "party",
      url: "/api/server-emoji/s1/e1",
      uploader_id: null,
      created_at: "2026-12-19T10:00:00Z",
    };
    expect(isServerDetail({ ...full, emoji: [emoji] })).toBe(true);
    expect(isServerDetail({ ...full, emoji: [{ ...emoji, url: null }] })).toBe(
      false,
    );
  });

  it("takes a read row with its settings and an account with its card", () => {
    expect(
      isReadState({
        channel_id: "c1",
        server_id: "s1",
        read_message_id: "m1",
        read_at: "2026-11-27T18:00:00Z",
        read_order: 41,
        membership_at: "2026-01-02T00:00:00Z",
        latest_order: 44,
        unread_count: 3,
        mention_count: 1,
        suppress_everyone: false,
        content_hidden: false,
        level: "mentions",
        muted: true,
        muted_until: "2026-11-28T08:00:00Z",
      }),
    ).toBe(true);
    expect(
      isUser({
        id: "u1",
        email: "ada@example.test",
        name: "Ada",
        username: "ada",
        username_chosen: true,
        avatar_url: "/api/avatars/u1",
        created_at: "2026-01-01T00:00:00Z",
        bio: "Hallo",
        pronouns: "sie/ihr",
        status_text: "Da",
        accent_color: "#336699",
        banner_color: "#112233",
        banner_url: "/api/banners/u1",
        avatar_decoration: "stars",
        locale: "en",
      }),
    ).toBe(true);
  });
});

describe("telling what was left out", () => {
  it("tells once per message, whether it came by REST or by the gateway", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const broken = without(message, "mentions");
    wholeRows([broken], isMessage, "message");
    reportMalformed("message event", broken);
    expect(warn).toHaveBeenCalledTimes(1);
  });
});
