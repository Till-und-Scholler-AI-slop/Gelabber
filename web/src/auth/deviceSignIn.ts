// Signing in a new device by approving it on one that is signed in
// (GEL-266). The new device shows an 8-character code and a QR code of
// `{origin}/approve-device#{code}`, and asks every 2 s whether it was
// approved; the signed-in device types or scans the code, looks it up, and
// approves it.

import { api, ApiError, serverNow } from "../api/client.ts";
import type { DeviceClient, DeviceOs } from "./devices.ts";
import { SECURITY_PATH } from "./signInMethods.ts";
import type { AssertionJSON, RequestOptionsJSON } from "./passkeys.ts";
import type { User } from "./types.ts";

/** The characters a code is made of: no 0, O, 1, I or L. */
const ALPHABET = /^[23456789ABCDEFGHJKMNPQRSTUVWXYZ]{8}$/;

/** A code as the API reads it: 8 characters of the alphabet, no dash. */
export type DeviceCode = string & { readonly __brand: "DeviceCode" };

/** What was typed, in any case, with or without spaces and the dash. */
export function parseDeviceCode(typed: string): DeviceCode | null {
  const code = typed.toUpperCase().replace(/[\s-]/g, "");
  return ALPHABET.test(code) ? (code as DeviceCode) : null;
}

/** "ABCD-2345". */
export function formatDeviceCode(code: DeviceCode): string {
  return `${code.slice(0, 4)}-${code.slice(4)}`;
}

/** The path the QR code leads to; the code follows in the fragment. */
export const APPROVE_DEVICE_PATH = "/approve-device";

/** What the QR code holds: this instance's approval page with the code. */
export function approveDeviceUrl(origin: string, code: DeviceCode): string {
  return `${origin}${APPROVE_DEVICE_PATH}#${code}`;
}

/** The code a scanned QR code holds: a bare code, or a link whose path ends
 * in `/approve-device` and whose fragment is one. */
export function scannedDeviceCode(text: string): DeviceCode | null {
  const bare = parseDeviceCode(text);
  if (bare) return bare;
  let url: URL;
  try {
    url = new URL(text);
  } catch {
    return null;
  }
  if (!url.pathname.replace(/\/+$/, "").endsWith(APPROVE_DEVICE_PATH))
    return null;
  return parseDeviceCode(url.hash.replace(/^#/, ""));
}

// ---------------------------------------------------------------------------
// The new device.

/** A code to show, and the secret only this device holds for its polls. */
export type DeviceSignInTicket = {
  code: DeviceCode;
  secret: string;
  /** Server time (epoch ms) after which the code no longer works. */
  expiresAt: number;
};

/** `POST /api/auth/device-sign-in`: a new code for this device. */
export async function startDeviceSignIn(): Promise<DeviceSignInTicket> {
  const answer = await api<{
    code: string;
    secret: string;
    expires_at: string;
  }>("/auth/device-sign-in", { method: "POST", body: {} });
  const code = parseDeviceCode(answer.code);
  const expiresAt = Date.parse(answer.expires_at);
  if (!code || !Number.isFinite(expiresAt))
    throw new ApiError("malformed_answer", 200, "Unreadable device code");
  return { code, secret: answer.secret, expiresAt };
}

/** What one poll found: nothing yet, a code that no longer works, or the
 * account this device is now signed in to. */
export type DeviceSignInPoll = "pending" | "expired" | User;

/** How often the new device asks. */
export const POLL_MS = 2_000;

/** After this many codes nobody approved, the panel stops asking until
 * the person asks for a new one: an abandoned tab polls for 20 minutes. */
export const MAX_CODES = 10;

/** How the loop meets the outside world; tests pass their own. */
export type DeviceSignInDeps = {
  start: () => Promise<DeviceSignInTicket>;
  poll: (secret: string) => Promise<DeviceSignInPoll>;
  /** Resolves after `ms`, rejects once `signal` aborts. */
  wait: (ms: number, signal: AbortSignal) => Promise<void>;
  now: () => number;
};

/**
 * Shows codes until one is approved: `onCode` with each new one, a new one
 * when the old one expires or the poll says it no longer works. Resolves
 * with the signed-in account, or `"stopped"` after `MAX_CODES` codes;
 * rejects when a code cannot be had, or with an `AbortError` once `signal`
 * aborts. A poll that fails (offline, a server fault) is asked again.
 */
export async function runDeviceSignIn(
  deps: DeviceSignInDeps,
  onCode: (ticket: DeviceSignInTicket) => void,
  signal: AbortSignal,
): Promise<User | "stopped"> {
  for (let shown = 0; shown < MAX_CODES; shown += 1) {
    signal.throwIfAborted();
    const ticket = await deps.start();
    signal.throwIfAborted();
    onCode(ticket);
    for (;;) {
      await deps.wait(POLL_MS, signal);
      if (deps.now() >= ticket.expiresAt) break;
      const answer = await deps
        .poll(ticket.secret)
        .catch(() => "pending" as const);
      signal.throwIfAborted();
      if (answer === "expired") break;
      if (answer !== "pending") return answer;
    }
  }
  return "stopped";
}

/** `setTimeout` as a promise that an abort ends early. */
export function wait(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    signal.throwIfAborted();
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", stop);
      resolve();
    }, ms);
    const stop = () => {
      clearTimeout(timer);
      reject(signal.reason as Error);
    };
    signal.addEventListener("abort", stop, { once: true });
  });
}

export const DEFAULT_CLOCK = { wait, now: serverNow } as const;

// ---------------------------------------------------------------------------
// The signed-in device.

/** `POST /api/auth/device-sign-in/lookup`: the device that waits. */
export type WaitingDevice = {
  client: DeviceClient;
  os: DeviceOs;
  version: string | null;
  created_at: string;
  /** This account confirms with a code or a passkey. */
  two_factor: boolean;
  /** And may use a passkey for it. */
  passkey: boolean;
};

export async function lookupDevice(code: DeviceCode): Promise<WaitingDevice> {
  return api<WaitingDevice>("/auth/device-sign-in/lookup", {
    method: "POST",
    body: { device_code: code },
  });
}

/** How the approval confirms while two-factor sign-in is on. */
export type ApprovalProof =
  | { kind: "none" }
  | { kind: "code"; code: string }
  | { kind: "passkey"; ceremony: string; credential: AssertionJSON };

/** `POST /api/auth/device-sign-in/approve`: signs the device in (204). */
export async function approveDevice(
  code: DeviceCode,
  proof: ApprovalProof,
): Promise<void> {
  const body =
    proof.kind === "code"
      ? { code: proof.code }
      : proof.kind === "passkey"
        ? { ceremony: proof.ceremony, credential: proof.credential }
        : {};
  await api<null>("/auth/device-sign-in/approve", {
    method: "POST",
    body: { device_code: code, ...body },
  });
}

/** `POST /api/auth/device-sign-in/passkey`: the challenge the account's
 * passkey signs to approve. */
export async function startApprovalPasskey(): Promise<{
  ceremony: string;
  options: RequestOptionsJSON;
}> {
  return api("/auth/device-sign-in/passkey", { method: "POST" });
}

/** Whether an approval failed on the device's code: it is wrong, expired
 * or approved already. */
export function deviceCodeRefused(error: unknown): boolean {
  return error instanceof ApiError && error.fields.device_code !== undefined;
}

// ---------------------------------------------------------------------------
// The way from a scanned QR code to the approval: `/approve-device#{code}`
// opens Sicherheit with the dialog, through the sign-in when signed out.

const APPROVE_FRAGMENT = "device";

/** Sicherheit with the approval dialog open for `code`; the code stays in
 * the fragment, which reaches no log. */
export function approvalTarget(code: DeviceCode | null): string {
  return code ? `${SECURITY_PATH}#${APPROVE_FRAGMENT}=${code}` : SECURITY_PATH;
}

/** The code of `approvalTarget`'s fragment, if it holds one. */
export function approvalCodeOf(hash: string): DeviceCode | null {
  const value = new URLSearchParams(hash.replace(/^#/, "")).get(
    APPROVE_FRAGMENT,
  );
  return value ? parseDeviceCode(value) : null;
}

/** Whether a sign-in continues to an approval, for the page to say so. */
export function approvesDevice(target: string | undefined): boolean {
  return target?.startsWith(`${SECURITY_PATH}#${APPROVE_FRAGMENT}=`) ?? false;
}
