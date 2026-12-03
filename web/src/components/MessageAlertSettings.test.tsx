import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { NotificationPermissionState } from "../messages/notify.ts";

// A server render reads a store's first state: the test holds the stores.
const page = vi.hoisted(() => ({
  permission: "default" as NotificationPermissionState,
  settings: {
    messageToasts: true,
    desktopNotify: false,
    messageSound: true,
    openConversationSound: false,
    patch: () => {},
  },
}));
vi.mock("../voice/settings.ts", () => ({
  useMediaSettings: () => page.settings,
}));
vi.mock("../pwa/permission.ts", async (original) => ({
  ...(await original<typeof import("../pwa/permission.ts")>()),
  useNotificationPermission: () => page.permission,
}));
vi.mock("../pwa/install.ts", () => ({
  useInstallation: () => ({
    secure: true,
    ios: false,
    standalone: false,
    mobile: false,
  }),
}));
vi.mock("../auth/scope.ts", () => ({ useUserId: () => "me" }));
vi.mock("../pwa/notificationOffer.ts", () => ({
  dismissNotificationOffer: () => {},
}));
vi.mock("../pwa/push.ts", () => ({ syncPush: async () => "off" }));

import { MessageAlertSettings } from "./MessageAlertSettings.tsx";

beforeEach(() => {
  page.permission = "default";
  Object.assign(page.settings, {
    desktopNotify: false,
    messageSound: true,
    openConversationSound: false,
  });
});

/** The page with this answer of the browser. */
function render(permission: NotificationPermissionState): string {
  page.permission = permission;
  return renderToStaticMarkup(<MessageAlertSettings />);
}

/** The `<input>` of the switch `id`. */
function control(html: string, id: string): string {
  const found = html.match(new RegExp(`<input[^>]*id="${id}"[^>]*>`));
  expect(found, id).not.toBeNull();
  return found![0];
}

describe("message alert settings", () => {
  // GEL-201: "on" with a blocking browser promised notifications that
  // never came.
  it("never reads on while the browser blocks notifications, and says how to lift the block", () => {
    page.settings.desktopNotify = true;
    const html = render("denied");
    const blocked = control(html, "desktop-notify");
    expect(blocked).not.toContain("checked");
    expect(blocked).toContain("disabled");
    expect(html).toContain("Der Browser blockiert Benachrichtigungen");
    expect(html).toContain("Website-Einstellungen");
    // A browser without notifications here cannot be switched on either.
    const none = control(render("unsupported"), "desktop-notify");
    expect(none).not.toContain("checked");
    expect(none).toContain("disabled");
  });

  it("reads the stored choice once the browser allows notifications or can be asked", () => {
    page.settings.desktopNotify = true;
    for (const permission of ["granted", "default"] as const) {
      const on = control(render(permission), "desktop-notify");
      expect(on, permission).toContain("checked");
      expect(on, permission).not.toContain("disabled");
    }
    page.settings.desktopNotify = false;
    expect(control(render("granted"), "desktop-notify")).not.toContain(
      "checked",
    );
  });

  // The cue also comes with a popup now, so it no longer hangs on the
  // browser notifications.
  it("offers the sound without browser notifications, and the open conversation's with it", () => {
    const html = render("default");
    expect(control(html, "message-sound")).not.toContain("disabled");
    expect(html).toContain("Ton für die geöffnete Unterhaltung");
    const open = control(html, "open-conversation-sound");
    expect(open).not.toContain("checked");
    expect(open).not.toContain("disabled");
    Object.assign(page.settings, {
      messageSound: false,
      openConversationSound: true,
    });
    const off = control(render("default"), "open-conversation-sound");
    expect(off).toContain("checked");
    expect(off).toContain("disabled");
  });
});
