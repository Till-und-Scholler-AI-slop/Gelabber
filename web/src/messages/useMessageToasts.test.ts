import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

import { blockKeys, blocksAuthor } from "../blocks/queries.ts";
import {
  CUE_GAP_MS,
  oneCue,
  type MessageNotification,
} from "../pwa/notifications.ts";
import { dmKeys } from "../dms/queries.ts";
import { serverKeys } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { ChatEvent } from "../ws/protocol.ts";
import { privacyKey } from "./notificationPrivacy.ts";
import { settingsKey } from "./notificationSettings.ts";
import { readKey, type ReadState } from "./readState.ts";
import type { MessageToast } from "./toasts.ts";
import {
  channelLabel,
  createMessageNotices,
  mentionEvent,
  type MessageDevice,
  type NamedPost,
} from "./useMessageToasts.ts";

const event = (s: string, c: string): ChatEvent => ({
  op: "e",
  t: "c",
  s,
  c,
  n: 1,
});

describe("channelLabel", () => {
  it("says Direktnachricht for a DM, whose author already names it", () => {
    const client = new QueryClient();
    expect(channelLabel(client, "me", 0, event("dm", "dm"), true)).toBe(
      "Direktnachricht",
    );
  });

  it("names a cached channel and falls back to Kanal", () => {
    const client = new QueryClient();
    client.setQueryData(serverKeys.detail("me", 0, "srv"), {
      channels: [{ id: "ch", name: "spiele" }],
    } as unknown as ServerDetail);
    expect(channelLabel(client, "me", 0, event("srv", "ch"), false)).toBe(
      "#spiele",
    );
    expect(channelLabel(client, "me", 0, event("srv", "x"), false)).toBe(
      "Kanal",
    );
  });

  it("names the chat of a voice channel without the #", () => {
    const client = new QueryClient();
    client.setQueryData(serverKeys.detail("me", 0, "srv"), {
      channels: [{ id: "vc", name: "Lobby", kind: "voice" }],
    } as unknown as ServerDetail);
    expect(channelLabel(client, "me", 0, event("srv", "vc"), false)).toBe(
      "Chat in Lobby",
    );
  });
});

describe("blocksAuthor", () => {
  it("knows a blocked author from the cached list, nobody before it", () => {
    const client = new QueryClient();
    expect(blocksAuthor(client, "me", 0, "bob")).toBe(false);
    client.setQueryData(blockKeys.list("me", 0), [
      { id: "bob", name: "Bob", avatar_url: null, created_at: "" },
    ]);
    expect(blocksAuthor(client, "me", 0, "bob")).toBe(true);
    expect(blocksAuthor(client, "me", 0, "cara")).toBe(false);
    expect(blocksAuthor(client, "me", 1, "bob")).toBe(false);
  });
});

describe("a new message", () => {
  const NOW = Date.parse("2026-12-02T10:00:00Z");
  const AVATAR =
    "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
  let nextId = 1;

  /** A create event as the gateway hands it on. */
  function created(
    serverId: string,
    channelId: string,
    patch: {
      author?: string;
      content?: string;
      mentions?: string[];
      mention_everyone?: boolean;
      created_at?: string;
    } = {},
  ): ChatEvent {
    return {
      ...event(serverId, channelId),
      d: {
        id: `m${nextId++}`,
        channel_id: channelId,
        content: patch.content ?? "hallo",
        created_at: patch.created_at ?? new Date(NOW).toISOString(),
        edited_at: null,
        author: {
          id: patch.author ?? "ada",
          name: patch.author === "me" ? "Ich" : "Ada",
          avatar_url: AVATAR,
        },
        attachments: [],
        reactions: [],
        mentions: patch.mentions ?? [],
        mention_everyone: patch.mention_everyone ?? false,
        revision: 1,
      },
    };
  }

  /** The edit event of `message`, which mentions `now` for the first
   * time (GEL-217), `ms` after it was written. */
  function edited(
    message: ChatEvent,
    now: string[],
    ms = 30_000,
    content = "@Ich hallo",
  ): ChatEvent {
    const d = message.d as Record<string, unknown>;
    return {
      ...message,
      t: "e",
      d: {
        ...d,
        content,
        edited_at: new Date(NOW + ms).toISOString(),
        mentions: [...new Set([...(d.mentions as string[]), ...now])],
        ...(now.length > 0 ? { mentioned_now: now } : {}),
        revision: 2,
      },
    };
  }

  /** In front, reading #lesen of the server, with the default switches. */
  const IN_FRONT: MessageDevice = {
    toasts: true,
    voiceChatPreview: true,
    voiceChatPage: null,
    desktop: false,
    openConversationSound: false,
    hidden: false,
    focused: true,
    viewingChannelId: "lesen",
    doNotDisturb: false,
    mobile: false,
    deafened: false,
  };

  function world(
    device: Partial<MessageDevice> = {},
    /** The windows of one browser share the cue; alone, a window plays. */
    shared: { sound?: () => void; turn?: (play: () => void) => void } = {},
  ) {
    const client = new QueryClient();
    client.setQueryData(serverKeys.detail("me", 0, "srv"), {
      name: "Runde",
      channels: [
        { id: "spiele", name: "spiele" },
        { id: "lesen", name: "lesen" },
        { id: "lobby", name: "Lobby", kind: "voice" },
        { id: "hilfe", name: "hilfe", kind: "forum" },
      ],
      members: [],
    } as unknown as ServerDetail);
    client.setQueryData(privacyKey({ userId: "me", generation: 0 }), {
      hide_content: false,
    });
    const state = {
      device: { ...IN_FRONT, ...device },
      now: NOW,
      elsewhere: null as "viewed" | "native" | null,
      shown: "page" as "worker" | "page" | "viewed" | "none",
    };
    const toast = vi.fn();
    const sound = vi.fn(shared.sound);
    const addressed = vi.fn();
    const open = vi.fn();
    const notified: MessageNotification[] = [];
    let settled: Promise<unknown> = Promise.resolve();
    const handle = createMessageNotices({
      client,
      userId: "me",
      generation: 0,
      holds: () => true,
      now: () => state.now,
      serverNow: () => state.now,
      device: () => state.device,
      elsewhere: () => state.elsewhere,
      toast,
      notify: (notification) => {
        notified.push(notification);
        const answer = Promise.resolve(state.shown);
        settled = answer;
        return answer;
      },
      sound,
      turn: shared.turn ?? ((play) => play()),
      open,
      addressed,
    });
    return {
      client,
      state,
      toast,
      sound,
      addressed,
      open,
      notified,
      /** Hands the event in and waits for a notification's answer. */
      async hear(heard: ChatEvent, named?: NamedPost) {
        handle(heard, named);
        await settled;
        await Promise.resolve();
      },
    };
  }

  // GEL-201: the popup of a message written to me by name can be heard.
  it("sounds with the popup of a direct message while the window is in front", async () => {
    const w = world();
    await w.hear(created("dm1", "dm1"));
    expect(w.toast).toHaveBeenCalledOnce();
    expect(w.sound).toHaveBeenCalledOnce();
    // In front there is no system notification: the cue did not wait for one.
    expect(w.notified).toEqual([]);
  });

  it("sounds with the popup of a mention, not with that of any other channel message", async () => {
    const w = world();
    await w.hear(created("srv", "spiele"));
    expect(w.toast).toHaveBeenCalledOnce();
    expect(w.sound).not.toHaveBeenCalled();
    await w.hear(created("srv", "spiele", { mentions: ["me"] }));
    expect(w.toast).toHaveBeenCalledTimes(2);
    expect(w.sound).toHaveBeenCalledOnce();
  });

  // GEL-264
  it.each([
    ["the unread row", { content_hidden: true }, {}],
    ["the server, for a channel", undefined, { channel_notices: ["spiele"] }],
    ["the 18+ server", undefined, { adult: true, adult_notice: true }],
  ])(
    "names neither author nor text before a content warning is confirmed, as %s says",
    async (_from, row, notices) => {
      const w = world({ desktop: true, focused: false });
      const key = serverKeys.detail("me", 0, "srv");
      w.client.setQueryData(key, (detail: ServerDetail | undefined) => ({
        ...detail!,
        ...notices,
        channels: detail!.channels.map((channel) => ({
          ...channel,
          content_warning: "spoiler" as const,
        })),
      }));
      if (row)
        w.client.setQueryData(readKey({ userId: "me", generation: 0 }), [
          { channel_id: "spiele", ...row },
        ]);
      await w.hear(
        created("srv", "spiele", { content: "Er stirbt", mentions: ["me"] }),
      );
      const [popup] = w.toast.mock.calls[0]!;
      expect(popup).toMatchObject({
        channelLabel: "#spiele · Runde",
        author: "Neue Nachricht",
        hidden: true,
        preview: "",
      });
      expect(w.notified).toEqual([
        expect.objectContaining({
          title: "Neue Nachricht in #spiele · Runde",
          body: "",
          icon: null,
        }),
      ]);
      expect(JSON.stringify([popup, w.notified])).not.toMatch(/Er stirbt|Ada/);
    },
  );

  // GEL-337: it can write under any name, also a member's.
  it("says that a webhook wrote, in front of its name", async () => {
    const w = world({ desktop: true, focused: false });
    const posted = created("srv", "spiele", { mentions: ["me"] });
    const { author } = posted.d as { author: object };
    Object.assign(author, { bot: true, webhook: true });
    await w.hear(posted);
    expect(w.toast.mock.calls[0]![0]).toMatchObject({ author: "Webhook Ada" });
    expect(w.notified[0]).toMatchObject({
      title: "Webhook Ada hat dich erwähnt",
    });
  });

  // GEL-292: a member can carry its name in the server.
  it("says that a bot wrote, in front of the name it shows", async () => {
    const w = world({ desktop: true, focused: false });
    w.client.setQueryData(
      serverKeys.detail("me", 0, "srv"),
      (detail: ServerDetail | undefined) => ({
        ...detail!,
        members: [{ user_id: "ada", name: "Ada", nickname: "Wetterfee" }],
      }),
    );
    const posted = created("srv", "spiele", { mentions: ["me"] });
    Object.assign((posted.d as { author: object }).author, { bot: true });
    await w.hear(posted);
    expect(w.toast.mock.calls[0]![0]).toMatchObject({
      author: "Bot Wetterfee",
    });
    expect(w.notified[0]).toMatchObject({
      title: "Bot Wetterfee hat dich erwähnt",
    });
  });

  // GEL-264: what is not read yet may say that a warning stands before it.
  it("shows no text while neither the unread rows nor the server are read", async () => {
    const w = world({ desktop: true, focused: false });
    w.client.removeQueries({ queryKey: serverKeys.detail("me", 0, "srv") });
    await w.hear(created("srv", "spiele", { content: "Er stirbt" }));
    expect(w.toast.mock.calls[0]![0]).toMatchObject({
      author: "Neue Nachricht",
      hidden: true,
      preview: "",
    });
    expect(JSON.stringify(w.notified)).not.toMatch(/Er stirbt|Ada/);
    // A direct message has no warning.
    await w.hear(created("dm1", "dm1", { content: "Hallo du" }));
    expect(w.toast.mock.lastCall![0]).toMatchObject({ preview: "Hallo du" });
  });

  it("does not trust what this device kept of the server about warnings", async () => {
    const w = world();
    w.client.setQueryData(
      serverKeys.detail("me", 0, "srv"),
      (detail: ServerDetail | undefined) => ({ ...detail!, saved: true }),
    );
    await w.hear(created("srv", "spiele", { content: "Er stirbt" }));
    expect(w.toast.mock.calls[0]![0]).toMatchObject({ hidden: true });
  });

  // GEL-90
  it("names a poll by its plain question and never announces a line the server wrote", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    const line = created("dm1", "dm1");
    Object.assign(line.d as object, {
      system: { kind: "poll_ended", params: { question: "Q", winners: [] } },
    });
    await w.hear(line);
    // Nor a missed call (GEL-322): it rang before.
    const call = created("dm1", "dm1");
    Object.assign(call.d as object, {
      system: {
        kind: "call",
        params: {
          by: { id: "ada", name: "Ada" },
          seconds: null,
          missed: ["me"],
        },
      },
    });
    await w.hear(call);
    expect(w.notified).toEqual([]);
    expect(w.sound).not.toHaveBeenCalled();
    expect(w.addressed).not.toHaveBeenCalled();
    const poll = created("dm1", "dm1", { content: "**Pizza** <@me>?" });
    Object.assign(poll.d as object, {
      poll: {
        answers: [],
        multiple: false,
        voters: 0,
        ends_at: new Date(NOW).toISOString(),
        ended_at: null,
      },
    });
    await w.hear(poll);
    expect(w.notified[0]).toMatchObject({ body: "Umfrage: **Pizza** <@me>?" });
  });

  it("stays quiet for the conversation being read, unless its switch is on", async () => {
    const quiet = world();
    await quiet.hear(created("srv", "lesen", { mentions: ["me"] }));
    expect(quiet.sound).not.toHaveBeenCalled();
    const loud = world({ openConversationSound: true });
    await loud.hear(created("srv", "lesen"));
    expect(loud.sound).toHaveBeenCalledOnce();
    // It is on screen: no popup, no notification.
    expect(loud.toast).not.toHaveBeenCalled();
    expect(loud.notified).toEqual([]);
    // My own message never sounds.
    await loud.hear(created("srv", "lesen", { author: "me" }));
    expect(loud.sound).toHaveBeenCalledOnce();
  });

  it("plays one cue for a burst, none on a phone or into a deafened call", async () => {
    const w = world();
    await w.hear(created("dm1", "dm1"));
    w.state.now += 4_999;
    await w.hear(created("dm2", "dm2"));
    expect(w.sound).toHaveBeenCalledOnce();
    w.state.now += 1;
    await w.hear(created("dm1", "dm1"));
    expect(w.sound).toHaveBeenCalledTimes(2);
    for (const device of [{ mobile: true }, { deafened: true }]) {
      const silent = world(device);
      await silent.hear(created("dm1", "dm1"));
      expect(silent.toast, JSON.stringify(device)).toHaveBeenCalledOnce();
      expect(silent.sound, JSON.stringify(device)).not.toHaveBeenCalled();
    }
  });

  it("leaves the cue to the client that announces the message", async () => {
    // The desktop app is connected and notifies, with its own cue.
    const w = world();
    w.state.elsewhere = "native";
    await w.hear(created("dm1", "dm1"));
    expect(w.toast).toHaveBeenCalledOnce();
    expect(w.sound).not.toHaveBeenCalled();
  });

  it("stays silent where the conversation is muted or in do not disturb", async () => {
    const muted = world();
    muted.client.setQueryData(settingsKey({ userId: "me", generation: 0 }), [
      {
        scope: "channel",
        id: "dm1",
        level: null,
        muted: true,
        muted_until: null,
        voice: false,
      },
    ]);
    await muted.hear(created("dm1", "dm1"));
    expect(muted.sound).not.toHaveBeenCalled();
    expect(muted.addressed).not.toHaveBeenCalled();
    const dnd = world({ doNotDisturb: true });
    await dnd.hear(created("dm1", "dm1"));
    expect(dnd.sound).not.toHaveBeenCalled();
    expect(dnd.toast).not.toHaveBeenCalled();
    expect(dnd.addressed).not.toHaveBeenCalled();
    // Nor the conversation being read, with its sound switched on.
    const reading = world({ doNotDisturb: true, openConversationSound: true });
    await reading.hear(created("srv", "lesen"));
    expect(reading.sound).not.toHaveBeenCalled();
  });

  it("still plays the cue with a system notification this window showed", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    await w.hear(created("srv", "spiele"));
    expect(w.notified).toHaveLength(1);
    expect(w.sound).toHaveBeenCalledOnce();
    // Shown by nobody (another window reads it): no cue.
    const other = world({ desktop: true, hidden: true, focused: false });
    other.state.shown = "viewed";
    await other.hear(created("srv", "spiele"));
    expect(other.notified).toHaveLength(1);
    expect(other.sound).not.toHaveBeenCalled();
  });

  // GEL-201: the window in front plays the cue with the popup, the one in
  // the background with the notification it showed. One message, one cue.
  it("plays one cue where a window in front and one in the background hear the same direct message", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      const played = vi.fn();
      const turns: Promise<boolean>[] = [];
      // The windows of one browser, as the hook wires them.
      const browser = {
        sound: played,
        turn: (play: () => void) => void turns.push(oneCue("two", play)),
      };
      const front = world({}, browser);
      const back = world(
        { desktop: true, hidden: true, focused: false },
        browser,
      );
      const heard = created("dm1", "dm1");
      await Promise.all([front.hear(heard), back.hear(heard)]);
      // Both windows want the cue: the one in front with its popup, the
      // one in the background with the notification it showed.
      expect(front.toast).toHaveBeenCalledOnce();
      expect(back.notified).toHaveLength(1);
      expect(turns).toHaveLength(2);
      await Promise.all(turns);
      expect(played).toHaveBeenCalledOnce();
    } finally {
      // The window that played lets the cue go.
      await vi.advanceTimersByTimeAsync(CUE_GAP_MS);
      vi.useRealTimers();
    }
  });

  // GEL-201: "3 neue Nachrichten" counts messages, also those that came too
  // fast after a notification to get one of their own.
  it("hands on how many messages came too fast to be shown", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    await w.hear(created("dm1", "dm1"));
    w.state.now += 2_000;
    await w.hear(created("dm1", "dm1"));
    w.state.now += 2_000;
    await w.hear(created("dm1", "dm1"));
    // Another conversation counts for itself.
    await w.hear(created("dm2", "dm2"));
    expect(w.notified.map((one) => [one.channelId, one.missed])).toEqual([
      ["dm1", 0],
      ["dm2", 0],
    ]);
    w.state.now += 1_000;
    await w.hear(created("dm1", "dm1"));
    expect(w.notified[2]).toMatchObject({ channelId: "dm1", missed: 2 });
    // Counted once: the next one starts from none again.
    w.state.now += 5_000;
    await w.hear(created("dm1", "dm1"));
    expect(w.notified[3]).toMatchObject({ channelId: "dm1", missed: 0 });
  });

  // GEL-514: the popup names the server too, in the order of the
  // notification's title.
  it("names a channel's server in its popup", async () => {
    const w = world();
    await w.hear(created("srv", "spiele"));
    await w.hear(created("srv", "lobby"));
    await w.hear(created("dm1", "dm1"));
    expect(
      w.toast.mock.calls.map(([toast]) => (toast as MessageToast).channelLabel),
    ).toEqual(["#spiele · Runde", "Chat in Lobby · Runde", "Direktnachricht"]);
  });

  // GEL-91, GEL-94: in a server the author shows by their nickname and
  // picture there; a DM keeps their account's.
  it("shows the author as they are in the server, in the popup and the notification", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    const key = serverKeys.detail("me", 0, "srv");
    w.client.setQueryData(key, {
      ...w.client.getQueryData<ServerDetail>(key)!,
      members: [
        {
          user_id: "ada",
          name: "Ada",
          nickname: "Adi",
          server_avatar_url: "/api/server-avatars/srv/ada/f",
        },
      ],
    } as unknown as ServerDetail);
    await w.hear(created("srv", "spiele", { content: "wer spielt?" }));
    w.state.now += 5_000;
    await w.hear(created("dm1", "dm1", { content: "hallo" }));
    expect(
      w.toast.mock.calls.map(([toast]) => (toast as MessageToast).author),
    ).toEqual(["Adi", "Ada"]);
    expect(
      w.toast.mock.calls.map(([toast]) => (toast as MessageToast).authorAvatar),
    ).toEqual(["/api/server-avatars/srv/ada/f", AVATAR]);
    expect(w.notified.map((shown) => [shown.title, shown.icon])).toEqual([
      ["Adi · #spiele · Runde", "/api/server-avatars/srv/ada/f"],
      ["Ada", AVATAR],
    ]);
  });

  // GEL-201: two servers may each have a #spiele.
  it("titles a channel's notification with its server and hands on the author's picture", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    await w.hear(created("srv", "spiele", { content: "wer spielt?" }));
    expect(w.notified[0]).toMatchObject({
      title: "Ada · #spiele · Runde",
      body: "wer spielt?",
      // GEL-514 (F13): several are titled by place.
      titleMany: "#spiele · Runde",
      bodyMany: "Ada: wer spielt?",
      channelId: "spiele",
      path: "/s/srv/c/spiele",
      icon: AVATAR,
      counted: true,
    });
    w.state.now += 5_000;
    await w.hear(
      created("srv", "spiele", { mentions: ["me"], content: "du?" }),
    );
    // GEL-514 (F12): a mention's title is the person, the place the
    // text's first line.
    expect(w.notified[1]).toMatchObject({
      title: "Ada hat dich erwähnt",
      body: "#spiele · Runde\ndu?",
    });
    // GEL-514: a direct message is titled by its author alone.
    await w.hear(created("dm1", "dm1", { content: "hallo" }));
    expect(w.notified[2]).toMatchObject({ title: "Ada", body: "hallo" });
    expect(w.notified[2]).not.toHaveProperty("titleMany");
  });

  // GEL-311: a group's author does not say where it came from.
  it("titles a group's notification with the group's name", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    const member = (id: string, name: string) => ({
      id,
      name,
      avatar_url: null,
      joined_at: "2026-12-01T00:00:00Z",
    });
    w.client.setQueryData(dmKeys.list("me", 0), [
      {
        id: "g1",
        kind: "group",
        created_at: "2026-12-01T00:00:00Z",
        name: "Wanderfreunde",
        members: [
          member("me", "Lena"),
          member("ada", "Ada"),
          member("bo", "Bo"),
        ],
      },
    ]);
    await w.hear(created("g1", "g1", { content: "Samstag?" }));
    expect(w.notified[0]).toMatchObject({
      title: "Ada · Wanderfreunde",
      body: "Samstag?",
      path: "/d/g1",
    });
    w.state.now += 5_000;
    await w.hear(
      created("g1", "g1", { mentions: ["me"], content: "Kommst du?" }),
    );
    expect(w.notified[1]).toMatchObject({
      title: "Ada hat dich erwähnt",
      body: "Wanderfreunde\nKommst du?",
    });
  });

  // GEL-211 with GEL-201: a voice channel's chat announces as GEL-211 says
  // (over its stage while the chat is closed, under its own switch), and
  // its notification takes the title parts, the count and the one cue.
  it("announces a voice channel's chat over its stage, and notifies with the server in the title", async () => {
    const stage = world({
      viewingChannelId: undefined,
      voiceChatPage: { channelId: "lobby", shown: false },
      toasts: false,
    });
    await stage.hear(created("srv", "lobby", { mentions: ["me"] }));
    expect(stage.toast).toHaveBeenCalledWith(
      expect.objectContaining({ stage: true, voiceChat: true }),
    );
    expect(stage.sound).toHaveBeenCalledOnce();
    // Its switch off: no preview, so no cue with it either.
    const off = world({
      viewingChannelId: undefined,
      voiceChatPage: { channelId: "lobby", shown: false },
      voiceChatPreview: false,
    });
    await off.hear(created("srv", "lobby", { mentions: ["me"] }));
    expect(off.toast).not.toHaveBeenCalled();
    expect(off.sound).not.toHaveBeenCalled();
    // The chat open: it is the conversation being read.
    const open = world({
      viewingChannelId: "lobby",
      voiceChatPage: { channelId: "lobby", shown: true },
    });
    await open.hear(created("srv", "lobby", { mentions: ["me"] }));
    expect(open.toast).not.toHaveBeenCalled();
    expect(open.sound).not.toHaveBeenCalled();
    // Away: a notification, titled and counted as any channel's.
    const away = world({ desktop: true, hidden: true, focused: false });
    await away.hear(created("srv", "lobby"));
    away.state.now += 1_000;
    await away.hear(created("srv", "lobby"));
    away.state.now += 4_000;
    await away.hear(created("srv", "lobby"));
    expect(away.notified.map((n) => [n.title, n.missed])).toEqual([
      ["Ada · Chat in Lobby · Runde", 0],
      ["Ada · Chat in Lobby · Runde", 1],
    ]);
    expect(away.sound).toHaveBeenCalledTimes(2);
    // A tap on it opens the chat, also through the service worker (GEL-511).
    expect(away.notified[0].path).toBe("/s/srv/c/lobby#chat");
  });

  // GEL-201 design pass: where the system shows the title on one line, a
  // long name does not push the server out.
  describe("in a forum post (GEL-272)", () => {
    const away = { desktop: true, hidden: true, focused: false };
    /** The account follows "frage" of #hilfe, whose level the row has. */
    const follows = (
      w: ReturnType<typeof world>,
      row: Partial<ReadState> = {},
    ) =>
      w.client.setQueryData<ReadState[]>(
        readKey({ userId: "me", generation: 0 }),
        [
          {
            channel_id: "frage",
            server_id: "srv",
            read_message_id: null,
            read_at: null,
            read_order: null,
            membership_at: "2026-12-01T00:00:00Z",
            latest_order: 1,
            unread_count: 0,
            mention_count: 0,
            level: "mentions",
            muted: false,
            muted_until: null,
            suppress_everyone: false,
            content_hidden: false,
            forum_id: "hilfe",
            title: "Wie richte ich mein Mikrofon ein?",
            following: true,
            ...row,
          },
        ],
      );

    it("announces a reply in a followed one like a reply to me, titled by forum and post", async () => {
      const w = world(away);
      follows(w);
      await w.hear(created("srv", "frage", { content: "Geht jetzt" }));
      expect(w.notified[0]).toMatchObject({
        title: "Ada · hilfe › Wie richte ich mein… · Runde",
        body: "Geht jetzt",
        path: "/s/srv/c/frage",
      });
      expect(w.addressed).toHaveBeenCalledOnce();
      const front = world();
      follows(front);
      await front.hear(created("srv", "frage"));
      expect(front.toast).toHaveBeenCalledOnce();
      expect(front.sound).toHaveBeenCalledOnce();
    });

    it("stays quiet where the forum is muted or on no notifications", async () => {
      for (const row of [{ muted: true }, { level: "none" as const }]) {
        const w = world(away);
        follows(w, row);
        await w.hear(created("srv", "frage"));
        expect(w.notified, JSON.stringify(row)).toEqual([]);
      }
    });

    it("stays quiet for replies in an open one that is not followed", async () => {
      const w = world(away);
      follows(w, { following: false });
      await w.hear(created("srv", "frage"));
      expect(w.notified).toEqual([]);
      expect(w.addressed).not.toHaveBeenCalled();
    });

    it("announces a mention in one it does not follow, and opens that post", async () => {
      const w = world();
      const written = created("srv", "frage", {
        content: "<@me> weißt du das?",
        mentions: ["me"],
      });
      const event = mentionEvent(
        "srv",
        written.d as { channel_id: string },
        "me",
      );
      await w.hear(event, { forumId: "hilfe", title: "Regelfrage" });
      expect(w.toast).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({
          channelLabel: "hilfe › Regelfrage · Runde",
          serverId: "srv",
          channelId: "frage",
          mentioned: true,
        }),
      );
    });

    // The post is not in the server's list, and one it does not follow has
    // no unread row: the forum's notice holds for it (GEL-264).
    it.each([
      ["the server", { channel_notices: ["hilfe"] }, []],
      [
        "the forum's unread row",
        {},
        [{ channel_id: "hilfe", content_hidden: true }],
      ],
    ])(
      "names neither author, title nor text before the forum's content warning is confirmed, as %s says",
      async (_from, notices, rows) => {
        const w = world({ desktop: true, focused: false });
        w.client.setQueryData(
          serverKeys.detail("me", 0, "srv"),
          (detail: ServerDetail | undefined) => ({
            ...detail!,
            ...notices,
            channels: detail!.channels.map((channel) => ({
              ...channel,
              content_warning: "spoiler" as const,
            })),
          }),
        );
        w.client.setQueryData(readKey({ userId: "me", generation: 0 }), rows);
        const written = created("srv", "frage", {
          content: "Er stirbt",
          mentions: ["me"],
        });
        await w.hear(
          mentionEvent("srv", written.d as { channel_id: string }, "me"),
          { forumId: "hilfe", title: "Regelfrage" },
        );
        const [popup] = w.toast.mock.calls[0]!;
        expect(popup).toMatchObject({
          author: "Neue Nachricht",
          hidden: true,
          preview: "",
          channelLabel: "hilfe · Runde",
        });
        expect(w.notified).toHaveLength(1);
        expect(JSON.stringify([popup, w.notified])).not.toMatch(
          /Er stirbt|Ada|Regelfrage/,
        );
      },
    );

    // `mp` comes also for a followed post that was quiet for 30 days; `fp`
    // follows, with which the app reads the rows and subscribes the post.
    it("announces a mention in a followed one that was quiet once", async () => {
      const w = world();
      const written = created("srv", "frage", { mentions: ["me"] });
      await w.hear(
        mentionEvent("srv", written.d as { channel_id: string }, "me"),
        { forumId: "hilfe", title: "Regelfrage" },
      );
      follows(w, { unread_count: 1, mention_count: 1 });
      await w.hear(written);
      expect(w.toast).toHaveBeenCalledOnce();
      await w.hear(created("srv", "frage"));
      expect(w.toast).toHaveBeenCalledTimes(2);
    });

    // The first reply after the quiet time reaches all its followers so.
    it("announces a reply that names nobody there as a reply", async () => {
      const w = world({ desktop: true, focused: false });
      const written = created("srv", "frage");
      await w.hear(
        mentionEvent("srv", written.d as { channel_id: string }, "me"),
        { forumId: "hilfe", title: "Regelfrage" },
      );
      expect(w.toast.mock.calls[0]![0]).toMatchObject({ mentioned: false });
      expect(w.notified[0]).toMatchObject({
        title: "Ada · hilfe › Regelfrage · Runde",
      });
    });

    // GEL-207: `@here` lists who ignores it too, and only the frame knows
    // whether the reply answers a message of theirs.
    it.each([
      ["@here noch aktuell?", false, true, false],
      ["@here noch aktuell?", false, false, true],
      ["Geht jetzt", true, true, true],
    ])(
      "tells `%s` there from a mention by name (personal: %s, @here ignored: %s)",
      async (content, personal, suppress_everyone, mentioned) => {
        const w = world();
        follows(w, { suppress_everyone });
        const written = created("srv", "frage", { content, mentions: ["me"] });
        await w.hear(
          mentionEvent("srv", written.d as { channel_id: string }, "me"),
          { forumId: "hilfe", title: "Regelfrage", personal },
        );
        expect(w.toast).toHaveBeenCalledExactlyOnceWith(
          expect.objectContaining({ mentioned }),
        );
      },
    );

    it("announces a mention that an edit adds there", async () => {
      const w = world(away);
      const late = edited(created("srv", "frage"), ["me"]);
      const event = mentionEvent(
        "srv",
        late.d as { channel_id: string; mentioned_now: string[] },
        "me",
      );
      await w.hear(event, { forumId: "hilfe", title: "Regelfrage" });
      expect(w.notified[0]).toMatchObject({
        title: "Ada hat dich erwähnt",
        path: "/s/srv/c/frage",
      });
    });
  });

  it("cuts each part of the title on its own", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    w.client.setQueryData(serverKeys.detail("me", 0, "srv"), {
      name: "Die Wohnzimmer-Runde am Sonntag",
      channels: [{ id: "spiele", name: "ankündigungen-und-termine" }],
      members: [],
    } as unknown as ServerDetail);
    await w.hear(created("srv", "spiele", { mentions: ["me"] }));
    expect(w.notified[0]).toMatchObject({
      title: "Ada hat dich erwähnt",
      titleMany: "#ankündigungen-und-t… · Die Wohnzimmer-Runde…",
    });
    expect(w.notified[0].body.split("\n")[0]).toBe(
      "#ankündigungen-und-t… · Die Wohnzimmer-Runde…",
    );
  });

  it("names no place, the server included, where notifications hide the content", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    w.client.setQueryData(privacyKey({ userId: "me", generation: 0 }), {
      hide_content: true,
    });
    await w.hear(created("srv", "spiele", { content: "geheim" }));
    expect(w.notified[0]).toMatchObject({
      title: "Neue Nachricht von Ada",
      body: "",
      titleMany: "Neue Nachrichten von Ada",
      noCount: true,
    });
    expect(w.notified[0]).not.toHaveProperty("bodyMany");
  });

  // GEL-217: a mention added by an edit is announced as a new one, as of
  // the edit, under the conversation's level; once however often the event
  // comes, and never for an edit that names me no more than before.
  it("announces a mention an edit adds as a new one, once", async () => {
    const w = world({ desktop: true, hidden: true, focused: false });
    // At "mentions" a message that names nobody raises nothing.
    w.client.setQueryData(settingsKey({ userId: "me", generation: 0 }), [
      {
        scope: "server",
        id: "srv",
        level: "mentions",
        muted: false,
        muted_until: null,
        voice: false,
      },
    ]);
    const message = created("srv", "spiele");
    await w.hear(message);
    await w.hear(edited(message, [], 10_000, "hallo!"));
    expect(w.toast).not.toHaveBeenCalled();
    expect(w.notified).toEqual([]);

    // Long after the message, but live as of the edit.
    w.state.now = NOW + 120_000;
    const mention = edited(message, ["me"], 120_000);
    await w.hear(mention);
    expect(w.toast).toHaveBeenCalledOnce();
    expect(w.toast.mock.calls[0]![0]).toMatchObject({
      mentioned: true,
      preview: "@Ich hallo",
    });
    expect(w.notified).toHaveLength(1);
    expect(w.notified[0]).toMatchObject({
      title: "Ada hat dich erwähnt",
      messageId: (message.d as { id: string }).id,
      createdAt: new Date(NOW + 120_000).toISOString(),
    });
    expect(w.addressed).toHaveBeenCalledOnce();

    w.state.now += 10_000;
    await w.hear(mention);
    // Someone else's new mention is no news to me.
    await w.hear(edited(created("srv", "spiele"), ["bob"], 120_000));
    expect(w.toast).toHaveBeenCalledOnce();
    expect(w.notified).toHaveLength(1);
  });

  // GEL-207: where @everyone and @here are ignored, they raise what any
  // message raises, and only a mention by name counts as one.
  it("treats @everyone and @here as an ordinary message where the server ignores them", async () => {
    const crowd = () => [
      created("srv", "spiele", {
        content: "@everyone Essen!",
        mention_everyone: true,
      }),
      created("srv", "spiele", { content: "@here Essen!", mentions: ["me"] }),
    ];
    const byName = () =>
      created("srv", "spiele", { content: "Hi <@me>", mentions: ["me"] });

    // From the unread row: on "Nur @Erwähnungen" the crowd raises nothing.
    const row = world();
    row.client.setQueryData(readKey({ userId: "me", generation: 0 }), [
      {
        channel_id: "spiele",
        server_id: "srv",
        unread_count: 0,
        mention_count: 0,
        level: "mentions",
        muted: false,
        muted_until: null,
        suppress_everyone: true,
      },
    ]);
    for (const heard of crowd()) await row.hear(heard);
    expect(row.toast).not.toHaveBeenCalled();
    expect(row.addressed).not.toHaveBeenCalled();
    await row.hear(byName());
    expect(row.toast).toHaveBeenCalledOnce();
    expect(row.toast.mock.calls[0]![0]).toMatchObject({ mentioned: true });

    // A channel too new for a row follows its server's setting.
    const fresh = world();
    fresh.client.setQueryData(settingsKey({ userId: "me", generation: 0 }), [
      {
        scope: "server",
        id: "srv",
        level: "mentions",
        muted: false,
        muted_until: null,
        voice: false,
        suppress_everyone: true,
      },
    ]);
    for (const heard of crowd()) await fresh.hear(heard);
    expect(fresh.toast).not.toHaveBeenCalled();
    await fresh.hear(byName());
    expect(fresh.toast).toHaveBeenCalledOnce();

    // On "Alle Nachrichten" the crowd pops up as any message, no mention.
    const all = world();
    all.client.setQueryData(settingsKey({ userId: "me", generation: 0 }), [
      {
        scope: "server",
        id: "srv",
        level: "all",
        muted: false,
        muted_until: null,
        voice: false,
        suppress_everyone: true,
      },
    ]);
    for (const heard of crowd()) await all.hear(heard);
    expect(all.toast).toHaveBeenCalledTimes(2);
    expect(all.toast.mock.calls.map(([toast]) => toast.mentioned)).toEqual([
      false,
      false,
    ]);
    expect(all.sound).not.toHaveBeenCalled();
    // An edit that adds only @here is an edit, not news.
    const message = created("srv", "spiele");
    await all.hear(message);
    await all.hear(edited(message, ["me"], 10_000, "@here Essen!"));
    expect(all.toast).toHaveBeenCalledTimes(3);
  });

  // GEL-201: the moment to offer notifications (pwa/notificationOffer.ts).
  it("reports a direct message or a mention, and nothing else, as written to me", async () => {
    const w = world();
    await w.hear(created("srv", "spiele"));
    await w.hear(created("dm1", "dm1", { author: "me" }));
    // A replay after a reconnect is no news.
    await w.hear(
      created("dm1", "dm1", {
        created_at: new Date(NOW - 60_000).toISOString(),
      }),
    );
    expect(w.addressed).not.toHaveBeenCalled();
    await w.hear(created("dm1", "dm1"));
    expect(w.addressed).toHaveBeenCalledOnce();
    // Also in the conversation being read: notifications are for when it
    // is not.
    await w.hear(created("srv", "lesen", { mentions: ["me"] }));
    expect(w.addressed).toHaveBeenCalledTimes(2);
  });
});
