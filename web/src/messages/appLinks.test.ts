import { describe, expect, it } from "vitest";

import {
  conversationPath,
  inviteCodesIn,
  parseAppLink,
  shareLink,
  validateConversationSearch,
} from "./appLinks.ts";

const ORIGIN = "https://chat.example";
const SERVER = "5b1c3f0e-8a2d-4c7e-9f10-2b3c4d5e6f70";
const CHANNEL = "0f8fad5b-d9cb-469f-a165-70867728950e";
const MESSAGE = "7c9e6679-7425-40de-944b-e07fc1f90ae7";

describe("copied links", () => {
  it("name a channel, a conversation and one message in either", () => {
    const channel = conversationPath({ serverId: SERVER, channelId: CHANNEL });
    expect(channel).toBe(`/s/${SERVER}/c/${CHANNEL}`);
    expect(shareLink(ORIGIN, channel)).toBe(
      `${ORIGIN}/s/${SERVER}/c/${CHANNEL}`,
    );
    const dm = conversationPath({ dmId: CHANNEL });
    expect(shareLink(ORIGIN, dm, MESSAGE)).toBe(
      `${ORIGIN}/d/${CHANNEL}?m=${MESSAGE}`,
    );
  });

  it("open at a message only for an id that can be one", () => {
    expect(validateConversationSearch({ m: MESSAGE })).toEqual({ m: MESSAGE });
    expect(validateConversationSearch({ m: MESSAGE.toUpperCase() })).toEqual({
      m: MESSAGE,
    });
    for (const m of ["", "abc", 42, `${MESSAGE}x`, undefined])
      expect(validateConversationSearch({ m }).m).toBeUndefined();
  });
});

describe("links into the app", () => {
  it("are the app's own pages on this instance, with query and hash", () => {
    expect(
      parseAppLink(`${ORIGIN}/s/${SERVER}/c/${CHANNEL}?m=${MESSAGE}`, ORIGIN),
    ).toEqual({
      path: `/s/${SERVER}/c/${CHANNEL}?m=${MESSAGE}`,
      invite: null,
    });
    expect(parseAppLink(`${ORIGIN}/settings/audio#x`, ORIGIN)?.path).toBe(
      "/settings/audio#x",
    );
    for (const path of [
      "/d/friends",
      "/discover?q=rust",
      "/join-requests",
      "/profile",
    ])
      expect(parseAppLink(`${ORIGIN}${path}`, ORIGIN)?.path).toBe(path);
  });

  it("know an invite's code", () => {
    expect(parseAppLink(`${ORIGIN}/invite/k7xm2pqrstuv`, ORIGIN)).toEqual({
      path: "/invite/k7xm2pqrstuv",
      invite: "k7xm2pqrstuv",
    });
    // Not a code an invite can have: an ordinary page of the app.
    expect(parseAppLink(`${ORIGIN}/invite/nope`, ORIGIN)?.invite).toBeNull();
  });

  it("leave other instances, other ports and the rest of the site alone", () => {
    for (const href of [
      `https://other.example/s/${SERVER}`,
      `http://chat.example/s/${SERVER}`,
      `https://chat.example:8443/s/${SERVER}`,
      `${ORIGIN}/api/servers`,
      `${ORIGIN}/operator/servers`,
      `${ORIGIN}/`,
      `${ORIGIN}/sx/${SERVER}`,
      "mailto:a@chat.example",
      "not a link",
    ])
      expect(parseAppLink(href, ORIGIN)).toBeNull();
  });
});

describe("invites in a message", () => {
  it("are this instance's, each once, at most three, not in spoilers or code", () => {
    const link = (code: string) => `${ORIGIN}/invite/${code}`;
    expect(
      inviteCodesIn(
        [
          `Kommt dazu: ${link("aaaaaaaaaaaa")} und **${link("bbbbbbbbbbbb")}**`,
          `nochmal ${link("aaaaaaaaaaaa")}`,
          `fremd https://other.example/invite/cccccccccccc`,
          `||${link("dddddddddddd")}||`,
          "```",
          link("eeeeeeeeeeee"),
          "```",
          `> ${link("ffffffffffff")} ${link("gggggggggggg")}`,
        ].join("\n"),
        ORIGIN,
      ),
    ).toEqual(["aaaaaaaaaaaa", "bbbbbbbbbbbb", "ffffffffffff"]);
  });
});
