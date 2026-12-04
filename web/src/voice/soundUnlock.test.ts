import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { soundUnlockOffer } from "./soundUnlock.ts";

afterEach(() => setLocale("de", { persist: false }));

function harness() {
  const target = new EventTarget();
  const deps = {
    unlock: vi.fn(),
    say: vi.fn<(text: string) => number | null>(() => 7),
    dismiss: vi.fn(),
    target,
  };
  return { target, deps, offer: soundUnlockOffer(deps) };
}

describe("a blocked message sound (GEL-125)", () => {
  it("says so once per page load", () => {
    const { deps, offer } = harness();
    offer();
    offer();
    expect(deps.say).toHaveBeenCalledTimes(1);
    expect(deps.say).toHaveBeenCalledWith(
      "Klicke irgendwo, um Töne zu erlauben",
    );
  });

  it("unlocks on the next click and takes the notice away", () => {
    const { target, deps, offer } = harness();
    offer();
    expect(deps.unlock).not.toHaveBeenCalled();
    target.dispatchEvent(new Event("pointerdown"));
    expect(deps.unlock).toHaveBeenCalledTimes(1);
    expect(deps.dismiss).toHaveBeenCalledWith(7);
    // Once: later clicks and keys do nothing more, and nor does a second
    // block in the same page load.
    target.dispatchEvent(new Event("keydown"));
    offer();
    expect(deps.unlock).toHaveBeenCalledTimes(1);
    expect(deps.say).toHaveBeenCalledTimes(1);
  });

  it("unlocks on a key too, and speaks English", () => {
    setLocale("en", { persist: false });
    const { target, deps, offer } = harness();
    offer();
    expect(deps.say).toHaveBeenCalledWith("Click anywhere to allow sounds");
    target.dispatchEvent(new Event("keydown"));
    expect(deps.unlock).toHaveBeenCalledTimes(1);
  });
});

// GEL-201: the offer to turn notifications on asks for a click itself, and
// answering it unlocks the sound. Its notice would be one overlay too many.
describe("a blocked message sound while the offer is up", () => {
  it("holds the notice back and still unlocks on the next click", () => {
    const target = new EventTarget();
    let offerUp = true;
    const deps = {
      unlock: vi.fn(),
      say: vi.fn<(text: string) => number | null>(() => 7),
      dismiss: vi.fn(),
      target,
      quiet: () => offerUp,
    };
    soundUnlockOffer(deps)();
    expect(deps.say).not.toHaveBeenCalled();
    target.dispatchEvent(new Event("pointerdown"));
    expect(deps.unlock).toHaveBeenCalledTimes(1);
    expect(deps.dismiss).not.toHaveBeenCalled();
    offerUp = false;
  });

  it("is wired to the offer of the page", async () => {
    /** A fresh page whose message cue the browser blocks. */
    async function page(offerUp: boolean) {
      vi.resetModules();
      const target = new EventTarget();
      const listening = vi.spyOn(target, "addEventListener");
      vi.stubGlobal("window", target);
      vi.stubGlobal(
        "Audio",
        class {
          src = "";
          volume = 1;
          play = async () => {
            throw Object.assign(new Error("autoplay"), {
              name: "NotAllowedError",
            });
          };
          pause() {}
        },
      );
      const { playMessageSound } = await import("./callSounds.ts");
      const { useToasts } = await import("../components/toasts.ts");
      const { useNotificationOffer } =
        await import("../pwa/notificationOffer.ts");
      if (offerUp) useNotificationOffer.setState({ userId: "ada" });
      playMessageSound();
      // Handled: the page waits for the click that unlocks.
      await vi.waitFor(() =>
        expect(listening).toHaveBeenCalledWith(
          "pointerdown",
          expect.any(Function),
          true,
        ),
      );
      return useToasts.getState().toasts.map((toast) => toast.message);
    }
    expect(await page(false)).toEqual(["Klicke irgendwo, um Töne zu erlauben"]);
    expect(await page(true)).toEqual([]);
    vi.unstubAllGlobals();
  });
});
