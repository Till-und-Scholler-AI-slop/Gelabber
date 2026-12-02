import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  resetMediaSettingsForTests,
  useMediaSettings,
} from "../voice/settings.ts";
import {
  acceptNotificationOffer,
  dismissNotificationOffer,
  mayOfferNotifications,
  notificationsAsked,
  offerNotifications,
  resetNotificationOfferForTests,
  useNotificationOffer,
} from "./notificationOffer.ts";
import { syncPush } from "./push.ts";

vi.mock("./push.ts", () => ({ syncPush: vi.fn(async () => "on") }));
const subscribed = vi.mocked(syncPush);

/** The browser: what it allows now, and what it answers when asked. */
function browser(permission: string, answer = permission) {
  const api = {
    permission,
    requestPermission: vi.fn(async () => {
      api.permission = answer;
      return answer;
    }),
  };
  vi.stubGlobal("Notification", api);
  return api;
}

/** `localStorage`, shared by the tabs of a browser. */
function storage() {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
  });
  return kept;
}

const offered = () => useNotificationOffer.getState().userId;

beforeEach(() => {
  storage();
  subscribed.mockClear();
});
afterEach(() => {
  resetNotificationOfferForTests();
  resetMediaSettingsForTests();
  vi.unstubAllGlobals();
});

describe("the offer to turn notifications on", () => {
  it("comes with the first message written to the account while they are off", () => {
    browser("default");
    expect(offered()).toBeNull();
    offerNotifications("ada");
    expect(offered()).toBe("ada");
  });

  it("has nothing to offer where the browser blocks or lacks notifications, or they are on", () => {
    browser("denied");
    offerNotifications("ada");
    expect(offered()).toBeNull();
    vi.stubGlobal("Notification", undefined);
    offerNotifications("ada");
    expect(offered()).toBeNull();
    browser("granted");
    useMediaSettings.getState().patch({ desktopNotify: true });
    offerNotifications("ada");
    expect(offered()).toBeNull();
    // Allowed once, the switch off: one click turns them on again.
    useMediaSettings.getState().patch({ desktopNotify: false });
    offerNotifications("ada");
    expect(offered()).toBe("ada");
    expect(
      mayOfferNotifications({
        permission: "default",
        enabled: false,
        asked: true,
      }),
    ).toBe(false);
  });

  it("asks the browser and turns the switch on together", async () => {
    const api = browser("default", "granted");
    offerNotifications("ada");
    expect(await acceptNotificationOffer("ada")).toBe("granted");
    expect(api.requestPermission).toHaveBeenCalledOnce();
    expect(useMediaSettings.getState().desktopNotify).toBe(true);
    // This browser subscribes to Web Push at once, not on the next start.
    expect(subscribed).toHaveBeenCalledOnce();
    expect(offered()).toBeNull();
  });

  it("leaves the switch off where the browser says no, and does not come back", async () => {
    for (const answer of ["denied", "default"]) {
      storage();
      resetNotificationOfferForTests();
      browser("default", answer);
      offerNotifications("ada");
      expect(await acceptNotificationOffer("ada")).toBe(answer);
      expect(useMediaSettings.getState().desktopNotify, answer).toBe(false);
      expect(subscribed).not.toHaveBeenCalled();
      expect(offered()).toBeNull();
      browser("default");
      offerNotifications("ada");
      expect(offered(), answer).toBeNull();
    }
  });

  it("comes once per account in this browser, also after a reload", () => {
    browser("default");
    offerNotifications("ada");
    dismissNotificationOffer("ada");
    expect(offered()).toBeNull();
    expect(notificationsAsked("ada")).toBe(true);
    // A reload forgets the page, not the browser's storage.
    resetNotificationOfferForTests();
    offerNotifications("ada");
    expect(offered()).toBeNull();
    // Another account on this browser has not been asked.
    offerNotifications("bob");
    expect(offered()).toBe("bob");
  });

  it("holds for the page where the browser keeps no storage", () => {
    vi.stubGlobal("localStorage", {
      getItem: () => {
        throw new DOMException("blocked", "SecurityError");
      },
      setItem: () => {
        throw new DOMException("blocked", "SecurityError");
      },
    });
    browser("default");
    offerNotifications("ada");
    dismissNotificationOffer("ada");
    offerNotifications("ada");
    expect(offered()).toBeNull();
  });

  it("stays up for another try where the browser could not ask", async () => {
    const api = browser("default");
    api.requestPermission.mockRejectedValue(new TypeError("not now"));
    offerNotifications("ada");
    await expect(acceptNotificationOffer("ada")).rejects.toThrow("not now");
    expect(offered()).toBe("ada");
    expect(notificationsAsked("ada")).toBe(false);
  });
});
