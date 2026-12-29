import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";
import type { ReactNode } from "react";

import { ApiError } from "../api/client.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { MessageAlertSettings } from "./MessageAlertSettings.tsx";
// The settings page's styles, which draw the rows.
import "../pages/settings.css";

// Outside a router: a link is its address (GEL-247).
vi.mock("@tanstack/react-router", () => ({
  Link: ({
    to,
    params,
    className,
    children,
  }: {
    to: string;
    params?: { area?: string };
    className?: string;
    children: ReactNode;
  }) => (
    <a href={to.replace("$area", params?.area ?? "")} className={className}>
      {children}
    </a>
  ),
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
// What the browser answers about notifications.
const browser = vi.hoisted(() => ({ permission: "default" as string }));
vi.mock("../pwa/permission.ts", async (original) => ({
  ...(await original<typeof import("../pwa/permission.ts")>()),
  useNotificationPermission: () => browser.permission,
}));

const sounds = vi.hoisted(() => ({ message: vi.fn() }));
vi.mock("../voice/callSounds.ts", async (original) => ({
  ...(await original<typeof import("../voice/callSounds.ts")>()),
  playMessageSound: sounds.message,
}));

afterEach(() => {
  sounds.message.mockClear();
  useMediaSettings
    .getState()
    .patch({ messageSound: true, openConversationSound: false });
  browser.permission = "default";
  useMediaSettings.getState().patch({ unreadDot: true, desktopNotify: false });
  useMediaSettings.getState().patch({
    pushEnabled: true,
    pushKinds: ["server", "dm", "request", "voice"],
  });
  push.result = "off";
  push.error = null;
  push.resync.mockClear();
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
  browser.permission = "granted";
  push.error = error;
  await render(<MessageAlertSettings />);
  await expect
    .element(page.getByRole("switch", { name: /^Push auf diesem Gerät/ }))
    .toHaveAccessibleDescription(expect.stringContaining(text));
});

// GEL-235: push per device, and what it brings, sent to the server at once;
// off keeps the browser's permission.
it("turns a kind of push off, then push on this device, and tells the server each time", async () => {
  await render(<MessageAlertSettings />);
  const requests = page.getByRole("checkbox", {
    name: "Freundschafts- und Nachrichtenanfragen",
  });
  await userEvent.click(requests);
  await expect.element(requests).not.toBeChecked();
  expect(useMediaSettings.getState().pushKinds).toEqual([
    "server",
    "dm",
    "voice",
  ]);
  expect(push.resync).toHaveBeenCalledTimes(1);

  const device = page.getByRole("switch", { name: /^Push auf diesem Gerät/ });
  await userEvent.click(device);
  await expect.element(device).not.toBeChecked();
  expect(useMediaSettings.getState().pushEnabled).toBe(false);
  expect(push.resync).toHaveBeenCalledTimes(2);
  // The kinds wait for push, as they were.
  await expect.element(requests).toBeDisabled();
  await expect
    .element(page.getByRole("checkbox", { name: "Direktnachrichten" }))
    .toBeChecked();
  expect(browser.permission).toBe("default");
});

it("keeps push off and says why where the server has no push", async () => {
  browser.permission = "granted";
  push.result = "no_key";
  await render(<MessageAlertSettings />);
  const device = page.getByRole("switch", { name: /^Push auf diesem Gerät/ });
  await expect.element(device).toHaveAttribute("aria-disabled", "true");
  await expect.element(device).not.toBeChecked();
  await expect
    .element(device)
    .toHaveAccessibleDescription(
      "Benachrichtigungen bei geschlossenem Gelabber sind auf dieser Instanz nicht eingerichtet.",
    );
  (device.element() as HTMLElement).click();
  expect(useMediaSettings.getState().pushEnabled).toBe(true);
  expect(push.resync).not.toHaveBeenCalled();
});

// GEL-514: a disabled switch left the tab order, and with it the note that
// says why it cannot be turned on.
it("keeps the switch the browser blocks in the tab order, with its reason", async () => {
  browser.permission = "denied";
  useMediaSettings.getState().patch({ desktopNotify: true });
  await render(<MessageAlertSettings />);
  const blocked = page.getByRole("switch", {
    name: /^Browser-Benachrichtigung/,
  });
  await expect.element(blocked).not.toBeChecked();
  await expect.element(blocked).toHaveAttribute("aria-disabled", "true");
  // The note under it, whatever this test page's case is (here not HTTPS).
  await expect.element(blocked).toHaveAccessibleDescription(/\S/);
  blocked.element().focus();
  expect(document.activeElement).toBe(blocked.element());
  // A click changes nothing; the stored choice stays for when the block
  // is lifted.
  // (Playwright clicks nothing aria-disabled: the page's own click.)
  (blocked.element() as HTMLElement).click();
  await expect.element(blocked).not.toBeChecked();
  expect(useMediaSettings.getState().desktopNotify).toBe(true);
});

it("turns the dot for unread messages off and on again (GEL-204)", async () => {
  await render(<MessageAlertSettings />);
  const dot = page.getByRole("switch", {
    name: /^Punkt für ungelesene Nachrichten anzeigen/,
  });
  await expect.element(dot).toBeChecked();
  await userEvent.click(dot);
  await expect.element(dot).not.toBeChecked();
  expect(useMediaSettings.getState().unreadDot).toBe(false);
  await userEvent.click(dot);
  await expect.element(dot).toBeChecked();
  expect(useMediaSettings.getState().unreadDot).toBe(true);
});

// GEL-514: the cue can be heard from its row, and the switch that hangs on
// it is drawn under it, set in.
it("plays the message cue on „Anhören“ and sets the dependent switch in", async () => {
  await render(<MessageAlertSettings />);
  const listen = page.getByRole("button", { name: "Anhören" });
  await userEvent.click(listen);
  expect(sounds.message).toHaveBeenCalledOnce();
  const sound = page.getByRole("switch", {
    name: /^Ton bei neuen Nachrichten/,
  });
  const open = page.getByRole("switch", {
    name: /^Ton für die geöffnete Unterhaltung/,
  });
  const row = (element: Element) =>
    element.closest(".settings-row")!.getBoundingClientRect();
  expect(row(open.element()).left).toBeGreaterThan(row(sound.element()).left);
  // Without the sound there is nothing to hear.
  await userEvent.click(sound);
  await expect.element(listen).toBeDisabled();
  await expect.element(open).toBeDisabled();
});
