import { describe, expect, it } from "vitest";

import type { DirectMessage } from "../dms/types.ts";
import type { Badge } from "../messages/notifyLevel.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import {
  entryPresence,
  matchScore,
  rankEntries,
  switchEntries,
  switcherResults,
  type SwitchEntry,
} from "./quickSwitch.ts";

const created_at = "2026-09-13T00:00:00Z";
const channel = (id: string, kind: Channel["kind"] = "text"): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind,
  created_at,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
});
const server: ServerDetail = {
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  id: "s1",
  name: "Spieleabend",
  owner_id: "u1",
  created_at,
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [channel("allgemein"), channel("wohnzimmer", "voice")],
  members: [],
  roles: [],
  emoji: [],
};
const dm: DirectMessage = {
  id: "d1",
  kind: "dm",
  created_at,
  peer: { id: "u2", name: "Mia", avatar_url: null },
};

const none: Badge = { count: 0, dot: false };
const entry = (label: string, badge: Badge = none): SwitchEntry => ({
  id: label,
  kind: "text",
  label,
  detail: null,
  target: { kind: "channel", serverId: "s1", channelId: label },
  badge,
});

describe("quick switcher entries", () => {
  it("offers direct messages, channels and servers", () => {
    const entries = switchEntries({
      servers: [server],
      details: [server],
      dms: [dm],
      badges: new Map([["allgemein", { count: 2, dot: true }]]),
      current: undefined,
      unread: false,
      viewer: "me",
    });
    expect(entries.map((item) => item.id)).toEqual([
      "dm:d1",
      "channel:allgemein",
      "channel:wohnzimmer",
      "server:s1",
    ]);
    expect(entries[1]).toMatchObject({
      kind: "text",
      detail: "Spieleabend",
      badge: { count: 2, dot: true },
    });
    // The server sums up its channels.
    expect(entries[3]?.badge).toEqual({ count: 2, dot: true });
  });

  it("knows whose presence a direct message shows", () => {
    const entries = switchEntries({
      servers: [server],
      details: [server],
      dms: [dm],
      badges: new Map(),
      current: undefined,
      unread: false,
      viewer: "me",
    });
    expect(entries[0]).toMatchObject({ id: "dm:d1", peerId: "u2" });
    expect(entryPresence({ d1: { u2: "d" } }, entries[0]!)).toBe("d");
    expect(entryPresence({}, entries[0]!)).toBe("x");
    // A server's presence is not the direct message's.
    expect(entryPresence({ s1: { u2: "o" } }, entries[0]!)).toBe("x");
    expect(entryPresence({ s1: { u2: "o" } }, entries[1]!)).toBeNull();
  });

  it("leaves out the conversation open now", () => {
    const entries = switchEntries({
      servers: [server],
      details: [server],
      dms: [dm],
      badges: new Map(),
      current: "allgemein",
      unread: false,
      viewer: "me",
    });
    expect(entries.map((item) => item.id)).not.toContain("channel:allgemein");
  });

  it("lists a server whose channels are not loaded yet", () => {
    const entries = switchEntries({
      servers: [server],
      details: [],
      dms: [],
      badges: new Map(),
      current: undefined,
      unread: false,
      viewer: "me",
    });
    expect(entries.map((item) => item.id)).toEqual(["server:s1"]);
  });

  // GEL-225: after what is unread, before what is read; found by its words.
  it("offers marking everything read while something is unread", () => {
    const of = (unread: boolean) =>
      switchEntries({
        servers: [server],
        details: [server],
        dms: [dm],
        badges: new Map([["wohnzimmer", { count: 2, dot: true }]]),
        current: undefined,
        unread,
        viewer: "me",
      });
    expect(rankEntries(of(true), "").map((item) => item.label)).toEqual([
      "wohnzimmer",
      "Spieleabend",
      "Alles als gelesen markieren",
      "Mia",
      "allgemein",
    ]);
    expect(rankEntries(of(true), "gelesen")[0]).toMatchObject({
      kind: "action",
      target: { kind: "markEverythingRead" },
    });
    expect(of(false).map((item) => item.kind)).not.toContain("action");
  });
});

describe("quick switcher matching", () => {
  it("prefers the start of the name, then a word, then anywhere", () => {
    expect(matchScore("all", "allgemein")).toBe(4);
    expect(matchScore("abend", "Spiele abend")).toBe(3);
    expect(matchScore("gem", "allgemein")).toBe(2);
    expect(matchScore("agm", "allgemein")).toBe(1);
    expect(matchScore("xyz", "allgemein")).toBeNull();
  });

  it("ignores case, accents and a leading # or @", () => {
    expect(matchScore("#ALL", "allgemein")).toBe(4);
    expect(matchScore("@mia", "Mia")).toBe(4);
    expect(matchScore("kuche", "Küche")).toBe(4);
  });

  it("puts the best match first and unread ones first among equals", () => {
    const entries = [
      entry("allgemein"),
      entry("ankündigungen", { count: 0, dot: true }),
      entry("spiele-alle"),
    ];
    expect(rankEntries(entries, "a").map((item) => item.label)).toEqual([
      "ankündigungen",
      "allgemein",
      "spiele-alle",
    ]);
  });

  it("lists what is new first when nothing is typed", () => {
    const entries = [
      entry("ruhig"),
      entry("neu", { count: 0, dot: true }),
      entry("erwähnt", { count: 3, dot: true }),
    ];
    expect(rankEntries(entries, "").map((item) => item.label)).toEqual([
      "erwähnt",
      "neu",
      "ruhig",
    ]);
    expect(rankEntries(entries, "", 2)).toHaveLength(2);
  });
});

describe("an invite in the quick switcher", () => {
  const origin = "https://gelabber.example";
  const code = "wartungsraum";
  const results = (query: string, ...labels: string[]) =>
    switcherResults(
      labels.map((label) => entry(label)),
      query,
      origin,
    );

  it("leads with the way to it for a link of this instance", () => {
    const link = `${origin}/invite/${code}`;
    // A channel can be named anything, the link included.
    const [first, second] = results(link, link);
    expect(first).toMatchObject({
      label: "Einladung öffnen",
      target: { kind: "invite", code },
    });
    expect(second.label).toBe(link);
  });

  it("leads with a template link's page (GEL-142)", () => {
    const [first] = results(`${origin}/template/${code}`, "allgemein");
    expect(first).toMatchObject({
      label: "Vorlage öffnen",
      target: { kind: "template", code },
    });
  });

  it("puts a bare code after what is named like it", () => {
    expect(results(code, code, "allgemein").map((item) => item.kind)).toEqual([
      "text",
      "invite",
    ]);
    expect(results(code, "allgemein").map((item) => item.target)).toEqual([
      { kind: "invite", code },
    ]);
  });

  it("offers the browser for an invite of another instance", () => {
    const url = `https://other.example/invite/${code}`;
    expect(results(url, "allgemein")).toMatchObject([
      {
        label: "other.example im Browser öffnen",
        target: { kind: "foreignInvite", invite: { url } },
      },
    ]);
    expect(results("https://other.example/", "allgemein")).toEqual([]);
  });

  it("offers nothing for other words", () => {
    expect(results("allg", "allgemein").map((item) => item.label)).toEqual([
      "allgemein",
    ]);
    expect(results("", "allgemein")).toHaveLength(1);
  });
});
