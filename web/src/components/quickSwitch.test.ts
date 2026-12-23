import { afterEach, describe, expect, it } from "vitest";

import { dmCandidates } from "../dms/people.ts";
import type { DirectMessage } from "../dms/types.ts";
import type { Friend } from "../friends/types.ts";
import { setLocale } from "../i18n/locale.ts";
import type { Badge } from "../messages/notifyLevel.ts";
import type { Channel, Member, ServerDetail } from "../servers/types.ts";
import {
  entryPresence,
  matchScore,
  personEntries,
  rankEntries,
  settingEntries,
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
  topic: null,
  content_warning: null,
});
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
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};
const dm: DirectMessage = {
  id: "d1",
  kind: "dm",
  callable: true,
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

  // GEL-272
  it("offers the forums and the posts the user follows, the last active first", () => {
    const forum = channel("hilfe", "forum");
    const row = (channel_id: string, latest_order: number) => ({
      channel_id,
      server_id: "s1",
      read_message_id: null,
      read_at: null,
      read_order: null,
      membership_at: created_at,
      latest_order,
      unread_count: 0,
      mention_count: 0,
      level: "all" as const,
      muted: false,
      muted_until: null,
      suppress_everyone: false,
      content_hidden: false,
      forum_id: "hilfe",
      title: `Frage ${channel_id}`,
      following: true,
    });
    const entries = switchEntries({
      servers: [server],
      details: [{ ...server, channels: [forum] }],
      dms: [],
      badges: new Map([["neu", { count: 1, dot: true }]]),
      current: "offen",
      unread: false,
      viewer: "me",
      reads: [
        { ...row("ohne", 0), title: "" },
        row("alt", 1),
        row("neu", 9),
        row("offen", 5),
      ],
    });
    expect(
      entries.map(({ kind, label, detail }) => [kind, label, detail]),
    ).toEqual([
      ["post", "Frage neu", "hilfe"],
      ["post", "Frage alt", "hilfe"],
      ["post", "hilfe", "hilfe"],
      ["forum", "hilfe", "Spieleabend"],
      ["server", "Spieleabend", "Server"],
    ]);
    expect(entries[0]).toMatchObject({
      target: { kind: "channel", serverId: "s1", channelId: "neu" },
      badge: { count: 1, dot: true },
    });
    expect(
      switcherResults(entries, "#", [], "https://chat.test").map(
        ({ kind }) => kind,
      ),
    ).toEqual(expect.arrayContaining(["forum", "post"]));

    // A content warning not confirmed yet hides what the titles say.
    const warned = switchEntries({
      servers: [server],
      details: [
        {
          ...server,
          channels: [{ ...forum, content_warning: "spoiler" }],
          channel_notices: ["hilfe"],
        },
      ],
      dms: [],
      badges: new Map(),
      current: undefined,
      unread: false,
      viewer: "me",
      reads: [row("neu", 9)],
    });
    expect(warned[0]).toMatchObject({ kind: "post", label: "hilfe" });
    expect(JSON.stringify(warned)).not.toContain("Frage neu");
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

  it("leaves out the server whose overview is open", () => {
    const entries = switchEntries({
      servers: [server],
      details: [server],
      dms: [dm],
      badges: new Map([["allgemein", { count: 2, dot: true }]]),
      current: "s1",
      unread: true,
      viewer: "me",
    });
    expect(entries.map((item) => item.id)).toEqual([
      "action:markEverythingRead",
      "dm:d1",
      "channel:allgemein",
      "channel:wohnzimmer",
    ]);
  });

  // GEL-225: after what is unread (GEL-734); found by its words.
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
    const listed = (query: string) =>
      switcherResults(of(true), query, [], "https://gelabber.example");
    expect(listed("").map((item) => item.label)).toEqual([
      "wohnzimmer",
      "Spieleabend",
      "Alles als gelesen markieren",
      "Mia",
      "allgemein",
    ]);
    expect(listed("gelesen")[0]).toMatchObject({
      kind: "action",
      target: { kind: "markEverythingRead" },
    });
    for (const prefix of ["#", "!", "*", "@"])
      expect(listed(prefix).map((item) => item.kind)).not.toContain("action");
    expect(of(false).map((item) => item.kind)).not.toContain("action");
  });
});

// GEL-734: Strg+K and Enter go somewhere, they do not mark everything read.
describe("the first entry of the quick switcher", () => {
  const list = (
    unread: readonly string[],
    current?: string,
    recent: readonly string[] = [],
  ) =>
    switcherResults(
      switchEntries({
        servers: [server],
        details: [server],
        dms: [dm],
        badges: new Map(unread.map((id) => [id, { count: 0, dot: true }])),
        current,
        unread: true,
        viewer: "me",
      }),
      "",
      recent,
      "https://gelabber.example",
    ).map((item) => item.label);

  it("is the unread place", () => {
    expect(list(["wohnzimmer"], undefined, ["d1"])).toEqual([
      "wohnzimmer",
      "Spieleabend",
      "Alles als gelesen markieren",
      "Mia",
      "allgemein",
    ]);
  });

  it("is the last place when only the open one is unread", () => {
    expect(list(["allgemein"], "allgemein", ["allgemein", "d1"])).toEqual([
      "Mia",
      "Alles als gelesen markieren",
      "wohnzimmer",
      "Spieleabend",
    ]);
  });

  it("is a place when only muted ones are unread and none was visited", () => {
    expect(list([])).toEqual([
      "Mia",
      "Alles als gelesen markieren",
      "allgemein",
      "wohnzimmer",
      "Spieleabend",
    ]);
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

// GEL-196.
describe("recent places in the quick switcher", () => {
  const list = (
    entries: readonly SwitchEntry[],
    recent: readonly string[],
    query = "",
  ) =>
    switcherResults(entries, query, recent, "https://gelabber.example").map(
      (item) => item.label,
    );
  const action: SwitchEntry = {
    ...entry("Alles als gelesen markieren"),
    kind: "action",
    target: { kind: "markEverythingRead" },
  };

  it("lead when nothing is unread, the last one first, then the rest", () => {
    const entries = ["a", "b", "c", "d"].map((label) => entry(label));
    expect(list(entries, ["d", "gone", "b"])).toEqual(["d", "b", "a", "c"]);
  });

  it("follow what is unread, which is listed once", () => {
    const entries = [
      action,
      entry("a"),
      entry("b", { count: 0, dot: true }),
      entry("c"),
      entry("d", { count: 1, dot: true }),
    ];
    expect(list(entries, ["b", "c"])).toEqual([
      "d",
      "b",
      "Alles als gelesen markieren",
      "c",
      "a",
    ]);
  });

  it("lead when only muted places have something unread", () => {
    expect(list([action, entry("a"), entry("b")], ["b"])).toEqual([
      "b",
      "Alles als gelesen markieren",
      "a",
    ]);
  });

  it("leave the action in the list however much is unread", () => {
    const unread = Array.from({ length: 60 }, (_, n) =>
      entry(`c${n}`, { count: 0, dot: true }),
    );
    const listed = list([action, ...unread], []);
    expect(listed).toHaveLength(50);
    expect(listed.at(-1)).toBe("Alles als gelesen markieren");
  });

  it("are at most eight", () => {
    const labels = Array.from({ length: 10 }, (_, n) => `c${n}`);
    const newestFirst = [...labels].reverse();
    expect(
      list(
        labels.map((label) => entry(label)),
        newestFirst,
      ),
    ).toEqual([...newestFirst.slice(0, 8), "c0", "c1"]);
  });

  it("do not change what a typed word finds first", () => {
    expect(list([entry("spiele"), entry("sport")], ["sport"], "sp")).toEqual([
      "spiele",
      "sport",
    ]);
  });
});

describe("a prefix in the quick switcher", () => {
  const entries: SwitchEntry[] = [
    { ...entry("Musikfreunde"), kind: "dm" },
    entry("musik"),
    entry("ankündigungen", { count: 0, dot: true }),
    entry("spiele"),
    { ...entry("Musikzimmer"), kind: "voice" },
    { ...entry("Musikverein"), kind: "server" },
  ];
  const list = (query: string, recent: readonly string[] = []) =>
    switcherResults(entries, query, recent, "https://gelabber.example").map(
      (item) => item.label,
    );

  it("narrows the results to its kind", () => {
    expect(list("#mus")).toEqual(["musik"]);
    expect(list("!mus")).toEqual(["Musikzimmer"]);
    expect(list("*mus")).toEqual(["Musikverein"]);
    expect(list("@mus")).toEqual(["Musikfreunde"]);
    expect(list("mus")).toHaveLength(4);
    expect(list("*spiele")).toEqual([]);
  });

  it("alone lists its kind, unread and recent first", () => {
    expect(list("#", ["Musikzimmer", "spiele"])).toEqual([
      "ankündigungen",
      "spiele",
      "musik",
    ]);
    expect(list("! ")).toEqual(["Musikzimmer"]);
  });

  it("counts only as the first character", () => {
    expect(list("mus#")).toEqual([]);
    expect(list(" !mus")).toEqual([]);
  });
});

describe("an invite in the quick switcher", () => {
  const origin = "https://gelabber.example";
  const code = "wartungsraum";
  const results = (query: string, ...labels: string[]) =>
    switcherResults(
      labels.map((label) => entry(label)),
      query,
      [],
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

// GEL-200.
describe("people in the quick switcher", () => {
  const member = (id: string, name: string, more: Partial<Member> = {}) =>
    ({
      user_id: id,
      name,
      username: name.toLowerCase(),
      nickname: null,
      avatar_url: null,
      ...more,
    }) as Member;
  const friend = (id: string, name: string, status?: Friend["status"]) =>
    ({
      user: { id, name, username: name.toLowerCase(), avatar_url: null },
      since: created_at,
      status,
    }) as Friend;
  const on = (id: string, name: string, members: Member[]): ServerDetail => ({
    ...server,
    id,
    name,
    channels: [],
    members,
  });

  const list = (
    query: string,
    {
      details = [],
      dms = [],
      friends = [],
      blocked = [],
      nicknames = [],
      current,
    }: {
      details?: ServerDetail[];
      dms?: DirectMessage[];
      friends?: Friend[];
      blocked?: string[];
      nicknames?: [string, string][];
      current?: string;
    },
  ) => {
    const named = new Map(nicknames);
    const people = dmCandidates(
      details,
      dms,
      "me",
      friends.map(({ user }) => user),
    );
    return switcherResults(
      [
        ...switchEntries({
          servers: details,
          details,
          dms,
          badges: new Map(),
          current,
          unread: false,
          viewer: "me",
          nicknames: named,
          people,
        }),
        ...personEntries({
          people,
          friends,
          blocked: new Set(blocked),
          nicknames: named,
        }),
      ],
      query,
      [],
      "https://gelabber.example",
    );
  };
  const labels = (...args: Parameters<typeof list>) =>
    list(...args).map(({ label, detail }) => [label, detail]);

  it("are the members of shared servers and friends, each once", () => {
    const details = [
      on("s1", "Spieleabend", [
        member("me", "Mika"),
        member("u-mia", "Mia"),
        member("u-milan", "Milan"),
      ]),
      on("s2", "Kochclub", [member("u-mia", "Mia"), member("u-mo", "Mio")]),
    ];
    const friends = [friend("u-mo", "Mio"), friend("u-mina", "Mina")];
    expect(labels("mi", { details, friends })).toEqual([
      ["Mina", "Freund"],
      ["Mio", "Freund"],
      ["Mia", "Spieleabend"],
      ["Milan", "Spieleabend"],
    ]);
  });

  it("leave out whom the viewer blocks", () => {
    const details = [on("s1", "Spieleabend", [member("u-mia", "Mia")])];
    expect(labels("mia", { details })).toHaveLength(1);
    expect(labels("mia", { details, blocked: ["u-mia"] })).toEqual([]);
  });

  it("are listed by their direct message once there is one", () => {
    const details = [
      on("s1", "Spieleabend", [
        member("u2", "Mia", { username: "waldfee", nickname: "Chefin" }),
      ]),
    ];
    for (const query of ["mia", "waldfee", "chefin"])
      expect(list(query, { details, dms: [dm] })).toMatchObject([
        { kind: "dm", label: "Mia", target: { kind: "dm", channelId: "d1" } },
      ]);
    // Not even while it is the page open now.
    expect(list("mia", { details, dms: [dm], current: "d1" })).toEqual([]);
  });

  it("show the viewer's nickname and are found by every name", () => {
    const details = [
      on("s1", "Spieleabend", [
        member("u-mia", "Mia", { username: "waldfee", nickname: "Chefin" }),
      ]),
    ];
    const nicknames: [string, string][] = [["u-mia", "Schwester"]];
    for (const query of ["schwester", "mia", "waldfee", "chefin", "@wald"])
      expect(labels(query, { details, nicknames })).toEqual([
        ["Schwester", "Spieleabend"],
      ]);
  });

  it("are at most ten without a prefix, come with @, and not unasked", () => {
    const details = [
      on(
        "s1",
        "Spieleabend",
        Array.from({ length: 60 }, (_, n) => member(`u-${n}`, `Gast ${n}`)),
      ),
    ];
    expect(list("gast", { details })).toHaveLength(10);
    expect(list("@gast", { details })).toHaveLength(50);
    expect(list("@", { details })).toHaveLength(50);
    expect(list("", { details }).map(({ kind }) => kind)).toEqual(["server"]);
  });

  it("show their presence on a shared server, a friend's without one", () => {
    const details = [on("s1", "Spieleabend", [member("u-mia", "Mia")])];
    const friends = [friend("u-mia", "Mia", "o"), friend("u-ida", "Ida", "d")];
    const [mia] = list("mia", { details, friends });
    const [ida] = list("ida", { details, friends });
    expect(entryPresence({ s0: {}, s1: { "u-mia": "i" } }, mia!)).toBe("i");
    // The server says offline; the friend list may be a minute old.
    expect(entryPresence({ s1: {} }, mia!)).toBe("x");
    expect(entryPresence({ s1: {} }, ida!)).toBe("d");
  });
});

describe("settings in the quick switcher", () => {
  afterEach(() => setLocale("de", { persist: false }));
  const find = (query: string, feedback = false) =>
    switcherResults(
      settingEntries(feedback),
      query,
      [],
      "https://gelabber.example",
    ).map(({ label, detail, target }) => [label, detail, target]);
  const microphone = { kind: "setting", area: "audio", section: "input" };

  it("are found by the words of both languages, named in the shown one", () => {
    for (const query of ["Mikrofon", "microphone", "Rauschunterdrückung"])
      expect(find(query)).toContainEqual([
        "Mikrofon",
        "Einstellungen › Audio",
        microphone,
      ]);
    expect(find("audio")[0]).toEqual([
      "Audio",
      "Einstellungen",
      { kind: "setting", area: "audio" },
    ]);
    setLocale("en", { persist: false });
    for (const query of ["Mikrofon", "microphone"])
      expect(find(query)).toContainEqual([
        "Microphone",
        "Settings › Audio",
        microphone,
      ]);
  });

  it.each([
    ["push-to-talk", "Push-to-Talk"],
    ["push to talk", "Push-to-Talk"],
    ["theme", "Themes"],
    ["dunkel", "Farbschema"],
    ["dark mode", "Farbschema"],
    ["sprache", "Sprache"],
    ["language", "Sprache"],
    ["benachrichtigungen", "Benachrichtigungen"],
    ["notifications", "Benachrichtigungen"],
    ["2fa", "Authenticator-App"],
  ])("lists for %s: %s", (query, label) => {
    expect(find(query).map(([name]) => name)).toContain(label);
  });

  it("match by the start of a word, not by letters with gaps", () => {
    expect(find("tom")).toEqual([]);
    expect(find("nterdr")).toEqual([]);
  });

  it("have Feedback only while the instance takes it", () => {
    expect(find("feedback")).toEqual([]);
    expect(find("feedback", true).map(([label]) => label)).toEqual([
      "Feedback",
    ]);
  });

  it("come with a word only, and never with a prefix", () => {
    expect(find("")).toEqual([]);
    expect(find("#audio")).toEqual([]);
    expect(find("@audio")).toEqual([]);
  });
});
