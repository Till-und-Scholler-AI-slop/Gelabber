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
