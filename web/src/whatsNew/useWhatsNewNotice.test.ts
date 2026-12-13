import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { clearToasts, useToasts } from "../components/toasts.ts";
import { setLocale } from "../i18n/locale.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { offerWhatsNew } from "./useWhatsNewNotice.ts";
import { WHATS_NEW } from "./whatsNew.ts";

const NEWEST = WHATS_NEW[0]!.version;
const KEY = "gelabber.whatsNew";

describe("the what's-new notice", () => {
  let stored: Map<string, string>;
  beforeEach(() => {
    stored = new Map([[KEY, "0.0.1"]]);
    vi.stubGlobal("localStorage", {
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => void stored.set(key, value),
    });
  });
  afterEach(() => {
    clearToasts();
    useVoice.setState({ ...IDLE_VOICE });
    setLocale("de", { persist: false });
    vi.unstubAllGlobals();
  });

  it("names the new version and opens its notes from its button", () => {
    const open = vi.fn();
    expect(offerWhatsNew(open, NEWEST)).toBe(true);
    const [toast] = useToasts.getState().toasts;
    expect(toast?.message).toBe(`Neu in Gelabber ${NEWEST}`);
    expect(toast?.action?.label).toBe("Ansehen");
    toast?.action?.onClick();
    expect(open).toHaveBeenCalledOnce();
  });

  it("speaks the interface's language", () => {
    setLocale("en", { persist: false });
    expect(offerWhatsNew(vi.fn(), NEWEST)).toBe(true);
    const [toast] = useToasts.getState().toasts;
    expect(toast?.message).toBe(`New in Gelabber ${NEWEST}`);
    expect(toast?.action?.label).toBe("View");
  });

  it("waits while a call holds the screen, and comes once it ends", () => {
    for (const call of [
      { status: "joined" as const },
      { playbackBlocked: true },
      {
        lostCall: {
          serverId: "s1",
          channelId: "sofa",
          channelName: "Sofa",
          cause: "connectionLost" as const,
        },
      },
    ]) {
      useVoice.setState({ ...IDLE_VOICE, ...call });
      expect(offerWhatsNew(vi.fn(), NEWEST)).toBe(false);
      expect(useToasts.getState().toasts).toEqual([]);
      // Still unseen: the call did not use it up.
      expect(stored.get(KEY)).toBe("0.0.1");
    }
    useVoice.setState({ ...IDLE_VOICE });
    expect(offerWhatsNew(vi.fn(), NEWEST)).toBe(true);
    expect(stored.get(KEY)).toBe(NEWEST);
  });
});
