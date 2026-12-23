import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError, api } from "../api/client.ts";
import { useSession } from "../auth/session.ts";
import { scopeGeneration } from "../auth/scope.ts";
import { closeMessageNotifications } from "../pwa/notifications.ts";
import {
  getNotificationPrivacy,
  hidesContent,
  messageNotificationText,
  putNotificationPrivacy,
  notificationText,
  privacyKey,
  titlePart,
  refreshNotificationPrivacy,
  type NotificationPrivacy,
} from "./notificationPrivacy.ts";

vi.mock("../pwa/notifications.ts", () => ({
  closeMessageNotifications: vi.fn(() => Promise.resolve()),
}));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: vi.fn(),
}));

// GEL-231: the account's choice for reactions to its messages travels
// with the switch; GEL-235: so do its Live notices.
describe("the account's notification settings", () => {
  afterEach(() => vi.mocked(api).mockReset());

  it("reads where reactions are announced and the Live notices", async () => {
    vi.mocked(api).mockResolvedValueOnce({
      hide_content: true,
      reactions: "all",
      live_notices: false,
    });
    expect(await getNotificationPrivacy()).toEqual({
      hide_content: true,
      reactions: "all",
      live_notices: false,
    });
  });

  it("sends the choice with the switch", async () => {
    vi.mocked(api).mockResolvedValueOnce({
      hide_content: false,
      reactions: "off",
      live_notices: true,
    });
    expect(
      await putNotificationPrivacy({ hide_content: false, reactions: "off" }),
    ).toEqual({ hide_content: false, reactions: "off", live_notices: true });
    expect(api).toHaveBeenCalledWith("/notification-privacy", {
      method: "PUT",
      body: { hide_content: false, reactions: "off" },
    });
  });
});

const shown = {
  author: "Ada",
  dm: false,
  mentioned: true,
  label: "#allgemein · Runde",
  preview: "@Bob das Passwort ist hunter2",
};

// GEL-514: Rafi's decisions on F12, F13 and F14, and a direct message
// titled by its author alone.
describe("notificationText", () => {
  it("titles a mention by the person and puts the place first in the text", () => {
    expect(notificationText(false, shown)).toEqual({
      title: "Ada hat dich erwähnt",
      body: "#allgemein · Runde\n@Bob das Passwort ist hunter2",
      titleMany: "#allgemein · Runde",
      bodyMany: "Ada: @Bob das Passwort ist hunter2",
    });
  });

  it("titles a channel's message by author and place, several by place", () => {
    expect(notificationText(false, { ...shown, mentioned: false })).toEqual({
      title: "Ada · #allgemein · Runde",
      body: "@Bob das Passwort ist hunter2",
      titleMany: "#allgemein · Runde",
      bodyMany: "Ada: @Bob das Passwort ist hunter2",
    });
  });

  it("titles a direct message by its author alone", () => {
    expect(
      notificationText(false, {
        ...shown,
        dm: true,
        mentioned: false,
        label: "Direktnachricht",
      }),
    ).toEqual({ title: "Ada", body: "@Bob das Passwort ist hunter2" });
  });

  it("says only who wrote when the content is hidden, never a count", () => {
    for (const dm of [false, true])
      expect(notificationText(true, { ...shown, dm })).toEqual({
        title: "Neue Nachricht von Ada",
        body: "",
        // GEL-201 design pass: once it stands for several messages.
        titleMany: "Neue Nachrichten von Ada",
        noCount: true,
      });
  });

  // GEL-264
  it("says only where before a content warning is confirmed, and who when the content is hidden", () => {
    const unconfirmed = { ...shown, dm: false, unconfirmed: true };
    expect(notificationText(false, unconfirmed)).toEqual({
      title: `Neue Nachricht in ${shown.label}`,
      body: "",
      titleMany: `Neue Nachrichten in ${shown.label}`,
      noCount: true,
    });
    expect(notificationText(true, unconfirmed).title).toBe(
      "Neue Nachricht von Ada",
    );
  });
});

// GEL-201 design pass: one long name does not push the others out of a
// title the system shows on one line.
describe("titlePart", () => {
  it("keeps up to 20 characters and cuts the rest with an ellipsis", () => {
    expect(titlePart("#allgemein")).toBe("#allgemein");
    expect(titlePart("x".repeat(20))).toBe("x".repeat(20));
    expect(titlePart("Die Wohnzimmer-Runde am Sonntag")).toBe(
      "Die Wohnzimmer-Runde…",
    );
    // No space before the ellipsis, and a character is not split.
    expect(titlePart("Maximilian Alexander Müller")).toBe(
      "Maximilian Alexander…",
    );
    expect(titlePart("Wohnzimmer Runde 🎮🎮🎮🎮🎮")).toBe(
      "Wohnzimmer Runde 🎮🎮🎮…",
    );
    expect(titlePart("Die Runde am Montag zu")).toBe("Die Runde am Montag…");
  });
});

describe("hidesContent", () => {
  it("follows the account's switch once it is known", () => {
    expect(
      hidesContent({
        data: { hide_content: true, reactions: "dms", live_notices: true },
        error: null,
        isInvalidated: false,
      }),
    ).toBe(true);
    expect(
      hidesContent({
        data: { hide_content: false, reactions: "dms", live_notices: true },
        error: null,
        isInvalidated: false,
      }),
    ).toBe(false);
  });

  it("hides while the switch is not known yet", () => {
    expect(hidesContent(undefined)).toBe(true);
    expect(
      hidesContent({ data: undefined, error: null, isInvalidated: false }),
    ).toBe(true);
  });

  it("hides while another device's change is being fetched", () => {
    expect(
      hidesContent({
        data: { hide_content: false, reactions: "dms", live_notices: true },
        error: null,
        isInvalidated: true,
      }),
    ).toBe(true);
  });

  it("hides when the last fetch failed, even with an older answer", () => {
    const offline = new ApiError("network", 0, "offline");
    expect(
      hidesContent({ data: undefined, error: offline, isInvalidated: true }),
    ).toBe(true);
    expect(
      hidesContent({
        data: { hide_content: false, reactions: "dms", live_notices: true },
        error: offline,
        isInvalidated: true,
      }),
    ).toBe(true);
    const busy = new ApiError("internal", 500, "busy");
    expect(
      hidesContent({ data: undefined, error: busy, isInvalidated: true }),
    ).toBe(true);
  });

  it("hides when the server answers 404 for the switch", () => {
    const missing = new ApiError("not_found", 404, "not found");
    expect(
      hidesContent({ data: undefined, error: missing, isInvalidated: true }),
    ).toBe(true);
  });
});

describe("refreshNotificationPrivacy", () => {
  afterEach(() => {
    useSession.setState({ status: "anonymous", user: null });
    vi.mocked(closeMessageNotifications).mockClear();
  });

  async function refreshed(before: boolean, after: boolean) {
    useSession.setState({
      status: "authenticated",
      user: {
        id: "u1",
        email: "ada@example.com",
        name: "Ada",
        username: "ada",
        username_chosen: true,
        avatar_url: null,
        created_at: "2026-01-01T00:00:00.000Z",
        locale: "de",
      },
    });
    const stamp = { userId: "u1", generation: scopeGeneration() };
    const client = new QueryClient();
    client.setQueryData<NotificationPrivacy>(privacyKey(stamp), {
      hide_content: before,
      reactions: "dms",
      live_notices: true,
    });
    // An active query, as on a page that shows notifications.
    const stop = new QueryObserver(client, {
      queryKey: privacyKey(stamp),
      queryFn: () => ({
        hide_content: after,
        reactions: "dms",
        live_notices: true,
      }),
      staleTime: Infinity,
    }).subscribe(() => {});
    await refreshNotificationPrivacy(client, stamp);
    stop();
    return client.getQueryData<NotificationPrivacy>(privacyKey(stamp));
  }

  it("takes down what this device shows once another one turns it on", async () => {
    expect(await refreshed(false, true)).toEqual({
      hide_content: true,
      reactions: "dms",
      live_notices: true,
    });
    expect(closeMessageNotifications).toHaveBeenCalledWith({ user: "u1" });
  });

  it("leaves notifications alone when nothing turned it on", async () => {
    await refreshed(true, true);
    await refreshed(true, false);
    await refreshed(false, false);
    expect(closeMessageNotifications).not.toHaveBeenCalled();
  });
});

// The text `useMessageToasts` gives the page's own notification, read from
// the query cache as the hook does.
describe("messageNotificationText", () => {
  const stamp = { userId: "u1", generation: 0 };
  const message = {
    author: "Ada",
    dm: false,
    mentioned: true,
    label: "#allgemein",
    preview: "@Bob das Passwort ist hunter2",
  };
  const hidden = {
    title: "Neue Nachricht von Ada",
    body: "",
    titleMany: "Neue Nachrichten von Ada",
    noCount: true,
  };

  it("hides the message while the switch is not loaded yet", () => {
    expect(messageNotificationText(new QueryClient(), stamp, message)).toEqual(
      hidden,
    );
  });

  it("shows the full text when the account does not hide it", () => {
    const client = new QueryClient();
    client.setQueryData<NotificationPrivacy>(privacyKey(stamp), {
      hide_content: false,
      reactions: "dms",
      live_notices: true,
    });
    expect(messageNotificationText(client, stamp, message)).toEqual({
      title: "Ada hat dich erwähnt",
      body: "#allgemein\n@Bob das Passwort ist hunter2",
      titleMany: "#allgemein",
      bodyMany: "Ada: @Bob das Passwort ist hunter2",
    });
  });

  it("hides the message when the account hides it", () => {
    const client = new QueryClient();
    client.setQueryData<NotificationPrivacy>(privacyKey(stamp), {
      hide_content: true,
      reactions: "dms",
      live_notices: true,
    });
    expect(messageNotificationText(client, stamp, message)).toEqual(hidden);
  });

  it("cuts a long author's name", () => {
    const client = new QueryClient();
    client.setQueryData<NotificationPrivacy>(privacyKey(stamp), {
      hide_content: false,
      reactions: "dms",
      live_notices: true,
    });
    const long = { ...message, author: "Maximilian Alexander Müller" };
    const text = messageNotificationText(client, stamp, long);
    expect(text.title).toBe("Maximilian Alexander… hat dich erwähnt");
    expect(text.bodyMany).toBe(
      "Maximilian Alexander…: @Bob das Passwort ist hunter2",
    );
  });

  it("reads the switch of the account the notification is for", () => {
    const client = new QueryClient();
    client.setQueryData<NotificationPrivacy>(
      privacyKey({ userId: "someone-else", generation: 0 }),
      { hide_content: false, reactions: "dms", live_notices: true },
    );
    expect(messageNotificationText(client, stamp, message)).toEqual(hidden);
  });
});
