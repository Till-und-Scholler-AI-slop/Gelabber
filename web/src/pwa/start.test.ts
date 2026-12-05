import { afterEach, describe, expect, it, vi } from "vitest";

import { useVoiceChatState } from "../components/voiceChatState.ts";
import { NOTIFICATION_OPEN } from "./notifications.ts";
import { startPwa } from "./start.ts";

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

/** A browser whose page has loaded, and a worker that reports a tap. */
function browser() {
  const register = vi.fn().mockResolvedValue({});
  const serviceWorker = Object.assign(new EventTarget(), { register });
  vi.stubGlobal(
    "window",
    Object.assign(new EventTarget(), { isSecureContext: true }),
  );
  vi.stubGlobal("document", { readyState: "complete" });
  vi.stubGlobal("navigator", { serviceWorker });
  const navigate = vi.fn();
  const tap = (path = "/s/srv/c/chan") =>
    serviceWorker.dispatchEvent(
      new MessageEvent("message", {
        data: { type: NOTIFICATION_OPEN, path, user: "user-1" },
      }),
    );
  return { register, navigate, tap };
}

describe("what the production build starts in a browser", () => {
  it("registers the worker and sends a notification tap through the router", () => {
    vi.stubEnv("PROD", true);
    const { register, navigate, tap } = browser();
    expect(startPwa({ user: () => "user-1", navigate })).toBe(true);
    expect(register).toHaveBeenCalledExactlyOnceWith("/sw.js", {
      scope: "/",
      updateViaCache: "none",
    });
    tap();
    expect(navigate.mock.calls).toEqual([[{ href: "/s/srv/c/chan" }]]);
  });

  // GEL-511: a voice channel's chat message leads to its page, where the
  // chat opens once the router is there. Without the fragment, a tap on
  // the page already shown adds no step to the history.
  it("opens a voice channel's chat after the router has taken the app to its page", async () => {
    vi.stubEnv("PROD", true);
    const { navigate, tap } = browser();
    useVoiceChatState.setState({ asked: null });
    let arrive = () => {};
    navigate.mockReturnValue(
      new Promise<void>((resolve) => {
        arrive = resolve;
      }),
    );
    startPwa({ user: () => "user-1", navigate });
    tap("/s/srv/c/lounge#chat");
    expect(navigate.mock.calls).toEqual([[{ href: "/s/srv/c/lounge" }]]);
    await Promise.resolve();
    expect(useVoiceChatState.getState().asked).toBe(null);
    arrive();
    await vi.waitFor(() =>
      expect(useVoiceChatState.getState().asked).toBe("lounge"),
    );
  });

  it("starts neither under Vite's dev server", () => {
    vi.stubEnv("PROD", false);
    const { register, navigate, tap } = browser();
    expect(startPwa({ user: () => "user-1", navigate })).toBe(false);
    tap();
    expect(register).not.toHaveBeenCalled();
    expect(navigate).not.toHaveBeenCalled();
  });
});
