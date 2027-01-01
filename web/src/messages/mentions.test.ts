import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import {
  inlineRuns,
  parseMessage,
  plainText,
  type Inline,
} from "./markdown.ts";
import {
  countsAsMention,
  fromWire,
  mentionAt,
  mentionRoles,
  mentionSuggestions,
  mentionsMe,
  namesIn,
  readableMentions,
  splitMentions,
  toWire,
  type MentionRole,
} from "./mentions.ts";
import { replaceTyped } from "./typed.ts";
import { fakeRole } from "../servers/fixtures.testing.ts";

const ADA = "0190f7a2-0000-7000-8000-00000000000a";
const BOB = "0190f7a2-0000-7000-8000-00000000000b";
const LOVELACE = "0190f7a2-0000-7000-8000-00000000000c";
const members = [
  { id: ADA, name: "Ada" },
  { id: BOB, name: "Bob" },
  { id: LOVELACE, name: "Ada Lovelace" },
];

describe("mentions", () => {
  it("knows whom the server said a message mentions", () => {
    const none = { mention_everyone: false };
    expect(mentionsMe({ ...none, mentions: [BOB] }, BOB)).toBe(true);
    expect(mentionsMe({ ...none, mentions: [BOB] }, ADA)).toBe(false);
    expect(mentionsMe({ mentions: [], mention_everyone: true }, ADA)).toBe(
      true,
    );
    // Signed out: nobody is mentioned.
    expect(
      mentionsMe({ mentions: [], mention_everyone: true }, undefined),
    ).toBe(false);
  });

  // GEL-207: a member who ignores @everyone and @here in a server is
  // still reached by name and through their roles.
  it("counts only a personal mention where @everyone and @here are ignored", () => {
    const ROLE = "0190f7a2-0000-7000-8000-0000000000aa";
    const OTHER_ROLE = "0190f7a2-0000-7000-8000-0000000000bb";
    const message = (
      content: string,
      patch: {
        everyone?: boolean;
        roles?: string[];
        replyTo?: string;
        mentions?: string[];
      } = {},
    ) => ({
      content,
      mentions: patch.mentions ?? [BOB],
      mention_everyone: patch.everyone ?? false,
      mention_roles: patch.roles ?? [],
      reply: patch.replyTo
        ? {
            id: "0190f7a2-0000-7000-8000-0000000000cc",
            deleted: false,
            author: { id: patch.replyTo, name: "x" },
          }
        : null,
    });
    const everyone = message("@everyone Essen!", { everyone: true });
    // @here reached Bob: he is in `mentions`, without his token.
    const here = message("@here Essen!");
    for (const crowd of [everyone, here]) {
      expect(countsAsMention(crowd, BOB, true, [])).toBe(false);
      expect(countsAsMention(crowd, BOB, false, [])).toBe(true);
    }
    // By name, in any case, also next to @everyone.
    expect(countsAsMention(message(`Hi <@${BOB}>`), BOB, true, [])).toBe(true);
    expect(
      countsAsMention(
        message(`@everyone und <@${BOB.toUpperCase()}>`, { everyone: true }),
        BOB,
        true,
        [],
      ),
    ).toBe(true);
    // Through a role he holds, not through one he does not.
    const role = message(`<@&${ROLE}>`, { roles: [ROLE] });
    expect(countsAsMention(role, BOB, true, [ROLE])).toBe(true);
    expect(countsAsMention(role, BOB, true, [OTHER_ROLE])).toBe(false);
    // His roles unknown: a role mention that reached him counts.
    expect(countsAsMention(role, BOB, true, undefined)).toBe(true);
    expect(countsAsMention(here, BOB, true, undefined)).toBe(false);
    // Somebody else's mention is none of his.
    expect(countsAsMention(message(`<@${BOB}>`), ADA, true, [])).toBe(false);
    // A reply to his message (GEL-228) mentions him personally, next to
    // @here too; one whose author switched that mention off does not.
    const reply = message("@here stimmt", { replyTo: BOB });
    expect(countsAsMention(reply, BOB, true, [])).toBe(true);
    expect(
      countsAsMention(message("@here ja", { replyTo: ADA }), BOB, true, []),
    ).toBe(false);
    expect(
      countsAsMention(
        message("stimmt", { replyTo: BOB, mentions: [] }),
        BOB,
        true,
        [],
      ),
    ).toBe(false);
  });

  it("splits text into runs and mentions, leaving code alone", () => {
    expect(
      splitMentions(
        `Hi <@${BOB}>, @everyone ` +
          "`<@" +
          ADA +
          ">`" +
          ` <@${"0190f7a2-0000-7000-8000-0000000000ff"}>`,
        members,
      ),
    ).toEqual([
      { kind: "text", text: "Hi " },
      { kind: "user", id: BOB, name: "Bob" },
      { kind: "text", text: ", " },
      { kind: "everyone" },
      { kind: "text", text: " `<@" + ADA + ">` " },
      {
        kind: "user",
        id: "0190f7a2-0000-7000-8000-0000000000ff",
        name: null,
      },
    ]);
    expect(splitMentions("mail a@here.org", members)).toEqual([
      { kind: "text", text: "mail a@here.org" },
    ]);
    expect(splitMentions("(@here)", members)).toEqual([
      { kind: "text", text: "(" },
      { kind: "here" },
      { kind: "text", text: ")" },
    ]);
  });

  it("leaves keywords inside links alone, as the server does", () => {
    expect(splitMentions("https://x.org/?q=@here", members)).toEqual([
      { kind: "text", text: "https://x.org/?q=@here" },
    ]);
    expect(splitMentions("<https://x.org/?q=@everyone>", members)).toEqual([
      { kind: "text", text: "<https://x.org/?q=@everyone>" },
    ]);
    // Not a link the client draws: a ping.
    expect(splitMentions("ftp://x/?q=@here", members)).toEqual([
      { kind: "text", text: "ftp://x/?q=" },
      { kind: "here" },
    ]);
    expect(splitMentions('https://x.org"@here', members)).toEqual([
      { kind: "text", text: 'https://x.org"' },
      { kind: "here" },
    ]);
  });

  it("finds a mention after a link at the start of a message", () => {
    expect(splitMentions(`<https://a.example/> hi <@${BOB}>`, members)).toEqual(
      [
        { kind: "text", text: "<https://a.example/> hi " },
        { kind: "user", id: BOB, name: "Bob" },
      ],
    );
  });

  // The cases of `links_follow_the_web_client` in backend/api/src/messages/mentions.rs:
  // the markdown view highlights exactly what the server pings.
  it("highlights in markdown exactly where the server pings", () => {
    const pings = (content: string) => {
      const found: string[] = [];
      const walk = (nodes: Inline[]) => {
        for (const node of nodes) {
          if (node.type === "here" || node.type === "everyone")
            found.push(node.type);
          else if ("children" in node) walk(node.children);
        }
      };
      for (const block of parseMessage(content))
        inlineRuns(block).forEach(walk);
      return found.length > 0;
    };
    for (const content of [
      "https://mastodon.social/@here",
      "see https://example.org/?to=@everyone",
      "mastodon.social/@here",
      "<https://example.org/?q=@here>",
      "<mailto:x.@here>",
      "https://x`c`@here",
      "(https://example.org/@here)",
      "[@here](https://example.org/)",
      "- [an @everyone](<https://example.org/>)",
    ])
      expect(pings(content), content).toBe(false);
    for (const content of [
      "https://example.org @here",
      "ftp://x/?q=@here",
      'https://x.org"@here',
      "xhttps://x.org?q=@here",
      "https:// @here",
      "\\`@here`",
    ])
      expect(pings(content), content).toBe(true);
  });

  it("leaves escaped mentions as text, as the server does", () => {
    expect(splitMentions(`\\<@${BOB}> \\@here`, members)).toEqual([
      { kind: "text", text: `\\<@${BOB}> \\@here` },
    ]);
    expect(splitMentions(`\\\\<@${BOB}>`, members)).toEqual([
      { kind: "text", text: "\\\\" },
      { kind: "user", id: BOB, name: "Bob" },
    ]);
  });

  it("swaps names and tokens both ways", () => {
    const wire = toWire("@Ada Lovelace und @Ada, nicht @Adam `@Bob`", members);
    expect(wire).toBe(`<@${LOVELACE}> und <@${ADA}>, nicht @Adam \`@Bob\``);
    expect(fromWire(wire, members)).toBe(
      "@Ada Lovelace und @Ada, nicht @Adam `@Bob`",
    );
    // Unknown ids stay tokens; plain text is untouched.
    const stranger = "<@0190f7a2-0000-7000-8000-0000000000ff>";
    expect(fromWire(stranger, members)).toBe(stranger);
    expect(toWire("kein at", members)).toBe("kein at");
    expect(toWire("a@Bob.de", members)).toBe("a@Bob.de");
    expect(toWire("@Bob!", members)).toBe(`<@${BOB}>!`);
  });

  it("leaves a shared name as text unless one was picked", () => {
    const OTHER = "0190f7a2-0000-7000-8000-00000000000d";
    const twins = [...members, { id: OTHER, name: "Bob" }];
    expect(toWire("@Bob hi", twins)).toBe("@Bob hi");
    expect(toWire("@Bob hi", twins, [], new Map([["Bob", OTHER]]))).toBe(
      `<@${OTHER}> hi`,
    );
    // An edit keeps whom the message named before.
    const sent = namesIn(`<@${OTHER}> hi`, twins);
    expect(toWire("@Bob hallo", twins, [], sent)).toBe(`<@${OTHER}> hallo`);
    // A member called "everyone" does not swallow the keyword.
    const crowd = [...members, { id: OTHER, name: "everyone" }];
    expect(toWire("@everyone", crowd)).toBe("@everyone");
  });

  it("finds the mention being typed and completes it", () => {
    expect(mentionAt("hi @Bo", 6)).toEqual({ start: 3, query: "Bo" });
    expect(mentionAt("@", 1)).toEqual({ start: 0, query: "" });
    expect(mentionAt("mail a@b", 8)).toBeNull();
    expect(mentionAt("hi @Bo there", 12)).toBeNull();
    const at = mentionAt("hi @Bo und", 6)!;
    expect(replaceTyped("hi @Bo und", at, "@Bob")).toEqual({
      text: "hi @Bob und",
      caret: 8,
    });
    expect(replaceTyped("@ev", { start: 0, query: "ev" }, "@everyone")).toEqual(
      {
        text: "@everyone ",
        caret: 10,
      },
    );
  });

  it("suggests members by prefix, then by part of the name", () => {
    const names = (q: string, keywords = true) =>
      mentionSuggestions(q, members, { me: BOB, keywords }).map((s) =>
        s.kind === "user" ? s.name : `@${s.kind}`,
      );
    expect(names("ada")).toEqual(["Ada", "Ada Lovelace"]);
    expect(names("love")).toEqual(["Ada Lovelace"]);
    // Not oneself.
    expect(names("bo")).toEqual([]);
    expect(names("e")).toEqual(["Ada Lovelace", "@everyone"]);
    expect(names("h")).toEqual(["@here"]);
    expect(names("h", false)).toEqual([]);
  });

  it("finds an accented name typed without accents", () => {
    const people = [
      { id: "1", name: "Marijosé", username: "mj" },
      { id: "2", name: "José", username: "pepe" },
    ];
    const names = (q: string) =>
      mentionSuggestions(q, people, { keywords: false }).map(
        (s) => s.kind === "user" && s.name,
      );
    expect(names("jose")).toEqual(["José", "Marijosé"]);
    expect(names("josé")).toEqual(["José", "Marijosé"]);
  });

  it("gives the username where two members share a name", () => {
    const people = [
      { id: "1", name: "Lena", username: "lena" },
      { id: "2", name: "Lena", username: "lena.b" },
      { id: "3", name: "Lenard", username: "lenard" },
    ];
    const usernames = (me: string) =>
      mentionSuggestions("len", people, { me, keywords: false }).map(
        (s) => s.kind === "user" && s.username,
      );
    expect(usernames("3")).toEqual(["lena", "lena.b"]);
    // One of the two is me, and not offered.
    expect(usernames("1")).toEqual(["lena.b", undefined]);
  });
});

describe("role mentions (GEL-107)", () => {
  const MOD = "0190f7a2-0000-7000-8000-0000000000a1";
  const ART = "0190f7a2-0000-7000-8000-0000000000a2";
  const GONE = "0190f7a2-0000-7000-8000-0000000000af";
  const role = (
    id: string,
    name: string,
    mentionable: boolean,
  ): MentionRole => ({
    id,
    name,
    color: "violet",
    mentionable,
    holders: [],
  });
  const roles = [role(MOD, "Moderation", false), role(ART, "Artists", true)];

  it("splits role tokens apart from user tokens, code and escapes left alone", () => {
    expect(
      splitMentions(
        `<@&${MOD}> <@${BOB}> \`<@&${ART}>\` \\<@&${ART}> <@&${GONE}>`,
        members,
        roles,
      ),
    ).toEqual([
      { kind: "role", id: MOD, name: "Moderation" },
      { kind: "text", text: " " },
      { kind: "user", id: BOB, name: "Bob" },
      { kind: "text", text: ` \`<@&${ART}>\` \\<@&${ART}> ` },
      { kind: "role", id: GONE, name: null },
    ]);
  });

  it("parses a role token in markdown and keeps it in plain text", () => {
    const [block] = parseMessage(`**hi <@&${MOD.toUpperCase()}>**`);
    expect(block).toEqual({
      type: "paragraph",
      children: [
        {
          type: "strong",
          children: [
            { type: "text", text: "hi " },
            { type: "role", roleId: MOD },
          ],
        },
      ],
    });
    expect(plainText(`hi <@&${MOD}>`)).toBe(`hi <@&${MOD}>`);
  });

  it("swaps role names and tokens both ways", () => {
    const wire = toWire("@Moderation und @Ada, `@Artists`", members, roles);
    expect(wire).toBe(`<@&${MOD}> und <@${ADA}>, \`@Artists\``);
    expect(fromWire(wire, members, roles)).toBe(
      "@Moderation und @Ada, `@Artists`",
    );
    // A role no longer there stays a token in the editor, and reads as
    // "@unbekannte Rolle" in a preview.
    expect(fromWire(`<@&${GONE}>`, members, roles)).toBe(`<@&${GONE}>`);
    expect(
      readableMentions(`<@&${MOD}> <@&${GONE}> <@${GONE}>`, members, roles),
    ).toBe("@Moderation @unbekannte Rolle @Unbekannt");
  });

  it("leaves a name a member and a role share as text unless one was picked", () => {
    const shared = [...roles, role(BOB.replace("0b", "b0"), "Bob", true)];
    const roleBob = shared[2].id;
    expect(toWire("@Bob hi", members, shared)).toBe("@Bob hi");
    expect(
      toWire("@Bob hi", members, shared, new Map([["Bob", roleBob]])),
    ).toBe(`<@&${roleBob}> hi`);
    expect(toWire("@Bob hi", members, shared, new Map([["Bob", BOB]]))).toBe(
      `<@${BOB}> hi`,
    );
    // An edit keeps the role the message named.
    const sent = namesIn(`<@&${roleBob}> hi`, members, shared);
    expect(toWire("@Bob hallo", members, shared, sent)).toBe(
      `<@&${roleBob}> hallo`,
    );
    // A role called "here" does not swallow the keyword.
    expect(toWire("@here", members, [role(GONE, "here", true)])).toBe("@here");
  });

  it("suggests people first, then roles, then @everyone and @here", () => {
    const team = [...roles, role(GONE, "Everyone's friends", true)];
    const names = (q: string, keywords: boolean) =>
      mentionSuggestions(q, members, { me: BOB, keywords, roles: team }).map(
        (s) =>
          s.kind === "user"
            ? s.name
            : s.kind === "role"
              ? `role ${s.name}`
              : `@${s.kind}`,
      );
    // Who may use @everyone may mention every role.
    expect(names("", true)).toEqual([
      "Ada",
      "Ada Lovelace",
      "role Moderation",
      "role Artists",
      "role Everyone's friends",
      "@everyone",
      "@here",
    ]);
    // Everyone else: only roles anyone may mention.
    expect(names("", false)).toEqual([
      "Ada",
      "Ada Lovelace",
      "role Artists",
      "role Everyone's friends",
    ]);
    expect(names("mod", false)).toEqual([]);
    expect(names("mod", true)).toEqual(["role Moderation"]);
    // Prefix first, then contains.
    expect(names("e", true)).toEqual([
      "Ada Lovelace",
      "role Everyone's friends",
      "role Moderation",
      "@everyone",
    ]);
    expect(
      replaceTyped("hi @art", { start: 3, query: "art" }, "@Artists"),
    ).toEqual({
      text: "hi @Artists ",
      caret: 12,
    });
  });

  it("counts a role's holders from the member list", () => {
    const member = (user_id: string, role_ids: string[]) => ({
      user_id,
      role_ids,
    });
    expect(
      mentionRoles({
        roles: [
          fakeRole(MOD, "Moderation", {
            color: "green",
            position: 0,
            mentionable: true,
          }),
        ],
        members: [
          member(ADA, [MOD]),
          member(BOB, []),
          member(LOVELACE, [MOD]),
        ] as never,
      }),
    ).toEqual([
      {
        id: MOD,
        name: "Moderation",
        color: "green",
        mentionable: true,
        holders: [ADA, LOVELACE],
      },
    ]);
  });
});

describe("channel links (GEL-338)", () => {
  const GENERAL = "0190f7a2-0000-7000-8000-0000000000c1";
  const PLANS = "0190f7a2-0000-7000-8000-0000000000c2";
  const PLANS_OLD = "0190f7a2-0000-7000-8000-0000000000c3";
  const HIDDEN = "0190f7a2-0000-7000-8000-0000000000cf";
  const general = { id: GENERAL, name: "allgemein" };
  const channels = [general, { id: PLANS, name: "allgemein-plan" }];
  const twice = [
    { id: PLANS, name: "pläne" },
    { id: PLANS_OLD, name: "pläne" },
  ];
  const wire = (
    text: string,
    list = channels,
    picked?: ReadonlyMap<string, string>,
  ) => toWire(text, members, [], picked, list);

  afterEach(() => setLocale("de", { persist: false }));

  it("swaps names and tokens both ways", () => {
    const draft = "@Ada schau in #allgemein, dann (#allgemein-plan).";
    const sent = `<@${ADA}> schau in <#${GENERAL}>, dann (<#${PLANS}>).`;
    expect(wire(draft)).toBe(sent);
    expect(fromWire(sent, members, [], channels)).toBe(draft);
  });

  it("leaves a # alone that names no channel", () => {
    for (const text of [
      "#allgemeines",
      "#unbekannt",
      "x#allgemein",
      "`#allgemein`",
      "```\n#allgemein\n```",
      "\\#allgemein",
      "https://example.org/a#allgemein",
      "https://example.org/#allgemein",
    ])
      expect(wire(text)).toBe(text);
  });

  it("leaves a name two channels share as text unless one was picked", () => {
    expect(wire("#pläne", twice)).toBe("#pläne");
    expect(wire("#pläne", twice, new Map([["#pläne", PLANS_OLD]]))).toBe(
      `<#${PLANS_OLD}>`,
    );
    // An edit keeps the channel the message linked.
    const content = `siehe <#${PLANS_OLD}>`;
    const draft = fromWire(content, members, [], twice);
    expect(draft).toBe("siehe #pläne");
    expect(wire(draft, twice, namesIn(content, members, [], twice))).toBe(
      content,
    );
  });

  it("keeps a person and a channel of one name apart", () => {
    const list = [{ id: PLANS, name: "Ada" }];
    const content = `<@${ADA}> <#${PLANS}>`;
    const picked = namesIn(content, members, [], list);
    expect(wire("@Ada #Ada", list, picked)).toBe(content);
  });

  it("names channels and times in a preview, and no channel the reader does not see", () => {
    const at = Math.floor(new Date(2030, 10, 22, 20, 0).getTime() / 1000);
    const content = `<#${GENERAL}> <#${HIDDEN}> <t:${at}:R>`;
    expect(readableMentions(content, members, [], channels)).toBe(
      "#allgemein #unbekannter Kanal Fr., 22. Nov. 2030, 20:00",
    );
    setLocale("en", { persist: false });
    expect(readableMentions(`<#${HIDDEN}>`, members)).toBe("#unknown channel");
  });
});
