import { describe, expect, it } from "vitest";

import type { DirectMessage } from "../dms/types.ts";
import type { ReadState } from "../messages/readState.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import {
  mediaContextTopics,
  mergeTopics,
  notificationTopics,
  liveNoticeServers,
  sessionTopics,
  workspaceTopics,
} from "./useGateway.ts";

const server = {
  id: "srv",
  name: "Home",
  channels: [
    { id: "text-1", kind: "text", name: "general" },
    { id: "voice-1", kind: "voice", name: "Lounge" },
    { id: "text-2", kind: "text", name: "random" },
  ],
} as unknown as ServerDetail;

const dms = [
  { id: "dm-1", peer: { id: "u-b", name: "Bob" } },
  { id: "dm-2", peer: { id: "u-c", name: "Cara" } },
] as unknown as DirectMessage[];

describe("workspace subscribe set", () => {
  it("subscribes a server and its channel", () => {
    expect(workspaceTopics("srv", "ch")).toEqual([
      { s: "srv" },
      { s: "srv", c: "ch" },
    ]);
  });

  it("uses the DM channel id as protocol s", () => {
    expect(workspaceTopics(undefined, "dm-1")).toEqual([
      { s: "dm-1", c: "dm-1" },
    ]);
  });

  it("merges extra channel topics without duplicates", () => {
    expect(
      workspaceTopics("srv", "ch", [
        { s: "srv", c: "ch" },
        { s: "srv", c: "other" },
        { s: "dm-1", c: "dm-1" },
      ]),
    ).toEqual([
      { s: "srv" },
      { s: "srv", c: "ch" },
      { s: "srv", c: "other" },
      { s: "dm-1", c: "dm-1" },
    ]);
  });
});

describe("notification and media topic union", () => {
  // A voice channel has a chat, with news like a text channel's (GEL-211).
  it("includes every channel of the server and the DMs", () => {
    expect(notificationTopics(server, dms)).toEqual([
      { s: "srv" },
      { s: "srv", c: "text-1" },
      { s: "srv", c: "voice-1" },
      { s: "srv", c: "text-2" },
      { s: "dm-1", c: "dm-1" },
      { s: "dm-2", c: "dm-2" },
    ]);
  });

  it("subscribes a forum only while it is open (GEL-272)", () => {
    const withForum = {
      ...server,
      channels: [
        ...server.channels,
        { id: "hilfe", kind: "forum", name: "hilfe" },
      ],
    } as ServerDetail;
    const forum = { s: "srv", c: "hilfe" };
    const topics = (channelId: string) =>
      sessionTopics({
        serverId: "srv",
        channelId,
        server: withForum,
        dms: [],
        voice: { status: "idle", serverId: null, channelId: null },
        servers: [],
      });
    expect(topics("text-1")).not.toContainEqual(forum);
    expect(topics("hilfe")).toContainEqual(forum);
  });

  it("keeps notification topics when the view has no serverId (settings)", () => {
    const view = workspaceTopics(undefined, undefined);
    const notes = notificationTopics(server, dms);
    const union = mergeTopics(view, notes);
    expect(view).toEqual([]);
    expect(union).toEqual(notes);
    expect(union.some((t) => t.c === "text-2")).toBe(true);
    expect(union.some((t) => t.s === "dm-1")).toBe(true);
  });

  it("unions the active view with notifications without duplicates", () => {
    const view = workspaceTopics("srv", "text-1");
    const notes = notificationTopics(server, dms);
    expect(mergeTopics(view, notes)).toEqual([
      { s: "srv" },
      { s: "srv", c: "text-1" },
      { s: "srv", c: "voice-1" },
      { s: "srv", c: "text-2" },
      { s: "dm-1", c: "dm-1" },
      { s: "dm-2", c: "dm-2" },
    ]);
  });

  it("adds the call's context topics", () => {
    expect(
      mediaContextTopics({
        status: "joined",
        serverId: "srv",
        channelId: "voice-1",
      }),
    ).toEqual([{ s: "srv" }, { s: "srv", c: "voice-1" }]);
    expect(
      mediaContextTopics({ status: "idle", serverId: null, channelId: null }),
    ).toEqual([]);
  });

  // The server refuses a topic of a server that is none (GEL-322).
  it("subscribes a conversation's call by the conversation alone", () => {
    expect(
      mediaContextTopics({
        status: "joined",
        serverId: "dm-1",
        channelId: "dm-1",
      }),
    ).toEqual([{ s: "dm-1", c: "dm-1" }]);
  });
});

describe("the rail's servers", () => {
  const listed = [
    { id: "srv", blocked: false },
    { id: "other", blocked: false },
    { id: "shut", blocked: true },
  ] as unknown as Server[];
  const idle = { status: "idle", serverId: null, channelId: null };

  it("are subscribed too, so each tile hears of calls and Lives there", () => {
    const topics = sessionTopics({
      serverId: "srv",
      channelId: "text-1",
      server,
      dms: [],
      voice: idle,
      servers: listed,
    });
    // A server the user is not looking at: its server topic, no channels.
    expect(topics.filter((topic) => topic.s === "other")).toEqual([
      { s: "other" },
    ]);
    // The open one is there once.
    expect(topics.filter((topic) => topic.s === "srv" && !topic.c)).toEqual([
      { s: "srv" },
    ]);
  });

  it("leave out a blocked server, which refuses the subscribe", () => {
    const topics = sessionTopics({
      serverId: undefined,
      channelId: undefined,
      server: undefined,
      dms: [],
      voice: idle,
      servers: listed,
    });
    expect(topics).toEqual([{ s: "srv" }, { s: "other" }]);
  });
});

it("the forum posts the user follows are subscribed in every server (GEL-272)", () => {
  const row = (channel_id: string, more: object) =>
    ({ channel_id, server_id: "other", ...more }) as ReadState;
  const topics = sessionTopics({
    serverId: undefined,
    channelId: undefined,
    server: undefined,
    dms: [],
    voice: { status: "idle", serverId: null, channelId: null },
    servers: [],
    reads: [row("frage", { forum_id: "hilfe" }), row("spiele", {})],
  });
  expect(topics).toEqual([{ s: "other", c: "frage" }]);
});

describe("the servers whose Lives are announced", () => {
  const idle = { status: "idle", serverId: null, channelId: null };
  const base = {
    serverId: undefined,
    channelId: undefined,
    server: undefined,
    dms,
    voice: idle,
  };

  it("are the open or remembered server and the call's, as subscribed before the rail followed all", () => {
    expect(
      liveNoticeServers({ ...base, serverId: "srv", channelId: "text-1" }),
    ).toEqual(["srv"]);
    // In settings: the remembered server, once its detail is there.
    expect(liveNoticeServers({ ...base, server })).toEqual(["srv"]);
    expect(
      liveNoticeServers({
        ...base,
        server,
        voice: { status: "joined", serverId: "call", channelId: "lounge" },
      }),
    ).toEqual(["srv", "call"]);
  });

  it("leave out a DM, a call not yet joined, and a remembered server not yet read", () => {
    expect(liveNoticeServers({ ...base, channelId: "dm-1" })).toEqual([]);
    expect(
      liveNoticeServers({
        ...base,
        voice: { status: "connecting", serverId: "call", channelId: "lounge" },
      }),
    ).toEqual([]);
  });
});
