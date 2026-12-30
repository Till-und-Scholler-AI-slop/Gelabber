import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { signIn } from "../auth/session.testing.ts";
import { useSession } from "../auth/store.ts";
import { useNotificationTarget } from "../components/notificationTarget.ts";
import type { NotificationSetting } from "../messages/notificationSettings.ts";
import { fakeSetting } from "../messages/notificationSettings.testing.ts";
import { useMediaSettings } from "../voice/settings.ts";
import {
  AccountNotices,
  NotificationSettings,
  ServerNotificationLevels,
} from "./NotificationSettings.tsx";

vi.mock(
  "@tanstack/react-router",
  () => import("../components/settingsLink.testing.tsx"),
);
const server = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: server.api,
}));
// No push service in a test browser: what a sync answers, and the re-syncs
// a change of the device's push asks for.
const push = vi.hoisted(() => ({
  result: "off" as string,
  error: null as Error | null,
  resync: vi.fn(async () => undefined),
}));
vi.mock("../pwa/push.ts", () => ({
  syncPush: async () => {
    if (push.error) throw push.error;
    return push.result;
  },
  resyncPush: push.resync,
}));
// What the browser answers about notifications, and what the device is.
const device = vi.hoisted(() => ({
  permission: "granted" as string,
  mobile: false,
}));
vi.mock("../pwa/permission.ts", async (original) => ({
  ...(await original<typeof import("../pwa/permission.ts")>()),
  useNotificationPermission: () => device.permission,
}));
vi.mock("../pwa/install.ts", async (original) => ({
  ...(await original<typeof import("../pwa/install.ts")>()),
  useInstallation: () => ({
    secure: true,
    ios: false,
    standalone: false,
    mobile: device.mobile,
  }),
}));
const sounds = vi.hoisted(() => ({ message: vi.fn() }));
vi.mock("../voice/callSounds.ts", async (original) => ({
  ...(await original<typeof import("../voice/callSounds.ts")>()),
  previewMessageSound: sounds.message,
}));
const cache = vi.hoisted(() => ({ settings: [] as NotificationSetting[] }));
vi.mock("../messages/notificationSettings.ts", async (original) => ({
  ...(await original<typeof import("../messages/notificationSettings.ts")>()),
  useNotificationSettings: () => ({ data: cache.settings }),
  useMuteClock: () => Date.parse("2026-12-17T10:00:00Z"),
}));
vi.mock("../servers/queries.ts", async (original) => ({
  ...(await original<typeof import("../servers/queries.ts")>()),
  useServers: () => ({
    data: [
      { id: "s1", name: "Wohnzimmer", default_notify_level: "mentions" },
      { id: "s2", name: "Werkstatt", default_notify_level: "all" },
      { id: "s3", name: "Garten", default_notify_level: "all" },
    ],
  }),
}));

/** The account's switches as the server keeps them. */
const STORED = { hide_content: false, reactions: "dms", live_notices: true };
const ALL = ["server", "dm", "request", "voice"] as const;

beforeEach(() => {
  signIn("u1", "Ada");
  server.api.mockImplementation(
    async (_path: string, options?: { method?: string; body?: unknown }) =>
      options?.method === "PUT"
        ? { ...STORED, ...(options.body as object) }
        : STORED,
  );
  Object.assign(device, { permission: "granted", mobile: false });
  Object.assign(push, { result: "off", error: null });
  cache.settings = [];
  useMediaSettings.getState().patch({
    desktopNotify: true,
    pushEnabled: true,
    pushKinds: [...ALL],
    soundKinds: [...ALL],
    openConversationSound: false,
    unreadDot: true,
  });
});
afterEach(() => {
  server.api.mockReset();
  push.resync.mockClear();
  sounds.message.mockClear();
  vi.unstubAllGlobals();
  useSession.setState({ status: "anonymous", user: null });
  useMediaSettings.getState().patch({ desktopNotify: false });
});

const show = (part = <NotificationSettings />) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      {part}
    </QueryClientProvider>,
  );
const toggle = (name: string | RegExp) => page.getByRole("switch", { name });
const stored = () => useMediaSettings.getState();

describe("what reaches this device", () => {
  // GEL-919: each kind on its own, as a notice and as a sound.
  it("turns a kind's notice and its sound off apart from each other", async () => {
    await show();
    await userEvent.click(toggle("Anfragen: Meldung"));
    await expect.element(toggle("Anfragen: Meldung")).not.toBeChecked();
    await expect.element(toggle("Anfragen: Ton")).toBeChecked();
    expect(stored().pushKinds).toEqual(["server", "dm", "voice"]);
    // The server sends push by the same choice (GEL-235).
    expect(push.resync).toHaveBeenCalledOnce();

    await userEvent.click(toggle("Server: Ton"));
    expect(stored().soundKinds).toEqual(["dm", "request", "voice"]);
    expect(stored().pushKinds).toContain("server");
    expect(push.resync).toHaveBeenCalledOnce();
  });

  it("keeps the kinds of notices while neither browser nor push shows any", async () => {
    await show();
    await userEvent.click(toggle("Auch bei geschlossenem Gelabber"));
    expect(stored().pushEnabled).toBe(false);
    expect(push.resync).toHaveBeenCalledOnce();
    await expect.element(toggle("Server: Meldung")).toBeEnabled();
    await userEvent.click(toggle("Benachrichtigungen vom Browser"));
    await expect.element(toggle("Server: Meldung")).toBeDisabled();
    await expect.element(toggle("Server: Meldung")).toBeChecked();
    await expect.element(toggle("Server: Ton")).toBeEnabled();
  });

  it.each([
    [
      "the server could not be asked, which may pass",
      new ApiError("network", 0, "Network error."),
      "Push konnte gerade nicht eingerichtet werden. Öffne die Einstellungen später noch einmal.",
    ],
    [
      "the browser refuses the subscription",
      new DOMException("push service error", "AbortError"),
      "Dieser Browser bekommt hier keinen Push.",
    ],
  ])("says why push does not work: %s", async (_, error, text) => {
    push.error = error;
    await show();
    await expect
      .element(toggle("Auch bei geschlossenem Gelabber"))
      .toHaveAccessibleDescription(text);
  });

  it("keeps push off and says why where the server has no push", async () => {
    push.result = "no_key";
    await show();
    const closed = toggle("Auch bei geschlossenem Gelabber");
    await expect.element(closed).toHaveAttribute("aria-disabled", "true");
    await expect.element(closed).not.toBeChecked();
    await expect
      .element(closed)
      .toHaveAccessibleDescription(
        "Benachrichtigungen bei geschlossenem Gelabber sind auf dieser Instanz nicht eingerichtet.",
      );
    (closed.element() as HTMLElement).click();
    expect(stored().pushEnabled).toBe(true);
    expect(push.resync).not.toHaveBeenCalled();
  });

  // GEL-201: "on" with a blocking browser promised notifications that never
  // came. GEL-514: a disabled switch left the tab order, and with it the
  // note that says why it cannot be turned on.
  it("never reads on while the browser blocks notifications, and stays in the tab order with the reason", async () => {
    device.permission = "denied";
    await show();
    const blocked = toggle("Benachrichtigungen vom Browser");
    await expect.element(blocked).not.toBeChecked();
    await expect.element(blocked).toHaveAttribute("aria-disabled", "true");
    await expect
      .element(blocked)
      .toHaveAccessibleDescription(/^Vom Browser blockiert\./);
    (blocked.element() as HTMLElement).focus();
    expect(document.activeElement).toBe(blocked.element());
    // A click changes nothing; the stored choice stays for when the block
    // is lifted. (Playwright clicks nothing aria-disabled.)
    (blocked.element() as HTMLElement).click();
    await expect.element(blocked).not.toBeChecked();
    expect(stored().desktopNotify).toBe(true);
    expect(toggle("Auch bei geschlossenem Gelabber").query()).toBeNull();
  });

  it("plays the cue on „Anhören“", async () => {
    await show();
    await userEvent.click(page.getByRole("button", { name: "Anhören" }));
    expect(sounds.message).toHaveBeenCalledOnce();
  });

  // A phone plays no cue of its own for a notification.
  it("offers no sounds on a phone", async () => {
    device.mobile = true;
    await show();
    await expect.element(toggle("Server: Meldung")).toBeVisible();
    expect(toggle("Server: Ton").query()).toBeNull();
    expect(page.getByRole("button", { name: "Anhören" }).query()).toBeNull();
    expect(toggle("Ton für die geöffnete Unterhaltung").query()).toBeNull();
  });
});

describe("in the app", () => {
  it("turns the dot for unread messages off and on again (GEL-204)", async () => {
    await show();
    const dot = toggle("Punkt für Ungelesenes");
    await expect.element(dot).toBeChecked();
    await userEvent.click(dot);
    await expect.element(dot).not.toBeChecked();
    expect(stored().unreadDot).toBe(false);
    await userEvent.click(dot);
    expect(stored().unreadDot).toBe(true);
  });

  it("offers the open conversation's sound only while a kind has one", async () => {
    await show();
    const open = toggle("Ton für die geöffnete Unterhaltung");
    await expect.element(open).toBeEnabled();
    await expect.element(open).not.toBeChecked();
    stored().patch({ soundKinds: [] });
    await expect.element(open).toBeDisabled();
  });
});

// GEL-231: a new account starts at its default, and the choice goes to the
// server with the account's other switches.
describe("reactions to the account's messages", () => {
  const reactions = () =>
    page.getByRole("combobox", { name: "Reaktionen auf deine Nachrichten" });

  it("start at direct messages and are saved for the account", async () => {
    await show(<AccountNotices />);
    await expect.element(reactions()).toHaveValue("dms");
    await reactions().selectOptions("all");
    await expect.element(reactions()).toHaveValue("all");
    expect(server.api).toHaveBeenCalledWith("/notification-privacy", {
      method: "PUT",
      body: expect.objectContaining({ reactions: "all" }),
    });
  });

  it("go back and say so when the server did not take them", async () => {
    server.api.mockImplementation(
      async (_path: string, options?: { method?: string }) => {
        if (options?.method === "PUT") throw new ApiError("internal", 500, "");
        return STORED;
      },
    );
    await show(<AccountNotices />);
    await expect.element(reactions()).toBeEnabled();
    await reactions().selectOptions("all");
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Nicht gespeichert. Versuche es noch einmal.");
    await expect.element(reactions()).toHaveValue("dms");
  });
});

// GEL-210: the servers with a setting of their own, each with the way to its
// dialog.
describe("servers", () => {
  const said = (name: string) =>
    page.getByRole("group", { name }).query()?.textContent;

  it("lists only those with a setting, with their level, and opens the dialog", async () => {
    cache.settings = [
      fakeSetting("server", "s3", { level: "none" }),
      fakeSetting("server", "s1", { muted: true }),
      fakeSetting("channel", "c1", { level: "none" }),
    ];
    await show(<ServerNotificationLevels />);
    const change = page.getByRole("button", {
      name: /^Benachrichtigungen von/,
    });
    await expect.element(change).toHaveLength(2);
    // In the rail's order.
    await expect
      .poll(() => said("Wohnzimmer"))
      .toMatch(/Nur @Erwähnungen.*Stumm/);
    await expect.poll(() => said("Garten")).toMatch(/Nichts/);
    await change.nth(1).click();
    expect(useNotificationTarget.getState().target).toEqual({
      scope: "server",
      id: "s3",
      name: "Garten",
    });
  });

  it("says so when none has a setting", async () => {
    cache.settings = [fakeSetting("channel", "c1", { level: "none" })];
    await show(<ServerNotificationLevels />);
    await expect.poll(() => said("Server")).toMatch(/kein/i);
  });
});

// GEL-105.
it("offers input in other programs only where the browser can see it", async () => {
  vi.stubGlobal("IdleDetector", undefined);
  const without = await show();
  await expect.element(toggle("Punkt für Ungelesenes")).toBeVisible();
  expect(toggle(/ganzen Computer/).query()).toBeNull();
  await without.unmount();
  vi.stubGlobal("IdleDetector", class {});
  await show();
  await expect.element(toggle(/ganzen Computer/)).toBeVisible();
});
