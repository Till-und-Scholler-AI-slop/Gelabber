import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { api } from "../api/client.ts";
import {
  resetMediaSettingsForTests,
  useMediaSettings,
} from "../voice/settings.ts";
import {
  decodeKey,
  PUSH_CHOICE_CACHE,
  PUSH_CHOICE_URL,
  resyncPush,
  syncPush,
} from "./push.ts";
import { activeServiceWorker } from "./register.ts";

vi.mock("../api/client.ts", () => ({ api: vi.fn() }));
vi.mock("./register.ts", () => ({ activeServiceWorker: vi.fn() }));
const request = vi.mocked(api);

const KEY = "BAEC";
const OTHER = "BAED";

function pushManager(existing?: Uint8Array) {
  const make = (key: Uint8Array) => ({
    options: { applicationServerKey: key.buffer },
    unsubscribe: vi.fn(async () => true),
    toJSON: () => ({
      endpoint: "https://fcm.googleapis.com/fcm/send/x",
      keys: { p256dh: "p", auth: "a" },
    }),
  });
  const current = existing ? make(existing) : null;
  return {
    current,
    getSubscription: vi.fn(async () => current),
    subscribe: vi.fn(
      async ({ applicationServerKey }: { applicationServerKey: Uint8Array }) =>
        make(applicationServerKey),
    ),
  };
}

describe("Web Push subscription", () => {
  beforeEach(() => {
    vi.stubGlobal("Notification", { permission: "granted" });
    request.mockReset();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    resetMediaSettingsForTests();
  });

  it("decodes the server key from base64url", () => {
    expect([...decodeKey("-_8")]).toEqual([0xfb, 0xff]);
  });

  it("subscribes with the server key and hands the subscription over", async () => {
    request.mockResolvedValueOnce({ key: KEY }).mockResolvedValueOnce(null);
    const manager = pushManager();
    expect(await syncPush({ pushManager: manager } as never)).toBe("on");
    expect(manager.subscribe).toHaveBeenCalledWith({
      userVisibleOnly: true,
      applicationServerKey: decodeKey(KEY),
    });
    expect(request).toHaveBeenLastCalledWith("/push/subscriptions", {
      method: "POST",
      body: {
        endpoint: "https://fcm.googleapis.com/fcm/send/x",
        keys: { p256dh: "p", auth: "a" },
        enabled: true,
        kinds: ["server", "dm", "request", "voice"],
      },
    });
  });

  // GEL-235: the server keeps per subscription whether and what it pushes,
  // and a sync without them would leave the device's choice unsaid.
  it("says with every sync whether this device wants push, and of which kinds", async () => {
    request.mockResolvedValue({ key: KEY });
    const manager = pushManager(decodeKey(KEY));
    vi.mocked(activeServiceWorker).mockResolvedValue({
      pushManager: manager,
    } as never);
    useMediaSettings
      .getState()
      .patch({ pushEnabled: false, pushKinds: ["dm", "voice"] });
    await resyncPush();
    expect(request).toHaveBeenLastCalledWith("/push/subscriptions", {
      method: "POST",
      body: expect.objectContaining({ enabled: false, kinds: ["dm", "voice"] }),
    });
    // Off keeps the subscription the browser holds.
    expect(manager.current?.unsubscribe).not.toHaveBeenCalled();
  });

  // GEL-797: public/sw.js sends it when the browser renews the subscription.
  it("leaves the choice for the worker, also while the server is away", async () => {
    const put = vi.fn<(url: string, choice: Response) => Promise<void>>();
    const open = vi.fn(async () => ({ put }));
    vi.stubGlobal("caches", { open });
    request.mockRejectedValue(new Error("offline"));
    useMediaSettings
      .getState()
      .patch({ pushEnabled: false, pushKinds: ["dm"] });
    await expect(
      syncPush({ pushManager: pushManager() } as never),
    ).rejects.toThrow("offline");
    expect(open).toHaveBeenCalledWith(PUSH_CHOICE_CACHE);
    const [url, choice] = put.mock.calls[0];
    expect(url).toBe(PUSH_CHOICE_URL);
    expect(await choice.json()).toEqual({ enabled: false, kinds: ["dm"] });
  });

  it("keeps a subscription of the same key and replaces one of another", async () => {
    request.mockResolvedValue({ key: KEY });
    const same = pushManager(decodeKey(KEY));
    await syncPush({ pushManager: same } as never);
    expect(same.subscribe).not.toHaveBeenCalled();
    const stale = pushManager(decodeKey(OTHER));
    await syncPush({ pushManager: stale } as never);
    expect(stale.current?.unsubscribe).toHaveBeenCalled();
    expect(stale.subscribe).toHaveBeenCalled();
  });

  it("does nothing without permission, push support or a server key", async () => {
    request.mockResolvedValue({ key: null });
    expect(await syncPush({ pushManager: pushManager() } as never)).toBe(
      "no_key",
    );
    expect(await syncPush({} as never)).toBe("unavailable");
    vi.stubGlobal("Notification", { permission: "default" });
    expect(await syncPush({ pushManager: pushManager() } as never)).toBe("off");
    expect(request).toHaveBeenCalledTimes(1);
  });
});
