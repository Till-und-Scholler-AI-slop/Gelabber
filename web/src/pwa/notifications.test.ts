import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  type Mock,
  vi,
} from "vitest";

import {
  closeMessageNotifications,
  CUE_GAP_MS,
  followNotificationTaps,
  NOTIFICATION_OPEN,
  oneCue,
  showMessageNotification,
  silenceWhileViewing,
} from "./notifications.ts";
import { useInstallation } from "./install.ts";
import { activeServiceWorker } from "./register.ts";

vi.mock("./register.ts", () => ({ activeServiceWorker: vi.fn() }));
const registration = vi.mocked(activeServiceWorker);

// Windows that say they show a conversation; each test's are closed after it.
const windows: (() => void)[] = [];

beforeEach(() => {
  registration.mockReset().mockResolvedValue(undefined);
  useInstallation.setState({ mobile: false });
});
afterEach(async () => {
  vi.useRealTimers();
  for (const close of windows.splice(0)) close();
  await closeMessageNotifications({ user: "user-1" });
  vi.unstubAllGlobals();
});

const message = {
  title: "Ada · #allgemein",
  body: "Hallo",
  channelId: "chan",
  messageId: "msg-1",
  createdAt: "2026-10-09T12:00:00.000001Z",
  path: "/s/srv/c/chan",
  user: "user-1",
};

/** Page-level API as browsers expose it; phones throw from the constructor. */
function pageApi(permission = "granted", phone = false) {
  const created: {
    title: string;
    options: Record<string, unknown>;
    onclick: (() => void) | null;
    close: ReturnType<typeof vi.fn>;
  }[] = [];
  class Api {
    static permission = permission;
    onclick: (() => void) | null = null;
    close = vi.fn();
    constructor(
      public title: string,
      public options: Record<string, unknown>,
    ) {
      if (phone) throw new TypeError("Illegal constructor");
      created.push(this);
    }
  }
  vi.stubGlobal("Notification", Api);
  return created;
}

function worker(
  shown: { tag: string; data?: unknown; close: () => void }[] = [],
) {
  const active = {
    showNotification: vi.fn().mockResolvedValue(undefined),
    getNotifications: vi.fn(async (filter?: { tag: string }) =>
      shown.filter((one) => !filter || one.tag === filter.tag),
    ),
  };
  registration.mockResolvedValue(
    active as unknown as ServiceWorkerRegistration,
  );
  return active;
}

describe("message notifications", () => {
  // On a phone the notification is the only thing that tells of a message:
  // the app has no message sound, and the phone is in a pocket. `silent` was
  // carried over from the desktop path, where the banner pops up anyway.
  it("goes through the service worker on a phone, with sound and for every message", async () => {
    useInstallation.setState({ mobile: true });
    const created = pageApi("granted", true);
    const active = worker();
    const onClick = vi.fn();
    expect(await showMessageNotification(message, onClick)).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledExactlyOnceWith(
      "Ada · #allgemein",
      {
        body: "Hallo",
        silent: false,
        tag: "gelabber:user-1:chan",
        // The next message of the conversation replaces this one. Without
        // `renotify` it would do so without a sound.
        renotify: true,
        icon: "/icons/icon-192.png",
        badge: "/icons/badge-96.png",
        data: {
          path: "/s/srv/c/chan",
          user: "user-1",
          message: "msg-1",
          at: "2026-10-09T12:00:00.000001Z",
        },
      },
    );
    expect(created).toEqual([]);
    expect(onClick).not.toHaveBeenCalled();
  });

  it("stays silent through the worker of a desktop browser, as before", async () => {
    const created = pageApi();
    const active = worker();
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledExactlyOnceWith(
      "Ada · #allgemein",
      {
        body: "Hallo",
        silent: true,
        tag: "gelabber:user-1:chan",
        renotify: false,
        icon: "/icons/icon-192.png",
        badge: "/icons/badge-96.png",
        data: {
          path: "/s/srv/c/chan",
          user: "user-1",
          message: "msg-1",
          at: "2026-10-09T12:00:00.000001Z",
        },
      },
    );
    expect(created).toEqual([]);
  });

  // Every window of the account hears the message. Shown twice it would
  // sound twice on a phone.
  it("announces a message once, whichever window is first", async () => {
    useInstallation.setState({ mobile: true });
    pageApi("granted", true);
    const onScreen: { tag: string; data?: unknown; close: () => void }[] = [];
    const active = worker(onScreen);
    active.showNotification.mockImplementation(
      async (_title: string, options: { tag: string; data: unknown }) => {
        // As a browser does it: the list has it once the promise resolves.
        await new Promise((resolve) => setTimeout(resolve, 5));
        const same = onScreen.findIndex((one) => one.tag === options.tag);
        if (same >= 0) onScreen.splice(same, 1);
        onScreen.push({ tag: options.tag, data: options.data, close: vi.fn() });
      },
    );
    // Two windows at the same moment.
    expect(
      await Promise.all([
        showMessageNotification(message, vi.fn()),
        showMessageNotification(message, vi.fn()),
      ]),
    ).toEqual(["worker", "none"]);
    // One that hears it later, as after a reconnect.
    expect(await showMessageNotification(message, vi.fn())).toBe("none");
    expect(active.showNotification).toHaveBeenCalledOnce();

    // The next message of the conversation, and another conversation.
    const next = {
      ...message,
      messageId: "msg-2",
      createdAt: "2026-10-09T12:00:01Z",
      body: "Noch da?",
    };
    expect(await showMessageNotification(next, vi.fn())).toBe("worker");
    expect(
      await showMessageNotification({ ...message, channelId: "dm" }, vi.fn()),
    ).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledTimes(3);
    expect(onScreen.map((one) => one.data)).toEqual([
      {
        path: "/s/srv/c/chan",
        user: "user-1",
        message: "msg-2",
        at: "2026-10-09T12:00:01Z",
      },
      {
        path: "/s/srv/c/chan",
        user: "user-1",
        message: "msg-1",
        at: "2026-10-09T12:00:00.000001Z",
      },
    ]);
  });

  // A window that was offline catches up and hears M1 and M2 late, after
  // another window has announced both.
  it("does not announce an older message over a newer one", async () => {
    useInstallation.setState({ mobile: true });
    pageApi("granted", true);
    const onScreen: { tag: string; data?: unknown; close: () => void }[] = [];
    const active = worker(onScreen);
    active.showNotification.mockImplementation(
      async (_title: string, options: { tag: string; data: unknown }) => {
        const same = onScreen.findIndex((one) => one.tag === options.tag);
        if (same >= 0) onScreen.splice(same, 1);
        onScreen.push({ tag: options.tag, data: options.data, close: vi.fn() });
      },
    );
    const m1 = message;
    // Same millisecond, later by the database's finer digits.
    const m2 = {
      ...message,
      messageId: "msg-2",
      createdAt: "2026-10-09T12:00:00.000002Z",
      body: "Noch da?",
    };
    expect(await showMessageNotification(m1, vi.fn())).toBe("worker");
    expect(await showMessageNotification(m2, vi.fn())).toBe("worker");
    // The second window, late.
    expect(await showMessageNotification(m1, vi.fn())).toBe("none");
    expect(await showMessageNotification(m2, vi.fn())).toBe("none");
    expect(active.showNotification).toHaveBeenCalledTimes(2);
    expect(
      onScreen.map((one) => (one.data as { message: string }).message),
    ).toEqual(["msg-2"]);
    // A notification of an older client names only its message.
    onScreen.splice(0, 1, {
      tag: "gelabber:user-1:chan",
      data: { path: "/s/srv/c/chan", user: "user-1", message: "msg-2" },
      close: vi.fn(),
    });
    expect(await showMessageNotification(m1, vi.fn())).toBe("worker");
  });

  it("shows a message next to notifications that name none, and where the worker cannot list them", async () => {
    pageApi();
    const older = { tag: "gelabber:user-1:chan", close: vi.fn() };
    const active = worker([older, { ...older, data: null }]);
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    active.getNotifications.mockRejectedValue(new TypeError("not here"));
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledTimes(2);
  });

  it("keeps the page-level notification where no worker runs", async () => {
    const created = pageApi();
    registration.mockResolvedValue(undefined);
    const onClick = vi.fn();
    expect(await showMessageNotification(message, onClick)).toBe("page");
    expect(created).toHaveLength(1);
    expect(created[0]).toMatchObject({
      title: "Ada · #allgemein",
      options: {
        body: "Hallo",
        silent: true,
        tag: "gelabber:user-1:chan",
        renotify: false,
      },
    });
    created[0].onclick?.();
    expect(created[0].close).toHaveBeenCalledOnce();
    expect(onClick).toHaveBeenCalledOnce();

    // A newer message in the same conversation replaces the older one.
    await showMessageNotification({ ...message, body: "Noch da?" }, onClick);
    expect(created).toHaveLength(2);
    expect(created[0].close).toHaveBeenCalledTimes(2);
    void closeMessageNotifications({ user: "user-1" });
    expect(created[1].close).toHaveBeenCalledOnce();
  });

  it("falls back to the page when the worker refuses", async () => {
    const created = pageApi();
    worker().showNotification.mockRejectedValue(new TypeError("no worker"));
    expect(await showMessageNotification(message, vi.fn())).toBe("page");
    expect(created).toHaveLength(1);
  });

  it("stays silent without permission, without the API and on a phone without a worker", async () => {
    const active = worker();
    expect(await showMessageNotification(message, vi.fn())).toBe("none");
    for (const permission of ["default", "denied"]) {
      const created = pageApi(permission);
      expect(await showMessageNotification(message, vi.fn())).toBe("none");
      expect(created).toEqual([]);
    }
    expect(active.showNotification).not.toHaveBeenCalled();
    expect(registration).not.toHaveBeenCalled();

    pageApi("granted", true);
    registration.mockResolvedValue(undefined);
    expect(await showMessageNotification(message, vi.fn())).toBe("none");
  });

  // What the worker shows belongs to every window of the app. Closing more
  // than the account that left took the other conversations' notifications
  // away each time a window started.
  it("closes the notifications of the account that leaves and no others", async () => {
    const mine = { tag: "gelabber:user-1:chan", close: vi.fn() };
    const alsoMine = { tag: "gelabber:user-1:dm", close: vi.fn() };
    const theirs = { tag: "gelabber:user-12:chan", close: vi.fn() };
    const foreign = { tag: "something-else", close: vi.fn() };
    worker([mine, alsoMine, theirs, foreign]);
    closeMessageNotifications({ user: "user-1" });
    await vi.waitFor(() => expect(alsoMine.close).toHaveBeenCalledOnce());
    expect(mine.close).toHaveBeenCalledOnce();
    expect(theirs.close).not.toHaveBeenCalled();
    expect(foreign.close).not.toHaveBeenCalled();
  });

  it("withdraws one conversation's notification and leaves the others", async () => {
    const read = { tag: "gelabber:user-1:chan", close: vi.fn() };
    const longer = { tag: "gelabber:user-1:chan-2", close: vi.fn() };
    const theirs = { tag: "gelabber:user-2:chan", close: vi.fn() };
    const active = worker([read, longer, theirs]);
    closeMessageNotifications({ user: "user-1", channelId: "chan" });
    await vi.waitFor(() => expect(read.close).toHaveBeenCalledOnce());
    expect(active.getNotifications).toHaveBeenCalledOnce();
    expect(longer.close).not.toHaveBeenCalled();
    expect(theirs.close).not.toHaveBeenCalled();
  });

  it("withdraws one message's notification, not a newer one in its place", async () => {
    const shown = (message: string) => ({
      tag: "gelabber:user-1:chan",
      data: { message },
      close: vi.fn(),
    });
    const ring = shown("ring-1");
    const newer = shown("msg-2");
    worker([ring, newer]);
    const of = { user: "user-1", channelId: "chan", messageId: "ring-1" };
    await closeMessageNotifications(of);
    expect(ring.close).toHaveBeenCalledOnce();
    expect(newer.close).not.toHaveBeenCalled();
  });

  it("withdraws page-level notifications the same way", async () => {
    const created = pageApi();
    await showMessageNotification(message, vi.fn());
    await showMessageNotification({ ...message, channelId: "dm" }, vi.fn());
    closeMessageNotifications({ user: "user-2" });
    closeMessageNotifications({ user: "user-1", channelId: "d" });
    expect(created.map((shown) => shown.close.mock.calls.length)).toEqual([
      0, 0,
    ]);
    closeMessageNotifications({ user: "user-1", channelId: "dm" });
    expect(created.map((shown) => shown.close.mock.calls.length)).toEqual([
      0, 1,
    ]);
    // Closed once; the page no longer holds it.
    closeMessageNotifications({ user: "user-1" });
    expect(created.map((shown) => shown.close.mock.calls.length)).toEqual([
      1, 1,
    ]);
  });

  it("survives a browser whose worker cannot list notifications", async () => {
    registration.mockResolvedValue({} as ServiceWorkerRegistration);
    closeMessageNotifications({ user: "user-1" });
    await vi.waitFor(() => expect(registration).toHaveBeenCalledOnce());
  });
});

// GEL-201: a newer message replaces the older notification of its
// conversation; it then says how many came, and shows who wrote.
describe("what a message's notification says and shows", () => {
  const AVATAR =
    "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
  type Shown = {
    tag: string;
    body?: string;
    icon?: string;
    data?: unknown;
    close: () => void;
  };
  /** A worker whose notifications replace each other by tag, as a browser's. */
  function screen(onScreen: Shown[] = []) {
    const active = worker(onScreen);
    active.showNotification.mockImplementation(
      async (_title: string, options: Omit<Shown, "close">) => {
        const same = onScreen.findIndex((one) => one.tag === options.tag);
        if (same >= 0) onScreen.splice(same, 1);
        onScreen.push({ ...options, close: vi.fn() });
      },
    );
    return { active, onScreen };
  }
  const nth = (n: number, body: string) => ({
    ...message,
    messageId: `msg-${n}`,
    createdAt: `2026-10-09T12:00:0${n}Z`,
    body,
    counted: true,
  });

  // GEL-514: the message first, how many last.
  it("ends with how many messages came once it replaces an older one", async () => {
    pageApi();
    const { onScreen } = screen();
    await showMessageNotification(nth(1, "Hallo"), vi.fn());
    expect(onScreen[0].body).toBe("Hallo");
    await showMessageNotification(nth(2, "Noch da?"), vi.fn());
    expect(onScreen[0].body).toBe("Noch da?\n2 neue Nachrichten");
    await showMessageNotification(nth(3, "Huhu"), vi.fn());
    expect(onScreen).toHaveLength(1);
    expect(onScreen[0].body).toBe("Huhu\n3 neue Nachrichten");
    // Another conversation counts for itself.
    await showMessageNotification(
      { ...nth(4, "Privat"), channelId: "dm" },
      vi.fn(),
    );
    expect(onScreen[1].body).toBe("Privat");
    // Read, the notification goes; the next message is the first again.
    await closeMessageNotifications({ user: "user-1", channelId: "chan" });
    onScreen.splice(0, 1);
    await showMessageNotification(nth(5, "Neu"), vi.fn());
    expect(onScreen.at(-1)?.body).toBe("Neu");
  });

  // Messages that came too fast after a notification to get their own
  // (useMessageToasts.ts `missed`) count with the next one.
  it("counts the messages that were not shown since the standing notification", async () => {
    pageApi();
    const { onScreen } = screen();
    await showMessageNotification(nth(1, "Hallo"), vi.fn());
    await showMessageNotification(
      { ...nth(4, "Bist du da?"), missed: 2 },
      vi.fn(),
    );
    expect(onScreen[0].body).toBe("Bist du da?\n4 neue Nachrichten");
    expect(onScreen[0].data).toMatchObject({ count: 4 });
    // Read or dismissed meanwhile, nothing stands: the count starts again.
    await closeMessageNotifications({ user: "user-1", channelId: "chan" });
    onScreen.splice(0, 1);
    await showMessageNotification({ ...nth(7, "Neu"), missed: 2 }, vi.fn());
    expect(onScreen[0].body).toBe("Neu");
    // The same where the page shows the notifications itself.
    await closeMessageNotifications({ user: "user-1", channelId: "chan" });
    const created = pageApi();
    registration.mockResolvedValue(undefined);
    await showMessageNotification(nth(8, "Eins"), vi.fn());
    await showMessageNotification({ ...nth(9, "Vier"), missed: 2 }, vi.fn());
    expect(created[1].options.body).toBe("Vier\n4 neue Nachrichten");
  });

  // GEL-201 design pass: "Neue Nachricht von Ada" over "2 neue Nachrichten"
  // named one message and counted two.
  it("names several messages in the title once it counts them, with the content hidden", async () => {
    const created = pageApi();
    const titles: string[] = [];
    const { active } = screen();
    const shown = active.showNotification.getMockImplementation()!;
    active.showNotification.mockImplementation(async (title, options) => {
      titles.push(title);
      return shown(title, options);
    });
    const hidden = (n: number) => ({
      ...nth(n, ""),
      title: "Neue Nachricht von Ada",
      titleMany: "Neue Nachrichten von Ada",
      noCount: true,
    });
    await showMessageNotification(hidden(1), vi.fn());
    await showMessageNotification(hidden(2), vi.fn());
    expect(titles).toEqual([
      "Neue Nachricht von Ada",
      "Neue Nachrichten von Ada",
    ]);
    // GEL-514 (F14): the title says it; the text stays empty.
    expect(active.showNotification.mock.calls.map(([, o]) => o.body)).toEqual([
      "",
      "",
    ]);
    expect(active.showNotification.mock.calls[1][1].data).toMatchObject({
      count: 2,
    });
    // The same where the page shows the notifications itself.
    await closeMessageNotifications({ user: "user-1", channelId: "chan" });
    registration.mockResolvedValue(undefined);
    await showMessageNotification(hidden(3), vi.fn());
    await showMessageNotification(hidden(4), vi.fn());
    expect(created.map((one) => one.title)).toEqual([
      "Neue Nachricht von Ada",
      "Neue Nachrichten von Ada",
    ]);
    expect(created.map((one) => one.options.body)).toEqual(["", ""]);
  });

  // GEL-514 (F13): several messages of a channel may come from several
  // people. Titled by place, the latest one's author before its text.
  it("titles several messages of a channel by place, the author before the text", async () => {
    const created = pageApi();
    const { active } = screen();
    const channel = (n: number, text: string) => ({
      ...nth(n, text),
      title: "Ada · #allgemein · Runde",
      titleMany: "#allgemein · Runde",
      bodyMany: `Ada: ${text}`,
    });
    await showMessageNotification(channel(1, "Hallo"), vi.fn());
    await showMessageNotification(channel(2, "Noch da?"), vi.fn());
    expect(
      active.showNotification.mock.calls.map(([title, o]) => [title, o.body]),
    ).toEqual([
      ["Ada · #allgemein · Runde", "Hallo"],
      ["#allgemein · Runde", "Ada: Noch da?\n2 neue Nachrichten"],
    ]);
    // The same where the page shows the notifications itself.
    await closeMessageNotifications({ user: "user-1", channelId: "chan" });
    registration.mockResolvedValue(undefined);
    await showMessageNotification(channel(3, "Eins"), vi.fn());
    await showMessageNotification(channel(4, "Zwei"), vi.fn());
    expect(created.map((one) => [one.title, one.options.body])).toEqual([
      ["Ada · #allgemein · Runde", "Eins"],
      ["#allgemein · Runde", "Ada: Zwei\n2 neue Nachrichten"],
    ]);
  });

  it("counts on from what the worker showed for a push, also with the content hidden", async () => {
    pageApi();
    // public/sw.js writes the same `count`.
    const { onScreen } = screen([
      {
        tag: "gelabber:user-1:chan",
        data: { message: "msg-0", at: "2026-10-09T11:59:00Z", count: 2 },
        close: vi.fn(),
      },
    ]);
    await showMessageNotification({ ...nth(1, ""), noCount: true }, vi.fn());
    expect(onScreen[0].body).toBe("");
    expect(onScreen[0].data).toMatchObject({ message: "msg-1", count: 3 });
  });

  it("counts no Live notice, and none a client before the count showed", async () => {
    pageApi();
    const { onScreen } = screen();
    // A Live notice in the voice channel's conversation (liveNotices.ts).
    await showMessageNotification(
      { ...message, messageId: "live:ada:1", body: "Ada ist live in Lounge." },
      vi.fn(),
    );
    expect(onScreen[0].body).toBe("Ada ist live in Lounge.");
    await showMessageNotification(nth(1, "Hallo"), vi.fn());
    expect(onScreen[0].body).toBe("Hallo");
    // And a Live over two messages says only itself.
    await showMessageNotification(nth(2, "Noch da?"), vi.fn());
    await showMessageNotification(
      {
        ...message,
        messageId: "live:ada:2",
        createdAt: "2026-10-09T12:00:09Z",
        body: "Ada ist live in Lounge.",
      },
      vi.fn(),
    );
    expect(onScreen[0].body).toBe("Ada ist live in Lounge.");
  });

  it("counts where the page shows the notifications itself, until one is dismissed", async () => {
    const created = pageApi();
    registration.mockResolvedValue(undefined);
    await showMessageNotification(nth(1, "Hallo"), vi.fn());
    await showMessageNotification(nth(2, "Noch da?"), vi.fn());
    expect(created.map((one) => one.options.body)).toEqual([
      "Hallo",
      "Noch da?\n2 neue Nachrichten",
    ]);
    // The browser reports the one on screen as closed by the user.
    (created[1] as unknown as { onclose: () => void }).onclose();
    await showMessageNotification(nth(3, "Huhu"), vi.fn());
    expect(created[2].options.body).toBe("Huhu");
  });

  /** The API's answer to a picture request. */
  function picture(
    answer:
      { bytes: Uint8Array; type: string; status?: number } | "unreachable",
  ) {
    const load = vi.fn(async (...request: unknown[]) => {
      void request;
      if (answer === "unreachable") throw new TypeError("offline");
      return new Response(answer.bytes.slice().buffer, {
        status: answer.status ?? 200,
        headers: { "Content-Type": answer.type },
      });
    });
    vi.stubGlobal("fetch", load);
    return load;
  }

  it("shows the author's picture, loaded with the session", async () => {
    pageApi();
    const { active } = screen();
    const load = picture({
      bytes: new Uint8Array([1, 2, 255]),
      type: "image/webp",
    });
    await showMessageNotification({ ...message, icon: AVATAR }, vi.fn());
    expect(load).toHaveBeenCalledExactlyOnceWith(
      AVATAR,
      expect.objectContaining({ credentials: "same-origin" }),
    );
    expect(active.showNotification.mock.calls[0][1].icon).toBe(
      "data:image/webp;base64,AQL/",
    );
    // The page's own notification gets it too.
    const created = pageApi();
    registration.mockResolvedValue(undefined);
    await showMessageNotification(
      { ...message, messageId: "msg-9", icon: AVATAR },
      vi.fn(),
    );
    expect(created[0].options.icon).toBe("data:image/webp;base64,AQL/");
  });

  it("keeps the app's icon where the picture cannot be had", async () => {
    pageApi();
    const { active } = screen();
    const shownIcon = async (n: number) => {
      await showMessageNotification(
        { ...message, messageId: `msg-${n}`, icon: AVATAR },
        vi.fn(),
      );
      return active.showNotification.mock.calls.at(-1)?.[1].icon;
    };
    const bytes = new Uint8Array([1]);
    // Signed out meanwhile, offline, not an image, or far too large.
    picture({ bytes, type: "application/json", status: 401 });
    expect(await shownIcon(1)).toBe("/icons/icon-192.png");
    picture("unreachable");
    expect(await shownIcon(2)).toBe("/icons/icon-192.png");
    picture({ bytes, type: "text/html" });
    expect(await shownIcon(3)).toBe("/icons/icon-192.png");
    picture({ bytes: new Uint8Array(256 * 1024 + 1), type: "image/png" });
    expect(await shownIcon(4)).toBe("/icons/icon-192.png");
  });

  // GEL-514: a slow picture holds the notification back 400 ms at most.
  it("waits 400 ms for a slow picture, then shows the app's icon", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    pageApi();
    const { active } = screen();
    const load = vi.fn(() => new Promise<Response>(() => {}));
    vi.stubGlobal("fetch", load);
    const showing = showMessageNotification(
      { ...message, icon: AVATAR },
      vi.fn(),
    );
    await vi.advanceTimersByTimeAsync(399);
    expect(active.showNotification).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(await showing).toBe("worker");
    expect(load).toHaveBeenCalledOnce();
    expect(active.showNotification.mock.calls[0][1].icon).toBe(
      "/icons/icon-192.png",
    );
  });

  it("shows the picture the author has in the server (GEL-94)", async () => {
    pageApi();
    const { active } = screen();
    const load = picture({ bytes: new Uint8Array([1]), type: "image/png" });
    const icon =
      "/api/server-avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/2b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
    await showMessageNotification({ ...message, icon }, vi.fn());
    expect(load).toHaveBeenCalledOnce();
    expect(active.showNotification.mock.calls[0][1].icon).toMatch(/^data:/);
  });

  it("loads nothing but an uploaded picture of this server", async () => {
    pageApi();
    const { active } = screen();
    const load = picture({ bytes: new Uint8Array([1]), type: "image/png" });
    let n = 0;
    for (const icon of [
      "https://cdn.example/ada.png",
      "/api/auth/logout",
      "//evil.example/api/avatars/x/y",
      null,
    ]) {
      n += 1;
      await showMessageNotification(
        { ...message, messageId: `msg-${n}`, icon },
        vi.fn(),
      );
    }
    expect(load).not.toHaveBeenCalled();
    expect(
      active.showNotification.mock.calls.map(([, options]) => options.icon),
    ).toEqual(Array(4).fill("/icons/icon-192.png"));
  });
});

describe("a conversation on screen", () => {
  function page(hidden: boolean) {
    const target = new EventTarget();
    const state = { hidden };
    return {
      get hidden() {
        return state.hidden;
      },
      addEventListener: target.addEventListener.bind(target),
      removeEventListener: target.removeEventListener.bind(target),
      show(visible: boolean) {
        state.hidden = !visible;
        target.dispatchEvent(new Event("visibilitychange"));
      },
    };
  }
  /** A window of the app with the conversation open. */
  function viewer(user: string, channelId: string, visible: boolean) {
    const tab = page(!visible);
    const stop = silenceWhileViewing(user, channelId, tab);
    windows.push(stop);
    return { show: tab.show, stop };
  }
  const shown = () => ({
    viewed: { tag: "gelabber:user-1:chan", close: vi.fn() },
    other: { tag: "gelabber:user-1:dm", close: vi.fn() },
  });

  it("loses its notification at once in a visible page", async () => {
    const { viewed, other } = shown();
    worker([viewed, other]);
    viewer("user-1", "chan", true);
    await vi.waitFor(() => expect(viewed.close).toHaveBeenCalledOnce());
    expect(other.close).not.toHaveBeenCalled();
  });

  // The phone case: the notification arrives while the app is in the
  // background, and the user comes back through the app switcher.
  it("loses it when a hidden page comes back, and only then", async () => {
    const { viewed, other } = shown();
    worker([viewed, other]);
    const background = viewer("user-1", "chan", false);
    background.show(false);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(registration).not.toHaveBeenCalled();
    background.show(true);
    await vi.waitFor(() => expect(viewed.close).toHaveBeenCalledOnce());
    expect(other.close).not.toHaveBeenCalled();

    // Another conversation is opened: this one is no longer watched.
    background.stop();
    background.show(true);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(registration).toHaveBeenCalledOnce();
  });

  // Every window hears the same message and decides from its own visibility.
  // The one in the background (a browser tab left behind after installing
  // the app, a second tab) must not notify about what is being read in the
  // one in front.
  it("raises no notification from another window while it is visible", async () => {
    pageApi();
    const active = worker();
    const front = viewer("user-1", "chan", true);
    expect(await showMessageNotification(message, vi.fn())).toBe("viewed");
    expect(active.showNotification).not.toHaveBeenCalled();

    // Other conversations and other accounts are not on screen.
    expect(
      await showMessageNotification({ ...message, channelId: "dm" }, vi.fn()),
    ).toBe("worker");
    expect(
      await showMessageNotification({ ...message, user: "user-2" }, vi.fn()),
    ).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledTimes(2);

    // In the background itself, or on another conversation: no longer read.
    front.show(false);
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    front.show(true);
    expect(await showMessageNotification(message, vi.fn())).toBe("viewed");
    front.stop();
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledTimes(4);
  });

  // Visible, but another window has the focus: nobody reads it, the message
  // stays unread there, so it is announced like one in the background.
  it("announces a conversation in a visible window without focus", async () => {
    pageApi();
    const active = worker();
    const events = new EventTarget();
    let focused = true;
    const stop = silenceWhileViewing(
      "user-1",
      "chan",
      {
        hidden: false,
        hasFocus: () => focused,
        addEventListener: events.addEventListener.bind(events),
        removeEventListener: events.removeEventListener.bind(events),
      },
      events,
    );
    windows.push(stop);
    expect(await showMessageNotification(message, vi.fn())).toBe("viewed");
    focused = false;
    events.dispatchEvent(new Event("blur"));
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    focused = true;
    events.dispatchEvent(new Event("focus"));
    expect(await showMessageNotification(message, vi.fn())).toBe("viewed");
    expect(active.showNotification).toHaveBeenCalledOnce();
  });

  it("keeps a page-level notification back the same way", async () => {
    const created = pageApi();
    viewer("user-1", "chan", true);
    expect(await showMessageNotification(message, vi.fn())).toBe("viewed");
    expect(created).toEqual([]);
  });

  it("counts every visible window that shows the conversation", async () => {
    pageApi();
    const active = worker();
    const one = viewer("user-1", "chan", true);
    const two = viewer("user-1", "chan", true);
    one.show(false);
    expect(await showMessageNotification(message, vi.fn())).toBe("viewed");
    two.stop();
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledOnce();
  });

  // A window in the background is showing a notification at the moment the
  // conversation comes on screen in another one. Closing must wait for it,
  // or the notification appears after the look and stays.
  it("takes away what another window is just showing as it comes on screen", async () => {
    pageApi();
    const onScreen: { tag: string; close: Mock<() => void> }[] = [];
    const active = worker(onScreen);
    let landed = () => {};
    active.showNotification.mockImplementation(
      (_title: string, options: { tag: string }) =>
        new Promise<void>((resolve) => {
          landed = () => {
            onScreen.push({ tag: options.tag, close: vi.fn<() => void>() });
            resolve();
          };
        }),
    );
    const showing = showMessageNotification(message, vi.fn());
    try {
      await vi.waitFor(() =>
        expect(active.showNotification).toHaveBeenCalledOnce(),
      );
      // The one look so far is the showing window's own, for this message.
      expect(active.getNotifications).toHaveBeenCalledOnce();
      viewer("user-1", "chan", true);
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(active.getNotifications).toHaveBeenCalledOnce();
    } finally {
      // Whatever fails above, the window lets go of the account's lock.
      landed();
    }
    expect(await showing).toBe("worker");
    await vi.waitFor(() => expect(onScreen[0].close).toHaveBeenCalledOnce());
  });

  // Showing and closing wait for each other across windows. A browser that
  // never answers one window's request must not stop the others for good.
  it("stops waiting for a window whose notification never lands", async () => {
    const later = setTimeout;
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    pageApi();
    const { viewed } = shown();
    const active = worker([viewed]);
    active.showNotification.mockReturnValueOnce(new Promise(() => {}));
    void showMessageNotification({ ...message, channelId: "dm" }, vi.fn());
    // On the real clock: vi.waitFor would move the stopped one along.
    while (active.showNotification.mock.calls.length === 0)
      await new Promise((resolve) => later(resolve, 1));
    const closing = closeMessageNotifications({ user: "user-1" });
    await vi.advanceTimersByTimeAsync(4_000);
    expect(viewed.close).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1_500);
    await closing;
    expect(viewed.close).toHaveBeenCalledOnce();
  });

  it("works as before where the browser has no lock manager", async () => {
    vi.stubGlobal("navigator", {});
    pageApi();
    const { viewed } = shown();
    const active = worker([viewed]);
    viewer("user-1", "chan", true);
    await vi.waitFor(() => expect(viewed.close).toHaveBeenCalledOnce());
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledOnce();
  });

  it("works as before where the lock manager refuses", async () => {
    const refused = () =>
      Promise.reject(new DOMException("denied", "SecurityError"));
    vi.stubGlobal("navigator", { locks: { request: refused, query: refused } });
    pageApi();
    const { viewed } = shown();
    const active = worker([viewed]);
    viewer("user-1", "chan", true);
    await vi.waitFor(() => expect(viewed.close).toHaveBeenCalledOnce());
    expect(await showMessageNotification(message, vi.fn())).toBe("worker");
    expect(active.showNotification).toHaveBeenCalledOnce();
  });
});

// GEL-201: a window in front and one in the background may both want the
// cue of one message.
describe("the message cue of several windows", () => {
  it("is played by one of the windows that want it, and again after the gap", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const [first, second, later] = [vi.fn(), vi.fn(), vi.fn()];
    expect(
      await Promise.all([oneCue("cue-1", first), oneCue("cue-1", second)]),
    ).toEqual([true, false]);
    expect(first).toHaveBeenCalledOnce();
    expect(second).not.toHaveBeenCalled();
    // Another account's windows take their own turn.
    expect(await oneCue("cue-2", vi.fn())).toBe(true);
    await vi.advanceTimersByTimeAsync(CUE_GAP_MS - 1);
    expect(await oneCue("cue-1", second)).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    // The lock manager lets go a moment after the window does.
    await vi.waitFor(async () => {
      expect(await oneCue("cue-1", later)).toBe(true);
    });
    expect(later).toHaveBeenCalledOnce();
    expect(second).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(CUE_GAP_MS);
  });

  it("is played by every window where the browser has no lock manager, or it refuses", async () => {
    vi.stubGlobal("navigator", {});
    const alone = vi.fn();
    void oneCue("cue-3", alone);
    // At once: nothing to wait for.
    expect(alone).toHaveBeenCalledOnce();
    const refused = () =>
      Promise.reject(new DOMException("denied", "SecurityError"));
    vi.stubGlobal("navigator", { locks: { request: refused, query: refused } });
    const played = vi.fn();
    expect(await oneCue("cue-3", played)).toBe(true);
    expect(played).toHaveBeenCalledOnce();
  });
});

describe("notification taps", () => {
  function app(user: string | null = "user-1") {
    const serviceWorker = new EventTarget();
    vi.stubGlobal("navigator", { serviceWorker });
    const open = vi.fn();
    const stop = followNotificationTaps({
      user: () => user ?? undefined,
      open,
    });
    const tap = (data: unknown) =>
      serviceWorker.dispatchEvent(new MessageEvent("message", { data }));
    return { open, stop, tap };
  }
  const tapped = {
    type: NOTIFICATION_OPEN,
    path: "/s/srv/c/chan",
    user: "user-1",
  };

  it("opens the conversation the worker names", () => {
    const { open, stop, tap } = app();
    tap(tapped);
    tap({ ...tapped, path: "/d/dm-1" });
    expect(open.mock.calls).toEqual([["/s/srv/c/chan"], ["/d/dm-1"]]);
    stop();
    tap(tapped);
    expect(open).toHaveBeenCalledTimes(2);
  });

  it("ignores other messages, other addresses and other accounts", () => {
    const { open, tap } = app();
    for (const data of [
      null,
      "text",
      { type: "something-else", path: "/d/dm-1", user: "user-1" },
      { ...tapped, path: "/" },
      { ...tapped, path: "https://evil.example/d/x" },
      { ...tapped, path: "//evil.example/d/x" },
      { ...tapped, user: "user-2" },
      { ...tapped, user: undefined },
    ]) {
      tap(data);
    }
    expect(open).not.toHaveBeenCalled();
    const loggedOut = app(null);
    loggedOut.tap({ ...tapped, user: undefined });
    loggedOut.tap(tapped);
    expect(loggedOut.open).not.toHaveBeenCalled();
  });

  it("does nothing where the browser has no service workers", () => {
    vi.stubGlobal("navigator", {});
    expect(
      followNotificationTaps({ user: () => "user-1", open: vi.fn() }),
    ).toBeTypeOf("function");
  });
});
