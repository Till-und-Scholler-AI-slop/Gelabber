import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";

import {
  buildRows,
  channelOrder,
  foldRows,
  personalRows,
  pickChannel,
  pinnedEnd,
  sidebarRows,
} from "./rows.ts";
import type { Category, Channel, ServerDetail } from "./types.ts";

const server: ServerDetail = {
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
  name: "Team",
  owner_id: "u1",
  created_at: "2026-09-13T00:00:00Z",
  role: "owner",
  permissions: ["manage_server"],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [
    category("cat-text", "Textkanäle"),
    category("cat-empty", "Leer"),
    category("cat-voice", "Voice"),
  ],
  channels: [
    channel("loose", null, "loose", "text"),
    channel("allgemein", "cat-text", "allgemein", "text"),
    channel("lounge", "cat-voice", "Lounge", "voice"),
    channel("dev", "cat-text", "dev", "text"),
  ],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

function category(id: string, name: string): Category {
  return {
    id,
    server_id: "s1",
    name,
    created_at: "2026-09-13T00:00:00Z",
    limited: false,
    role_ids: [],
    send_limited: false,
    send_role_ids: [],
  };
}

function channel(
  id: string,
  category_id: string | null,
  name: string,
  kind: Channel["kind"],
): Channel {
  return {
    id,
    server_id: "s1",
    category_id,
    name,
    kind,
    created_at: "2026-09-13T00:00:00Z",
    limited: false,
    role_ids: [],
    user_limit: null,
    audio_quality: "standard",
    topic: null,
    content_warning: null,
  };
}

describe("sidebar rows", () => {
  it("lists uncategorised channels first, then categories with their channels", () => {
    const rows = buildRows(server).map((row) =>
      row.kind === "channel"
        ? `channel:${row.channel.id}`
        : row.kind === "category"
          ? `category:${row.category.id}`
          : `empty:${row.categoryId}`,
    );
    expect(rows).toEqual([
      "channel:loose",
      "category:cat-text",
      "channel:allgemein",
      "channel:dev",
      "category:cat-empty",
      "empty:cat-empty",
      "category:cat-voice",
      "channel:lounge",
    ]);
  });

  it("uses unique keys per row", () => {
    const keys = buildRows(server).map((row) => row.key);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it("picks the remembered channel, else the first text channel", () => {
    expect(pickChannel(server, "dev")?.id).toBe("dev");
    expect(pickChannel(server, "gone")?.id).toBe("loose");
    expect(pickChannel(server, undefined)?.id).toBe("loose");
    expect(
      pickChannel(
        { ...server, channels: [channel("v", null, "Voice only", "voice")] },
        undefined,
      )?.id,
    ).toBe("v");
    expect(pickChannel({ ...server, channels: [] }, undefined)).toBeUndefined();
  });
});

describe("sidebar order", () => {
  const withLooseVoice: ServerDetail = {
    ...server,
    channels: [channel("zocken", null, "Zocken", "voice"), ...server.channels],
  };

  it("groups uncategorised voice rooms under their own heading", () => {
    expect(
      sidebarRows(withLooseVoice).map((row) =>
        row.kind === "section" ? `section:${row.label}` : row.key,
      ),
    ).toEqual([
      "loose",
      "section:Sprachkanäle",
      "zocken",
      "cat-text",
      "allgemein",
      "dev",
      "cat-empty",
      "empty:cat-empty",
      "cat-voice",
      "lounge",
    ]);
  });

  it("lists the channels in that order", () => {
    expect(channelOrder(withLooseVoice).map((c) => c.id)).toEqual([
      "loose",
      "zocken",
      "allgemein",
      "dev",
      "lounge",
    ]);
  });

  it("puts them under a category of that name instead of a second heading", () => {
    const named: ServerDetail = {
      ...withLooseVoice,
      categories: [
        ...server.categories,
        category("cat-rooms", " sprachkanäle "),
        category("cat-rooms-2", "Sprachkanäle"),
      ],
      channels: [
        ...withLooseVoice.channels,
        channel("sofa", "cat-rooms", "Sofa", "voice"),
      ],
    };
    const rows = sidebarRows(named).map((row) =>
      row.kind === "section" ? `section:${row.label}` : row.key,
    );
    expect(rows).toEqual([
      "loose",
      "cat-text",
      "allgemein",
      "dev",
      "cat-empty",
      "empty:cat-empty",
      "cat-voice",
      "lounge",
      "cat-rooms",
      "zocken",
      "sofa",
      "cat-rooms-2",
      "empty:cat-rooms-2",
    ]);
    expect(channelOrder(named).map((c) => c.id)).toEqual([
      "loose",
      "allgemein",
      "dev",
      "lounge",
      "zocken",
      "sofa",
    ]);
  });

  it("drops the category's empty line once the rooms fill it", () => {
    const empty: ServerDetail = {
      ...withLooseVoice,
      categories: [category("cat-rooms", "Sprachkanäle")],
      channels: [channel("zocken", null, "Zocken", "voice")],
    };
    expect(sidebarRows(empty).map((row) => row.key)).toEqual([
      "cat-rooms",
      "zocken",
    ]);
  });

  describe("in either language", () => {
    afterEach(() => setLocale("de", { persist: false }));

    it("names the heading in the interface's language", () => {
      setLocale("en", { persist: false });
      expect(
        sidebarRows(withLooseVoice).flatMap((row) =>
          row.kind === "section" ? [row.label] : [],
        ),
      ).toEqual(["Voice channels"]);
    });

    it.each([
      ["de", "Voice channels"],
      ["en", "Sprachkanäle"],
      ["en", " voice CHANNELS "],
    ] as const)(
      "merges into a category named after it (%s, %j)",
      (locale, name) => {
        setLocale(locale, { persist: false });
        const named: ServerDetail = {
          ...withLooseVoice,
          categories: [category("cat-rooms", name)],
          channels: [channel("zocken", null, "Zocken", "voice")],
        };
        expect(sidebarRows(named).map((row) => row.key)).toEqual([
          "cat-rooms",
          "zocken",
        ]);
      },
    );
  });

  it("leaves of a folded category only the channels that stay (GEL-171)", () => {
    const named: ServerDetail = {
      ...withLooseVoice,
      categories: [
        category("cat-rooms", "Sprachkanäle"),
        category("cat-text", "Text"),
      ],
      channels: [
        channel("zocken", null, "Zocken", "voice"),
        channel("ruhe", "cat-rooms", "Ruhe", "voice"),
        channel("dev", "cat-text", "dev", "text"),
        channel("ops", "cat-text", "ops", "text"),
      ],
    };
    const keys = (collapsed: string[], stay: string[] = []) =>
      foldRows(sidebarRows(named), collapsed, new Set(stay)).map(
        (row) => row.key,
      );
    expect(keys(["cat-text"], ["ops"])).toEqual([
      "cat-rooms",
      "zocken",
      "ruhe",
      "cat-text",
      "ops",
    ]);
    // The uncategorised rooms listed in it fold with it.
    expect(keys(["cat-rooms"])).toEqual([
      "cat-rooms",
      "cat-text",
      "dev",
      "ops",
    ]);
    // The order behind shortcuts and lists keeps every channel.
    expect(channelOrder(named)).toHaveLength(4);
  });
});

describe("a member's own list (GEL-182)", () => {
  const lines = (of: ServerDetail, pinned: string[], hidden: string[] = []) =>
    personalRows(of, pinned, new Set(hidden)).map((row) =>
      row.kind === "channel"
        ? row.channel.name
        : row.kind === "category"
          ? `[${row.category.name}]`
          : row.kind === "section"
            ? `(${row.label})`
            : row.kind,
    );

  it("shows pinned channels at the top, in their order, and only there", () => {
    expect(lines(server, ["dev", "gone", "lounge"])).toEqual([
      "(Angeheftet)",
      "dev",
      "Lounge",
      "divider",
      "loose",
      "[Textkanäle]",
      "allgemein",
      "[Leer]",
      "empty",
      // Not "Leer": its channel is pinned.
      "[Voice]",
    ]);
    expect(lines(server, ["gone"])).toEqual(lines(server, []));
  });

  it("needs no line above a heading", () => {
    expect(lines(server, ["loose"]).slice(0, 3)).toEqual([
      "(Angeheftet)",
      "loose",
      "[Textkanäle]",
    ]);
  });

  it("leaves hidden channels out and keeps their category", () => {
    expect(lines(server, ["dev"], ["dev", "lounge"])).toEqual([
      "loose",
      "[Textkanäle]",
      "allgemein",
      "[Leer]",
      "empty",
      "[Voice]",
    ]);
  });

  it("drops the voice heading with its last channel", () => {
    const loose = {
      ...server,
      categories: [],
      channels: [
        channel("t", null, "t", "text"),
        channel("v", null, "v", "voice"),
      ],
    };
    expect(lines(loose, [])).toEqual(["t", "(Sprachkanäle)", "v"]);
    expect(lines(loose, [], ["v"])).toEqual(["t"]);
    expect(lines(loose, ["v"])).toEqual(["(Angeheftet)", "v", "divider", "t"]);
  });

  it("folds a category without its pinned channels", () => {
    const rows = personalRows(server, ["dev"], new Set());
    const folded = foldRows(rows, ["cat-text"], new Set());
    expect(
      folded.flatMap((row) =>
        row.kind === "channel" ? [row.channel.name] : [],
      ),
    ).toEqual(["dev", "loose", "Lounge"]);
  });

  it("knows where the pinned part ends", () => {
    const end = (pinned: string[]) =>
      pinnedEnd(personalRows(server, pinned, new Set()));
    expect(end([])).toBe(0);
    expect(end(["dev"])).toBe(3);
    expect(end(["dev", "loose"])).toBe(3);
  });
});
