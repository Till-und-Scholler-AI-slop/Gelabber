import { describe, expect, it } from "vitest";

import {
  reopensSignOut,
  signOutReturn,
  withoutFeedback,
} from "./signInMethods.ts";

const DEVICE = "00000000-0000-0000-0000-0000000000a2";

describe("coming back to a device sign-out after a fresh sign-in", () => {
  it("returns to Sicherheit with the sign-out to open again", () => {
    expect(signOutReturn("others")).toBe("/settings/security?sign_out=others");
    expect(signOutReturn({ id: DEVICE })).toBe(
      `/settings/security?sign_out=${DEVICE}`,
    );
  });

  it("reopens it only after a sign-in that worked", () => {
    expect(reopensSignOut({ sign_out: "others" })).toBe("others");
    expect(reopensSignOut({ sign_out: DEVICE })).toBe(DEVICE);
    expect(
      reopensSignOut({ sign_out: "others", oidc_error: "failed" }),
    ).toBeNull();
    expect(reopensSignOut({ sign_out: "everything" })).toBeNull();
    expect(reopensSignOut({ sign_out: 1 })).toBeNull();
    expect(reopensSignOut({})).toBeNull();
    expect(reopensSignOut(undefined)).toBeNull();
  });

  it("leaves the address once read", () => {
    expect(withoutFeedback({ sign_out: "others", tab: "x" })).toEqual({
      tab: "x",
    });
  });
});
