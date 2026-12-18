import { afterEach, describe, expect, it } from "vitest";

import { ApiError } from "../api/client.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  disconnectConfirm,
  keepsASignIn,
  oidcErrorRows,
  signInFeedback,
  needsFreshSignIn,
  needsReauth,
  REAUTH_WINDOW_MS,
  reopensDeactivation,
  reopensDeletion,
  signInProvider,
  withPassword,
  withoutFeedback,
} from "./signInMethods.ts";
import type { DeviceSession } from "./devices.ts";
import type { SignInMethods } from "./types.ts";

afterEach(() => setLocale("de", { persist: false }));

const google = (connected: boolean, configured = true) => ({
  id: "google",
  name: "Google",
  configured,
  connected: connected
    ? { email: "lena@example.test", since: "2026-11-10T10:00:00Z" }
    : null,
});

describe("what a link flow reports back to Sicherheit", () => {
  it("keeps a provider id and a known oidc_error", () => {
    expect(
      signInFeedback({ connected: "google", oidc_error: "identity_taken" }),
    ).toEqual({ connected: "google", oidcError: "identity_taken" });
  });

  it("reopens Passwort festlegen only after a sign-in that worked", () => {
    expect(signInFeedback({ set_password: 1 })).toEqual({ setPassword: true });
    expect(signInFeedback({ set_password: "1" })).toEqual({
      setPassword: true,
    });
    expect(signInFeedback({ set_password: 1, oidc_error: "failed" })).toEqual({
      oidcError: "failed",
    });
    expect(signInFeedback({ set_password: "yes" })).toEqual({});
  });

  it("opens Passkey hinzufügen, from the desktop app or a fresh sign-in (GEL-262)", () => {
    expect(signInFeedback({ add_passkey: 1 })).toEqual({ addPasskey: true });
    expect(signInFeedback({ add_passkey: 1, oidc_error: "failed" })).toEqual({
      oidcError: "failed",
    });
  });

  it("drops anything else", () => {
    expect(signInFeedback({ oidc_error: "registration_closed" })).toEqual({});
    expect(signInFeedback({ connected: "<b>x</b>" })).toEqual({});
    expect(signInFeedback({ connected: 3 })).toEqual({});
    expect(signInFeedback(undefined)).toEqual({});
    expect(signInFeedback(null)).toEqual({});
  });
});

describe("the address after the feedback was read", () => {
  it("loses the feedback and keeps everything else", () => {
    expect(
      withoutFeedback({
        connected: "google",
        oidc_error: "failed",
        delete: 1,
        deactivate: 1,
        set_password: 1,
        add_passkey: 1,
        tab: 2,
      }),
    ).toEqual({ tab: 2 });
    expect(withoutFeedback({})).toEqual({});
  });
});

describe("coming back to Konto löschen from a fresh sign-in", () => {
  it("opens the dialog again only when the sign-in worked", () => {
    expect(reopensDeletion({ delete: 1 })).toBe(true);
    expect(reopensDeletion({ delete: "1" })).toBe(true);
    expect(reopensDeletion({ delete: 1, oidc_error: "failed" })).toBe(false);
    expect(reopensDeletion({ delete: 2 })).toBe(false);
    expect(reopensDeletion({})).toBe(false);
    expect(reopensDeletion(undefined)).toBe(false);
  });

  it("opens Konto deaktivieren again the same way, apart from deleting (GEL-287)", () => {
    expect(reopensDeactivation({ deactivate: 1 })).toBe(true);
    expect(reopensDeactivation({ deactivate: 1, oidc_error: "failed" })).toBe(
      false,
    );
    expect(reopensDeactivation({ delete: 1 })).toBe(false);
    expect(reopensDeletion({ deactivate: 1 })).toBe(false);
  });
});

describe("whether a step wants a fresh sign-in before anything is typed", () => {
  const NOW = Date.parse("2026-12-01T12:00:00Z");
  const session = (minutesAgo: number, current = true): DeviceSession => ({
    id: `00000000-0000-0000-0000-00000000000${current ? 1 : 2}`,
    client: "firefox",
    os: "linux",
    version: null,
    created_at: new Date(NOW - minutesAgo * 60_000).toISOString(),
    last_used_at: new Date(NOW).toISOString(),
    current,
    new: false,
  });

  it("follows the age of this device's sign-in, with a minute to type", () => {
    expect(REAUTH_WINDOW_MS).toBe(10 * 60_000);
    expect(needsFreshSignIn([session(2)], NOW)).toBe(false);
    expect(needsFreshSignIn([session(8.5)], NOW)).toBe(false);
    expect(needsFreshSignIn([session(9)], NOW)).toBe(true);
    expect(needsFreshSignIn([session(60 * 24)], NOW)).toBe(true);
  });

  it("reads only the current session", () => {
    expect(needsFreshSignIn([session(600, false), session(1)], NOW)).toBe(
      false,
    );
    expect(needsFreshSignIn([session(1, false), session(600)], NOW)).toBe(true);
  });

  it("leaves it to the API while the list is unknown", () => {
    expect(needsFreshSignIn(undefined, NOW)).toBe(false);
    expect(needsFreshSignIn([], NOW)).toBe(false);
    expect(needsFreshSignIn([session(1, false)], NOW)).toBe(false);
  });
});

describe("the provider a password-less account signs in with", () => {
  it("is a connected one, preferring one still configured", () => {
    const methods: SignInMethods = {
      password: false,
      providers: [
        { ...google(true, false), id: "old", name: "Alt" },
        google(true),
      ],
    };
    expect(signInProvider(methods)).toEqual({ id: "google", name: "Google" });
  });

  it("falls back to one the operator turned off", () => {
    expect(
      signInProvider({ password: false, providers: [google(true, false)] }),
    ).toEqual({ id: "google", name: "Google" });
  });

  it("is none while nothing is connected", () => {
    expect(
      signInProvider({ password: true, providers: [google(false)] }),
    ).toBeNull();
  });
});

describe("the rows an oidc_error shows on", () => {
  it("is the rows that could have started a link", () => {
    expect(
      oidcErrorRows({
        password: true,
        providers: [{ ...google(true), id: "a" }, google(false)],
      }),
    ).toEqual(["google"]);
  });

  it("is the first row when every provider is connected", () => {
    expect(
      oidcErrorRows({ password: true, providers: [google(true)] }),
    ).toEqual(["google"]);
    expect(oidcErrorRows({ password: true, providers: [] })).toEqual([]);
  });
});

describe("the question before Trennen", () => {
  it("names the provider, in the interface's language", () => {
    expect(disconnectConfirm("Google")).toEqual({
      title: "Google trennen?",
      message:
        "Du meldest dich dann nicht mehr mit Google an. Verbinden kannst du es jederzeit wieder.",
      confirmLabel: "Trennen",
    });
    setLocale("en", { persist: false });
    expect(disconnectConfirm("Google").title).toBe("Disconnect Google?");
  });
});

describe("setting a first password", () => {
  it("asks for a fresh sign-in only on reauth_required", () => {
    expect(needsReauth(new ApiError("reauth_required", 403, ""))).toBe(true);
    expect(needsReauth(new ApiError("validation_failed", 422, ""))).toBe(false);
    expect(needsReauth(new Error("reauth_required"))).toBe(false);
  });

  it("marks the password set and keeps the providers", () => {
    const methods: SignInMethods = {
      password: false,
      providers: [google(true)],
    };
    expect(withPassword(methods)).toEqual({
      password: true,
      providers: [google(true)],
    });
    expect(withPassword(undefined)).toBeUndefined();
  });
});

describe("the last way to sign in (GEL-262)", () => {
  const passkey = (id: string) => ({
    id,
    name: id,
    created_at: "2026-12-01T10:00:00Z",
    last_used_at: null,
  });
  const account = (
    password: boolean,
    providers: ReturnType<typeof google>[],
    passkeys: string[],
  ): SignInMethods => ({
    password,
    providers,
    passkeys: { available: true, registered: passkeys.map(passkey) },
  });

  it("lets a provider go while a passkey remains", () => {
    expect(
      keepsASignIn(account(false, [google(true)], ["a"]), {
        provider: "google",
      }),
    ).toBe(true);
    expect(
      keepsASignIn(account(false, [google(true)], []), { provider: "google" }),
    ).toBe(false);
  });

  it("keeps the last passkey of an account without password or provider", () => {
    expect(keepsASignIn(account(false, [], ["a"]), { passkey: "a" })).toBe(
      false,
    );
    expect(keepsASignIn(account(false, [], ["a", "b"]), { passkey: "a" })).toBe(
      true,
    );
    expect(
      keepsASignIn(account(false, [google(true)], ["a"]), { passkey: "a" }),
    ).toBe(true);
    expect(
      keepsASignIn(account(false, [google(false)], ["a"]), { passkey: "a" }),
    ).toBe(false);
    expect(keepsASignIn(account(true, [], ["a"]), { passkey: "a" })).toBe(true);
  });

  it("counts no passkeys from a server that sends none", () => {
    expect(
      keepsASignIn(
        { password: false, providers: [google(true)] },
        { provider: "google" },
      ),
    ).toBe(false);
  });
});
