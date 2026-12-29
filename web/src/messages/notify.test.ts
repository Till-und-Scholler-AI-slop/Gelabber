import { describe, expect, it } from "vitest";

import {
  conversationPath,
  isConversationPath,
  joinRequestsPath,
  OWN_REQUESTS_PATH,
  isDmTopic,
  createNotificationDedupe,
  createNotificationPacing,
  messageNotificationDecision,
  messageSoundInFront,
  notificationPermissionText,
  messagePreview,
  previewText,
  shouldToastMessage,
  stackOnto,
  voiceChatTarget,
} from "./notify.ts";

describe("message toast rules", () => {
  it("announces a replayed old message neither as toast nor on the desktop", () => {
    const base = {
      toastEnabled: true,
      desktopEnabled: true,
      hidden: true,
      type: "c" as const,
      own: false,
      channelId: "c1",
      viewingChannelId: "c2",
    };
    expect(messageNotificationDecision({ ...base, ageMs: 29_000 })).toEqual({
      toast: true,
      desktop: true,
    });
    // Back on a server after hours: its cursors resume and replay.
    expect(
      messageNotificationDecision({ ...base, ageMs: 3 * 60 * 60 * 1000 }),
    ).toEqual({ toast: false, desktop: false });
  });

  it("shows nothing while do not disturb lasts (#590)", () => {
    const base = {
      toastEnabled: true,
      desktopEnabled: true,
      hidden: true,
      type: "c" as const,
      own: false,
      channelId: "c1",
      viewingChannelId: "c2",
    };
    expect(
      messageNotificationDecision({ ...base, doNotDisturb: true }),
    ).toEqual({ toast: false, desktop: false });
    expect(
      messageNotificationDecision({ ...base, doNotDisturb: false }),
    ).toEqual({ toast: true, desktop: true });
  });

  it("delivers desktop messages independently, including the hidden open chat", () => {
    const base = {
      toastEnabled: false,
      desktopEnabled: true,
      hidden: true,
      type: "c" as const,
      own: false,
      channelId: "c1",
      viewingChannelId: "c1",
    };
    expect(messageNotificationDecision(base)).toEqual({
      toast: false,
      desktop: true,
    });
    expect(
      messageNotificationDecision({ ...base, hidden: false }).desktop,
    ).toBe(false);
    expect(
      messageNotificationDecision({ ...base, hidden: false, focused: true })
        .desktop,
    ).toBe(false);
    expect(messageNotificationDecision({ ...base, own: true }).desktop).toBe(
      false,
    );
    expect(messageNotificationDecision({ ...base, type: "e" }).desktop).toBe(
      false,
    );
    expect(
      messageNotificationDecision({ ...base, desktopEnabled: false }).desktop,
    ).toBe(false);
    expect(
      messageNotificationDecision({
        ...base,
        toastEnabled: true,
        viewingChannelId: "c2",
        desktopEnabled: false,
      }),
    ).toEqual({ toast: true, desktop: false });
  });

  // Behind another window, on a second monitor, the desktop app not in front:
  // the window is visible, but nobody reads it, so the message stays unread.
  it("notifies a visible window without focus, the open chat included", () => {
    const base = {
      toastEnabled: true,
      desktopEnabled: true,
      hidden: false,
      focused: false,
      type: "c" as const,
      own: false,
      channelId: "c1",
      viewingChannelId: "c1",
    };
    expect(messageNotificationDecision(base)).toEqual({
      toast: false,
      desktop: true,
    });
    expect(
      messageNotificationDecision({ ...base, viewingChannelId: "c2" }),
    ).toEqual({ toast: true, desktop: true });
    expect(messageNotificationDecision({ ...base, own: true }).desktop).toBe(
      false,
    );
    expect(
      messageNotificationDecision({ ...base, desktopEnabled: false }).desktop,
    ).toBe(false);
  });

  it("does not replay delivery and bounds session deduplication", () => {
    const first = createNotificationDedupe(2);
    expect(first("c", "m1")).toBe(true);
    expect(first("c", "m1")).toBe(false);
    expect(first("other", "m1")).toBe(true);
    expect(first("c", "m2")).toBe(true);
    expect(first("c", "m1")).toBe(true);
  });
  it("paces system notifications per conversation", () => {
    const pacing = createNotificationPacing(5_000);
    expect(pacing.take("c", 1_000)).toBe(true);
    expect(pacing.take("c", 5_999)).toBe(false);
    expect(pacing.take("other", 5_999)).toBe(true);
    expect(pacing.take("c", 6_000)).toBe(true);
    // A refused turn does not push the next one out.
    expect(pacing.take("c", 10_999)).toBe(false);
    expect(pacing.take("c", 11_000)).toBe(true);
  });

  // The conversation was on screen in another window, so nothing was shown
  // for the message. That window may be gone a second later.
  it("gives a turn back that announced nothing", () => {
    const pacing = createNotificationPacing(5_000);
    expect(pacing.take("c", 1_000)).toBe(true);
    pacing.giveBack("c", 1_000);
    expect(pacing.take("c", 2_000)).toBe(true);
    // Only its own turn: a later one of the conversation stands.
    pacing.giveBack("c", 1_000);
    pacing.giveBack("other", 2_000);
    expect(pacing.take("c", 3_000)).toBe(false);
  });

  it("skips own messages, edits, the open channel, and a disabled setting", () => {
    const base = {
      enabled: true,
      type: "c" as const,
      own: false,
      channelId: "c1",
      viewingChannelId: "c2",
    };
    expect(shouldToastMessage(base)).toBe(true);
    expect(shouldToastMessage({ ...base, own: true })).toBe(false);
    expect(shouldToastMessage({ ...base, type: "e" })).toBe(false);
    expect(shouldToastMessage({ ...base, viewingChannelId: "c1" })).toBe(false);
    expect(shouldToastMessage({ ...base, enabled: false })).toBe(false);
    expect(shouldToastMessage({ ...base, viewingChannelId: undefined })).toBe(
      true,
    );
  });

  it("treats protocol s === c as a DM and truncates previews", () => {
    expect(isDmTopic("dm-1", "dm-1")).toBe(true);
    expect(isDmTopic("srv", "c1")).toBe(false);
    expect(previewText("  hallo  welt  ", false)).toBe("hallo welt");
    expect(previewText("", true)).toBe("Datei");
    expect(previewText("x".repeat(200), false).endsWith("…")).toBe(true);
    expect(previewText("x".repeat(200), false).length).toBeLessThanOrEqual(140);
    const letters = "a".repeat(136);
    expect(previewText(`${letters}😀 und mehr`, false)).toBe(`${letters}…`);
  });

  it("names a voice message by its length", () => {
    const voice = {
      id: "a1",
      filename: "Sprachnachricht.webm",
      content_type: "audio/webm",
      size: 9,
      voice: { duration_ms: 42_000, waveform: "" },
    };
    expect(messagePreview({ attachments: [voice] }, "")).toBe(
      "Sprachnachricht (0:42)",
    );
  });

  it("names a spoiler file only as one (GEL-112)", () => {
    const files = [
      { id: "a", filename: "tod.png", content_type: "image/png", size: 1 },
      { id: "b", filename: "b.txt", content_type: "text/plain", size: 1 },
    ];
    const hidden = files.map((file) => ({ ...file, spoiler: file.id === "b" }));
    expect(messagePreview({ attachments: files }, "")).toBe("Datei");
    expect(messagePreview({ attachments: hidden }, "")).toBe("Spoiler");
    expect(messagePreview({ attachments: hidden }, "Schaut")).toBe("Schaut");
  });

  it("addresses a notification tap to the conversation and nothing else", () => {
    const channel = conversationPath(false, "srv-1", "c-1");
    const dm = conversationPath(true, "dm-1", "dm-1");
    expect(channel).toBe("/s/srv-1/c/c-1");
    expect(dm).toBe("/d/dm-1");
    expect(isConversationPath(channel)).toBe(true);
    expect(isConversationPath(dm)).toBe(true);
    // Ids are opaque: one that could change the address is escaped.
    expect(conversationPath(true, "x", "a/b?c#d")).toBe("/d/a%2Fb%3Fc%23d");
    // A voice channel's chat: its page with the chat open (GEL-511).
    const voiceChat = conversationPath(false, "srv-1", "v-1", true);
    expect(voiceChat).toBe("/s/srv-1/c/v-1#chat");
    expect(isConversationPath(voiceChat)).toBe(true);
    // A ring's push (GEL-202): the page answers it, and opens no chat.
    const ring = `${conversationPath(false, "srv-1", "v-1")}#ring`;
    expect(isConversationPath(ring)).toBe(true);
    expect(voiceChatTarget(ring)).toBe(null);
    // A conversation's call rings there (GEL-322).
    expect(isConversationPath(`${dm}#ring`)).toBe(true);
    // New join requests lead to their queue (GEL-146).
    const queue = joinRequestsPath("srv-1");
    expect(queue).toBe("/s/srv-1/settings#server-settings-beitrittsanfragen");
    expect(isConversationPath(queue)).toBe(true);
    // So does a declined request, to the page of the own ones (GEL-813).
    expect(isConversationPath(OWN_REQUESTS_PATH)).toBe(true);
    // The running app goes to the page and asks for the chat itself.
    expect(voiceChatTarget(voiceChat)).toEqual({
      page: "/s/srv-1/c/v-1",
      channelId: "v-1",
    });
    expect(voiceChatTarget(conversationPath(false, "s", "a b", true))).toEqual({
      page: "/s/s/c/a%20b",
      channelId: "a b",
    });
    // A reminder leads to its message (GEL-120).
    expect(conversationPath(true, "dm-1", "dm-1", false, "m-1")).toBe(
      "/d/dm-1?m=m-1",
    );
    const reminder = conversationPath(false, "srv-1", "v-1", true, "m-1");
    expect(reminder).toBe("/s/srv-1/c/v-1?m=m-1#chat");
    for (const path of ["/d/dm-1?m=m-1", "/s/srv-1/c/c-1?m=m-1", reminder])
      expect(isConversationPath(path)).toBe(true);
    expect(voiceChatTarget(reminder)).toEqual({
      page: "/s/srv-1/c/v-1?m=m-1",
      channelId: "v-1",
    });
    for (const other of [channel, dm, "/d/dm-1#chat", "/s/s/c/%E0%A4%A#chat"])
      expect(voiceChatTarget(other)).toBe(null);
    for (const other of [
      "/d/dm-1#chat",
      "/s/srv-1/c/c-1#other",
      "/s/srv-1/c/c-1#chat#chat",
      "/",
      "/settings",
      "/join-requests/extra",
      "/s/srv-1",
      "/s/srv-1/settings",
      "/s/srv-1/settings#other",
      "/s/srv-1/c/c-1/extra",
      "/d/dm-1?next=/x",
      "/d/dm-1?m=m-1&next=/x",
      "/d/dm-1?m=/x",
      "//evil.example/d/x",
      "https://evil.example/d/x",
      "d/dm-1",
      undefined,
      42,
    ]) {
      expect(isConversationPath(other)).toBe(false);
    }
  });

  it("explains the permission state for the device at hand", () => {
    const browser = { secure: true, ios: false, standalone: false };
    expect(notificationPermissionText("granted", browser)).toContain("erlaubt");
    expect(notificationPermissionText("default", browser)).toContain(
      "Erlaubnis",
    );
    // Blocked: only the steps of this device (the state line says
    // "Vom Browser blockiert", NotificationPermission.tsx).
    expect(notificationPermissionText("denied", browser)).toBe(
      "Klicke auf das Symbol links neben der Adresse und erlaube Benachrichtigungen. Danach geht der Schalter wieder.",
    );
    expect(
      notificationPermissionText("denied", { ...browser, mobile: true }),
    ).toContain("Website-Einstellungen des Browsers");
    expect(notificationPermissionText("unsupported", browser)).toBe(
      "Dieser Browser unterstützt hier keine Desktop-Benachrichtigungen.",
    );
    // Safari on iOS only has notifications in the Home Screen app.
    const iphone = { ...browser, ios: true };
    expect(notificationPermissionText("unsupported", iphone)).toContain(
      "Home-Bildschirm",
    );
    expect(
      notificationPermissionText("unsupported", {
        ...iphone,
        standalone: true,
      }),
    ).not.toContain("Home-Bildschirm");
    // Plain HTTP: browsers report "denied", but no site setting can fix it.
    for (const state of ["denied", "unsupported"] as const) {
      const text = notificationPermissionText(state, {
        ...iphone,
        secure: false,
      });
      expect(text).toContain("HTTPS");
      expect(text).not.toContain("Symbol links neben der Adresse");
    }
  });

  it("stacks bursts on the same channel and not after the window", () => {
    const open = [{ id: 1, channelId: "c1", at: 1_000, count: 1 }];
    expect(stackOnto(open, "c1", 1_500)?.id).toBe(1);
    expect(stackOnto(open, "c1", 4_000)).toBeNull();
    expect(stackOnto(open, "c2", 1_100)).toBeNull();
  });
});

// GEL-201. What the cue does once it plays is in useMessageToasts.test.ts.
describe("the cue without a system notification", () => {
  const dm = {
    toast: true,
    hidden: false,
    focused: true,
    type: "c" as const,
    own: false,
    dm: true,
    mentioned: false,
    channelId: "c1",
    viewingChannelId: "c2",
    openConversationSound: false,
    announcedElsewhere: false,
  };

  it("plays only in the window in front, where no notification shows", () => {
    expect(messageSoundInFront(dm)).toBe(true);
    // Behind another window or hidden, the notification brings the cue:
    // twice would be once too often, and so would every window of the app.
    expect(messageSoundInFront({ ...dm, focused: false })).toBe(false);
    expect(messageSoundInFront({ ...dm, hidden: true })).toBe(false);
  });

  it("needs the popup, and a message written to me by name", () => {
    expect(messageSoundInFront({ ...dm, toast: false })).toBe(false);
    expect(messageSoundInFront({ ...dm, dm: false })).toBe(false);
    expect(messageSoundInFront({ ...dm, dm: false, mentioned: true })).toBe(
      true,
    );
  });

  // #590: do not disturb silences the cue wherever it would play.
  it("does not play in do not disturb, not for the open conversation either", () => {
    expect(messageSoundInFront({ ...dm, doNotDisturb: true })).toBe(false);
    const open = { ...dm, viewingChannelId: "c1", openConversationSound: true };
    expect(messageSoundInFront(open)).toBe(true);
    expect(messageSoundInFront({ ...open, doNotDisturb: true })).toBe(false);
  });

  it("does not play for a replay, an edit or a delete", () => {
    expect(messageSoundInFront({ ...dm, ageMs: 29_000 })).toBe(true);
    expect(messageSoundInFront({ ...dm, ageMs: 30_000 })).toBe(false);
    expect(messageSoundInFront({ ...dm, type: "e" })).toBe(false);
    expect(messageSoundInFront({ ...dm, type: "d" })).toBe(false);
  });
});
