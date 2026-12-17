import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { NotificationPermissionState } from "../messages/notify.ts";

// A server render reads a store's first state: the test holds the stores.
const page = vi.hoisted(() => ({
  permission: "default" as NotificationPermissionState,
  mobile: false,
  settings: {
    messageToasts: true,
    desktopNotify: false,
    messageSound: true,
    openConversationSound: false,
    unreadDot: true,
    pushEnabled: true,
    pushKinds: ["server", "dm", "request", "voice"] as string[],
    patch: () => {},
  },
}));
vi.mock("../voice/settings.ts", async (original) => ({
  ...(await original<typeof import("../voice/settings.ts")>()),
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
    mobile: page.mobile,
  }),
}));
vi.mock("../auth/scope.ts", () => ({ useUserId: () => "me" }));
vi.mock("../pwa/notificationOffer.ts", () => ({
  endNotificationOffer: () => {},
}));
vi.mock("../pwa/push.ts", () => ({
  syncPush: async () => "off",
  resyncPush: async () => undefined,
}));
vi.mock("../voice/callSounds.ts", () => ({ playMessageSound: () => {} }));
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

import { MessageAlertSettings } from "./MessageAlertSettings.tsx";

beforeEach(() => {
  page.permission = "default";
  page.mobile = false;
  Object.assign(page.settings, {
    desktopNotify: false,
    messageSound: true,
    openConversationSound: false,
    unreadDot: true,
    pushEnabled: true,
    pushKinds: ["server", "dm", "request", "voice"],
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
    // Still in the tab order, with its reason (GEL-514).
    expect(blocked).toContain('aria-disabled="true"');
    expect(blocked).not.toContain(' disabled=""');
    // The state first, in a line of its own, then this device's steps.
    expect(html).toContain(
      '<span class="settings-row-note__state"><span class="settings-row-note__dot" aria-hidden="true"></span>Vom Browser blockiert.</span>',
    );
    expect(html).toContain("Klicke auf das Symbol links neben der Adresse");
    // A browser without notifications here cannot be switched on either.
    const none = control(render("unsupported"), "desktop-notify");
    expect(none).not.toContain("checked");
    expect(none).toContain('aria-disabled="true"');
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

  it("shows whether unread messages get a dot (GEL-204)", () => {
    const html = render("default");
    expect(control(html, "unread-dot")).toContain("checked");
    expect(html).toContain("Punkt für ungelesene Nachrichten anzeigen");
    page.settings.unreadDot = false;
    expect(control(render("default"), "unread-dot")).not.toContain("checked");
  });

  // Design review F9 (GEL-512): a short label, and a hint that says when
  // the preview shows.
  it("names the voice chat's preview shortly and says when it shows", () => {
    const html = render("default");
    expect(html).toContain("Chat-Vorschau im Sprachkanal");
    expect(html).toContain(
      "Zeigt neue Nachrichten kurz auf der Seite des Sprachkanals, solange sein Chat geschlossen ist.",
    );
    expect(html).not.toContain("Bühne");
  });

  // GEL-201 design pass: a phone plays no cue of its own for a
  // notification, so the hint says what sounds there.
  it("says what sounds on this device", () => {
    expect(render("default")).toContain(
      "Bei Benachrichtigungen und beim Popup einer Direktnachricht oder Erwähnung. Nie, während du taubgeschaltet bist.",
    );
    page.mobile = true;
    const phone = render("default");
    expect(phone).toContain(
      "Auf dem Handy klingen Benachrichtigungen so, wie das Gerät eingestellt ist.",
    );
    expect(phone).not.toContain("Nie, während du taubgeschaltet bist.");
    // Nothing to hear there either (GEL-514).
    expect(phone).not.toContain(">Anhören</button>");
    page.mobile = false;
    expect(render("default")).toContain(">Anhören</button>");
  });

  // GEL-247: the browser plays Gelabber's sounds itself, so the system's
  // Do Not Disturb holds the banners but not them; volume and the call
  // sounds are set under Audio.
  it("says the system's Do Not Disturb leaves the sounds on, and points to Audio", () => {
    const dnd =
      "„Nicht stören“ deines Systems schaltet Gelabbers Töne im Browser nicht stumm. Dafür wählst du im Benutzermenü „Nicht stören“.";
    const audio =
      '<a href="/settings/audio" class="settings-link">Lautstärke und Signaltöne stehen unter Audio</a>';
    const desktop = render("default");
    expect(desktop).toContain(dnd);
    expect(desktop).toContain(audio);
    // A phone's notifications sound as the device is set, its Do Not
    // Disturb included.
    page.mobile = true;
    const phone = render("default");
    expect(phone).not.toContain(dnd);
    expect(phone).toContain(audio);
  });

  // GEL-235: push per device, with what it brings hanging on it.
  it("shows this device's push and its kinds, the kinds only with push on", () => {
    page.settings.pushKinds = ["dm", "voice"];
    const html = render("granted");
    expect(html).toContain("Push auf diesem Gerät");
    expect(html).toContain("Ausschalten behält die Erlaubnis des Browsers.");
    expect(control(html, "device-push")).toContain("checked");
    for (const [kind, label, on] of [
      ["server", "Servernachrichten", false],
      ["dm", "Direktnachrichten", true],
      ["request", "Freundschafts- und Nachrichtenanfragen", false],
      ["voice", "Anrufe und Live", true],
    ] as const) {
      expect(html).toContain(label);
      const box = control(html, `push-kind-${kind}`);
      expect(box, kind).toContain('type="checkbox"');
      expect(box.includes("checked"), kind).toBe(on);
      expect(box, kind).not.toContain("disabled");
    }
    page.settings.pushEnabled = false;
    const off = render("granted");
    expect(control(off, "device-push")).not.toContain("checked");
    expect(control(off, "push-kind-dm")).toContain("checked");
    expect(control(off, "push-kind-dm")).toContain(' disabled=""');
  });

  it("never reads push on while the browser blocks notifications, and says why", () => {
    const html = render("denied");
    const push = control(html, "device-push");
    expect(push).not.toContain("checked");
    expect(push).toContain('aria-disabled="true"');
    expect(push).toContain('aria-describedby="device-push-note"');
    expect(html).toContain(
      "Geht erst, wenn der Browser Benachrichtigungen erlaubt.",
    );
    expect(control(html, "push-kind-dm")).toContain(' disabled=""');
    // Not asked yet: push comes once the browser allows it.
    expect(control(render("default"), "device-push")).not.toContain(
      "aria-disabled",
    );
  });
});
