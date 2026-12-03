import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import {
  askedKey,
  notificationsAsked,
  offerNotifications,
  resetNotificationOfferForTests,
} from "../pwa/notificationOffer.ts";
import { refreshNotificationPermission } from "../pwa/permission.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { MessageAlertSettings } from "./MessageAlertSettings.tsx";
import { NotificationOffer } from "./NotificationOffer.tsx";

// No push service in a test browser.
vi.mock("../pwa/push.ts", () => ({ syncPush: async () => "off" }));
vi.mock("../auth/scope.ts", async (original) => ({
  ...(await original<typeof import("../auth/scope.ts")>()),
  useUserId: () => "ada",
}));

const ADA = "ada";

/** The browser: what it allows now, and what it answers when asked. */
function browser(permission: string, answer: string | Error = permission) {
  const api = {
    permission,
    requestPermission: vi.fn(async () => {
      if (answer instanceof Error) throw answer;
      api.permission = answer;
      return answer;
    }),
  };
  vi.stubGlobal("Notification", api);
  refreshNotificationPermission();
  return api;
}

const offer = () => page.getByText(/^Verpasse keine Nachricht/);
const accept = () =>
  page.getByRole("button", { name: "Benachrichtigungen einschalten" });
const notNow = () => page.getByRole("button", { name: "Nicht jetzt" });
const enabled = () => useMediaSettings.getState().desktopNotify;

function forget() {
  localStorage.removeItem(askedKey(ADA));
  resetNotificationOfferForTests();
  useMediaSettings.getState().patch({ desktopNotify: false });
}

// GEL-201: the offer, from the message that raises it to its answer.
describe("the offer to turn notifications on", () => {
  beforeEach(forget);
  afterEach(() => {
    forget();
    vi.unstubAllGlobals();
    refreshNotificationPermission();
  });

  it("asks the browser from the click, turns the switch on and does not come back", async () => {
    const api = browser("default", "granted");
    await render(<NotificationOffer userId={ADA} />);
    expect(offer().query()).toBeNull();
    offerNotifications(ADA);
    await expect.element(offer()).toBeVisible();

    await userEvent.click(accept());
    await expect.element(offer()).not.toBeInTheDocument();
    expect(api.requestPermission).toHaveBeenCalledOnce();
    expect(enabled()).toBe(true);
    expect(notificationsAsked(ADA)).toBe(true);
  });

  it("goes with „Nicht jetzt“, without asking the browser", async () => {
    const api = browser("default", "granted");
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await userEvent.click(notNow());
    await expect.element(offer()).not.toBeInTheDocument();
    expect(api.requestPermission).not.toHaveBeenCalled();
    expect(enabled()).toBe(false);
    expect(notificationsAsked(ADA)).toBe(true);
    // The next message written to the account raises nothing.
    offerNotifications(ADA);
    expect(offer().query()).toBeNull();
  });

  it("stays and says so where the browser could not ask", async () => {
    browser("default", new TypeError("no prompt here"));
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await userEvent.click(accept());
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent(
        "Die Berechtigung konnte nicht abgefragt werden. Versuche es erneut.",
      );
    await expect.element(offer()).toBeVisible();
    await expect.element(accept()).toBeEnabled();
    expect(enabled()).toBe(false);
    expect(notificationsAsked(ADA)).toBe(false);
  });

  it("goes when another tab of the browser answered it, not for another account's answer", async () => {
    browser("default");
    await render(<NotificationOffer userId={ADA} />);
    offerNotifications(ADA);
    await expect.element(offer()).toBeVisible();
    // What the browser tells the other tabs of a `localStorage` write.
    const told = (key: string) =>
      window.dispatchEvent(new StorageEvent("storage", { key, newValue: "1" }));
    told(askedKey("bob"));
    await expect.element(offer()).toBeVisible();
    told(askedKey(ADA));
    await expect.element(offer()).not.toBeInTheDocument();
  });

  it("goes when the switch in the settings is set by hand", async () => {
    browser("default", "granted");
    await render(
      <>
        <NotificationOffer userId={ADA} />
        <MessageAlertSettings />
      </>,
    );
    offerNotifications(ADA);
    await expect.element(offer()).toBeVisible();
    await userEvent.click(
      page.getByRole("switch", {
        name: "Browser-Benachrichtigung, wenn der Tab nicht im Vordergrund ist",
      }),
    );
    await expect.element(offer()).not.toBeInTheDocument();
    expect(enabled()).toBe(true);
    expect(notificationsAsked(ADA)).toBe(true);
  });
});
