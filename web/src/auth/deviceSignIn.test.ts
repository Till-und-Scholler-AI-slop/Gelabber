import { describe, expect, it } from "vitest";

import {
  approvalCodeOf,
  approvalTarget,
  approveDeviceUrl,
  approvesDevice,
  formatDeviceCode,
  MAX_CODES,
  parseDeviceCode,
  POLL_MS,
  runDeviceSignIn,
  scannedDeviceCode,
  type DeviceCode,
  type DeviceSignInDeps,
  type DeviceSignInPoll,
  type DeviceSignInTicket,
} from "./deviceSignIn.ts";
import type { User } from "./types.ts";

const code = (value: string) => value as DeviceCode;

describe("a device's code (GEL-266)", () => {
  it("is read in any case, with or without the dash and spaces", () => {
    for (const typed of ["ABCD2345", "abcd-2345", " Abcd 2345 ", "AB-CD-23-45"])
      expect(parseDeviceCode(typed)).toBe("ABCD2345");
  });

  it("refuses what cannot be a code: wrong length, or 0, O, 1, I, L", () => {
    for (const typed of [
      "ABCD234",
      "ABCD23456",
      "ABCD2340",
      "ABCDO345",
      "ABCD1345",
      "ABCDI345",
      "ABCDL345",
      "",
    ])
      expect(parseDeviceCode(typed)).toBeNull();
  });

  it("is shown with a dash after four characters", () => {
    expect(formatDeviceCode(code("ABCD2345"))).toBe("ABCD-2345");
  });
});

describe("a scanned QR code", () => {
  it("leads to this instance's approval page with the code in the fragment", () => {
    expect(approveDeviceUrl("https://chat.example", code("ABCD2345"))).toBe(
      "https://chat.example/approve-device#ABCD2345",
    );
  });

  it("gives the code of an approval link of any instance, or a bare code", () => {
    expect(
      scannedDeviceCode("https://chat.example/approve-device#ABCD2345"),
    ).toBe("ABCD2345");
    expect(
      scannedDeviceCode(
        "https://other.example/gelabber/approve-device/#abcd-2345",
      ),
    ).toBe("ABCD2345");
    expect(scannedDeviceCode("abcd-2345")).toBe("ABCD2345");
  });

  it("gives nothing for any other QR code", () => {
    expect(
      scannedDeviceCode("https://chat.example/invite#ABCD2345"),
    ).toBeNull();
    expect(scannedDeviceCode("https://chat.example/approve-device")).toBeNull();
    expect(scannedDeviceCode("otpauth://totp/Gelabber?secret=ABC")).toBeNull();
    expect(scannedDeviceCode("hello")).toBeNull();
  });

  it("opens Sicherheit with the code, and the sign-in says where it goes on", () => {
    const target = approvalTarget(code("ABCD2345"));
    expect(target).toBe("/settings/security#device=ABCD2345");
    expect(approvalCodeOf(new URL(target, "https://x").hash)).toBe("ABCD2345");
    expect(approvesDevice(target)).toBe(true);
    // A link without a usable code still opens Sicherheit, plainly.
    expect(approvalTarget(null)).toBe("/settings/security");
    expect(approvesDevice("/settings/security")).toBe(false);
    expect(approvesDevice(undefined)).toBe(false);
    expect(approvalCodeOf("#devices")).toBeNull();
  });
});

const ada = { id: "u1", name: "Ada" } as User;

/**
 * The new device's loop with a clock that moves only when the loop waits:
 * each wait is one poll interval. `answers` are what the polls find, in
 * order; once they run out, nobody approves.
 */
function newDevice(answers: DeviceSignInPoll[], lifetime = 120_000) {
  let clock = 0;
  let issued = 0;
  const codes: string[] = [];
  const polled: string[] = [];
  const waits: number[] = [];
  const deps: DeviceSignInDeps = {
    start: () => {
      issued += 1;
      const ticket: DeviceSignInTicket = {
        code: code(`ABCD${2344 + issued}`.slice(0, 8)),
        secret: `secret-${issued}`,
        expiresAt: clock + lifetime,
      };
      return Promise.resolve(ticket);
    },
    poll: (secret) => {
      polled.push(secret);
      return Promise.resolve(answers.shift() ?? "pending");
    },
    wait: (ms, signal) => {
      signal.throwIfAborted();
      waits.push(ms);
      clock += ms;
      return Promise.resolve();
    },
    now: () => clock,
  };
  return { deps, codes, polled, waits };
}

describe("the new device's sign-in", () => {
  it("asks every 2 s and is signed in once a device approved it", async () => {
    const device = newDevice(["pending", "pending", ada]);
    const result = await runDeviceSignIn(
      device.deps,
      (ticket) => device.codes.push(ticket.code),
      new AbortController().signal,
    );
    expect(result).toBe(ada);
    expect(device.codes).toEqual(["ABCD2345"]);
    expect(device.polled).toEqual(["secret-1", "secret-1", "secret-1"]);
    expect(device.waits).toEqual([POLL_MS, POLL_MS, POLL_MS]);
  });

  it("shows a new code when the poll says the old one no longer works", async () => {
    const device = newDevice(["pending", "expired", ada]);
    await runDeviceSignIn(
      device.deps,
      (ticket) => device.codes.push(ticket.code),
      new AbortController().signal,
    );
    expect(device.codes).toEqual(["ABCD2345", "ABCD2346"]);
    expect(device.polled).toEqual(["secret-1", "secret-1", "secret-2"]);
  });

  it("shows a new code once the old one expired, without asking with it", async () => {
    // Two polls fit into a code's life of 5 s.
    const device = newDevice(["pending", "pending", ada], 5_000);
    await runDeviceSignIn(
      device.deps,
      (ticket) => device.codes.push(ticket.code),
      new AbortController().signal,
    );
    expect(device.codes).toEqual(["ABCD2345", "ABCD2346"]);
    expect(device.polled).toEqual(["secret-1", "secret-1", "secret-2"]);
  });

  it("asks again after a failed poll", async () => {
    const device = newDevice([ada]);
    const poll = device.deps.poll;
    let failed = false;
    device.deps.poll = (secret) => {
      if (failed) return poll(secret);
      failed = true;
      return Promise.reject(new TypeError("Failed to fetch"));
    };
    const result = await runDeviceSignIn(
      device.deps,
      () => {},
      new AbortController().signal,
    );
    expect(result).toBe(ada);
  });

  it("stops after ten codes nobody approved", async () => {
    const device = newDevice(Array(MAX_CODES).fill("expired"));
    const result = await runDeviceSignIn(
      device.deps,
      (ticket) => device.codes.push(ticket.code),
      new AbortController().signal,
    );
    expect(result).toBe("stopped");
    expect(device.codes).toHaveLength(MAX_CODES);
  });

  it("stops asking once the panel closes", async () => {
    const device = newDevice([]);
    const controller = new AbortController();
    const polls = () => device.polled.length;
    const poll = device.deps.poll;
    device.deps.poll = (secret) => {
      if (polls() === 2) controller.abort();
      return poll(secret);
    };
    await expect(
      runDeviceSignIn(device.deps, () => {}, controller.signal),
    ).rejects.toMatchObject({ name: "AbortError" });
    expect(polls()).toBe(3);
  });

  it("says so when no code can be had", async () => {
    const device = newDevice([]);
    device.deps.start = () => Promise.reject(new Error("rate limited"));
    await expect(
      runDeviceSignIn(device.deps, () => {}, new AbortController().signal),
    ).rejects.toThrow("rate limited");
  });
});
