import { describe, expect, it } from "vitest";

import { desktopHandoff, validateDesktopSearch } from "./desktopHandoff.ts";

// GEL-262: the desktop app opens /passkey-sign-in?port=&state=&challenge=;
// the page sends them on only when the app made them whole.

const STATE = "s".repeat(43);
const CHALLENGE = "c".repeat(42) + "-";

describe("the desktop app's passkey sign-in address", () => {
  it("keeps the port, state and challenge", () => {
    const search = validateDesktopSearch({
      port: 52417,
      state: STATE,
      challenge: CHALLENGE,
    });
    expect(desktopHandoff(search)).toEqual({
      port: 52417,
      state: STATE,
      challenge: CHALLENGE,
    });
  });

  it("refuses an address the app did not make whole", () => {
    const whole = { port: 52417, state: STATE, challenge: CHALLENGE };
    for (const broken of [
      { ...whole, port: 80 },
      { ...whole, port: 70_000 },
      { ...whole, port: undefined },
      { ...whole, state: "short" },
      { ...whole, state: `${STATE}/` },
      { ...whole, challenge: `${CHALLENGE}x` },
      { ...whole, challenge: undefined },
    ])
      expect(desktopHandoff(validateDesktopSearch(broken))).toBeNull();
  });
});
