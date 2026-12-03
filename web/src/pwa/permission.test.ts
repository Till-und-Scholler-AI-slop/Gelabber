import { afterEach, describe, expect, it, vi } from "vitest";

import {
  notificationsShownOn,
  readNotificationPermission,
  requestNotificationPermission,
} from "./permission.ts";

afterEach(() => vi.unstubAllGlobals());

describe("the browser's notification permission", () => {
  // GEL-201: the switch never reads "on" while the browser blocks.
  it("lets the switch read on only where the browser may show notifications", () => {
    expect(notificationsShownOn(true, "granted")).toBe(true);
    // Not asked yet: the choice stands, the note below offers to allow.
    expect(notificationsShownOn(true, "default")).toBe(true);
    expect(notificationsShownOn(true, "denied")).toBe(false);
    expect(notificationsShownOn(true, "unsupported")).toBe(false);
    expect(notificationsShownOn(false, "granted")).toBe(false);
  });

  it("reads a browser without notifications as unsupported", async () => {
    vi.stubGlobal("Notification", undefined);
    expect(readNotificationPermission()).toBe("unsupported");
    expect(await requestNotificationPermission()).toBe("unsupported");
  });

  it("takes the answer of an older Safari, which returns nothing", async () => {
    const api = {
      permission: "default",
      requestPermission: vi.fn(async () => {
        api.permission = "granted";
        return undefined;
      }),
    };
    vi.stubGlobal("Notification", api);
    expect(await requestNotificationPermission()).toBe("granted");
  });
});
