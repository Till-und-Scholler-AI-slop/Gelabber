import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  resetMediaSettingsForTests,
  useMediaSettings,
} from "../voice/settings.ts";
import { useVoice } from "../voice/voiceStore.ts";
import {
  acceptNotificationOffer,
  deferNotificationOffer,
  endNotificationOffer,
  mayOfferNotifications,
  notificationOfferShown,
  notificationsAsked,
  OFFER_CONFIRM_MS,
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
const phase = () => useNotificationOffer.getState().phase;
/** A later page load: the page forgets, the browser's storage does not. */
const reload = () => resetNotificationOfferForTests(Date.now() + 1);

beforeEach(() => {
  storage();
  subscribed.mockClear();
});
afterEach(() => {
  vi.useRealTimers();
  useVoice.setState({ status: "idle" });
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

  it("asks the browser and turns the switch on together, and says so for a moment", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const api = browser("default", "granted");
    offerNotifications("ada");
    expect(await acceptNotificationOffer("ada")).toBe("granted");
    expect(api.requestPermission).toHaveBeenCalledOnce();
    expect(useMediaSettings.getState().desktopNotify).toBe(true);
    // This browser subscribes to Web Push at once, not on the next start.
    expect(subscribed).toHaveBeenCalledOnce();
    expect(notificationsAsked("ada")).toBe(true);
    // GEL-201 design pass: the card says that they are on, then goes.
    expect([offered(), phase()]).toEqual(["ada", "on"]);
    vi.advanceTimersByTime(OFFER_CONFIRM_MS - 1);
    expect(offered()).toBe("ada");
    vi.advanceTimersByTime(1);
    expect(offered()).toBeNull();
  });

  it("ends where the browser blocks them, and says where to allow them", async () => {
    browser("default", "denied");
    offerNotifications("ada");
    expect(await acceptNotificationOffer("ada")).toBe("denied");
    expect(useMediaSettings.getState().desktopNotify).toBe(false);
    expect(subscribed).not.toHaveBeenCalled();
    expect([offered(), phase()]).toEqual(["ada", "blocked"]);
    expect(notificationsAsked("ada")).toBe(true);
    // Not again, not even after a reload.
    reload();
    browser("default");
    offerNotifications("ada");
    expect(offered()).toBeNull();
  });

  it("stays up where the browser prompt was only closed, and uses nothing up", async () => {
    browser("default", "default");
    offerNotifications("ada");
    expect(await acceptNotificationOffer("ada")).toBe("default");
    expect(useMediaSettings.getState().desktopNotify).toBe(false);
    expect([offered(), phase()]).toEqual(["ada", "offer"]);
    expect(notificationsAsked("ada")).toBe(false);
  });

  it("comes once more in a later page load after „Nicht jetzt“, then never", () => {
    browser("default");
    offerNotifications("ada");
    deferNotificationOffer("ada");
    expect(offered()).toBeNull();
    // Not again in this page.
    offerNotifications("ada");
    expect(offered()).toBeNull();
    // A tab that was open before it was put off does not offer it either.
    resetNotificationOfferForTests(Date.now() - 60_000);
    offerNotifications("ada");
    expect(offered()).toBeNull();
    // A later page load offers it once more.
    reload();
    offerNotifications("ada");
    expect(offered()).toBe("ada");
    deferNotificationOffer("ada");
    // The second "Nicht jetzt" ends it, also for later page loads.
    reload();
    offerNotifications("ada");
    expect(offered()).toBeNull();
    // Another account on this browser has not been asked.
    offerNotifications("bob");
    expect(offered()).toBe("bob");
  });

  it("ends once the switch is set by hand", () => {
    browser("default");
    offerNotifications("ada");
    endNotificationOffer("ada");
    expect(offered()).toBeNull();
    reload();
    offerNotifications("ada");
    expect(offered()).toBeNull();
  });

  it("waits while a call is joined", () => {
    browser("default");
    offerNotifications("ada");
    expect(notificationOfferShown()).toBe(true);
    useVoice.setState({ status: "joined" });
    expect(notificationOfferShown()).toBe(false);
    // Held, not dropped: it shows when the call ends.
    expect(offered()).toBe("ada");
    useVoice.setState({ status: "idle" });
    expect(notificationOfferShown()).toBe(true);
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
    deferNotificationOffer("ada");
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
