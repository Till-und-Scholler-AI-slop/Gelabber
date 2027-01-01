import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  ApiError,
  api,
  getCsrfToken,
  resetSharedSessionForTests,
  synchronizeSharedSession,
} from "../api/client.ts";
import { setLocale } from "../i18n/locale.ts";
import { syncPush } from "../pwa/push.ts";
import { accountsHere } from "./accountsHere.ts";
import { scopeGeneration } from "./scope.ts";
import {
  accountEndedElsewhere,
  accountEndedHere,
  addAccount,
  logoutAll,
  switchAccount,
  changePassword,
  checkSession,
  chooseRecentAvatar,
  claimProfileWrite,
  completeOidc,
  endAccount,
  disconnectProvider,
  ensureSession,
  login,
  logout,
  loggedOutOnPurpose,
  noteSessionEnd,
  OIDC_LEAVING_MS,
  pollDeviceSignIn,
  oidcPending,
  register,
  requestConfirmationMail,
  requestPasswordReset,
  resetPassword,
  resetSessionForTests,
  retrySession,
  sessionEndReason,
  setPassword,
  signInForDesktop,
  signInMethods,
  signInWithCode,
  signInWithPasskey,
  startOidc,
  rereadAccount,
  updateProfile,
  uploadAvatar,
  useProfileWrites,
  useSession,
  useSessionProblems,
  verifyEmail,
} from "./session.ts";
import type { User } from "./types.ts";
import { fakeUser } from "./user.testing.ts";

const NO_CONSENT = { accept_terms: false, age_confirmed: false };

vi.mock("../pwa/push.ts", () => ({
  syncPush: vi.fn(() => Promise.resolve("off")),
}));
// The browser's prompt; passkeys.test.ts covers what it sends.
vi.mock("./passkeys.ts", async (original) => ({
  ...(await original<typeof import("./passkeys.ts")>()),
  getPasskey: vi.fn(() => Promise.resolve({ id: "AQI" })),
}));

const ada = fakeUser("u1", "Ada", { created_at: "2026-09-13T00:00:00Z" });

function json(status: number, body: unknown): Response {
  return Response.json(body, { status });
}

/** Routes by "METHOD path" and records every call. */
function fakeApi(routes: Record<string, () => Response | Promise<Response>>) {
  const calls: string[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
      const key = `${init?.method ?? "GET"} ${String(input)}`;
      calls.push(key);
      const route = routes[key];
      if (!route) throw new Error(`unexpected request ${key}`);
      return Promise.resolve(route());
    }),
  );
  return calls;
}

describe("session store", () => {
  beforeEach(() => resetSessionForTests());
  afterEach(() => vi.unstubAllGlobals());

  it("bootstraps once and shares the request", async () => {
    const calls = fakeApi({
      "GET /api/auth/session": () => json(200, { user: ada, csrf_token: "c1" }),
    });

    await Promise.all([ensureSession(), ensureSession(), ensureSession()]);

    expect(calls).toEqual(["GET /api/auth/session"]);
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c1");

    await ensureSession();
    expect(calls).toHaveLength(1);
  });

  it("keeps the operator flag next to the user", async () => {
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: ada, csrf_token: "c1", operator: true }),
      "PATCH /api/me": () => json(200, { ...ada, name: "Ada L." }),
      "POST /api/auth/logout": () => json(200, { csrf_token: "c2" }),
    });

    await ensureSession();
    expect(useSession.getState().operator).toBe(true);
    // A profile write answers with the user alone; the flag stays.
    await updateProfile({ name: "Ada L." });
    expect(useSession.getState().operator).toBe(true);
    await logout();
    expect(useSession.getState().operator).toBe(false);
  });

  // GEL-111
  it("reads the account again, but never over a change made meanwhile", async () => {
    let answer!: () => void;
    const held = new Promise<void>((resolve) => (answer = resolve));
    fakeApi({
      "GET /api/auth/session": () => json(200, { user: ada, csrf_token: "c1" }),
      "GET /api/me": async () => {
        await held;
        return json(200, { ...ada, name: "Ada alt" });
      },
      "PATCH /api/me": () => json(200, { ...ada, name: "Ada neu" }),
    });
    await ensureSession();
    const reread = rereadAccount();
    await updateProfile({ name: "Ada neu" });
    answer();
    await reread;
    expect(useSession.getState().user?.name).toBe("Ada neu");
    await rereadAccount();
    expect(useSession.getState().user?.name).toBe("Ada alt");
  });

  it("keeps an unreachable session unresolved and retries authoritatively", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(() => Promise.reject(new TypeError("Failed to fetch"))),
    );
    await ensureSession();
    expect(useSession.getState().status).toBe("unknown");
    expect(useSessionProblems.getState().bootstrap).not.toBeNull();
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: ada, csrf_token: "recovered" }),
    });
    await ensureSession();
    expect(useSession.getState().status).toBe("authenticated");
    expect(useSessionProblems.getState().bootstrap).toBeNull();
  });

  it("keeps reporting the failure while a retry runs", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(() => Promise.reject(new TypeError("Failed to fetch"))),
    );
    await ensureSession();
    const problem = useSessionProblems.getState().bootstrap;
    expect(problem).not.toBeNull();
    expect(useSessionProblems.getState().retryAt).not.toBeNull();

    let answer: (response: Response) => void = () => {};
    const fetch = vi.fn(
      () => new Promise<Response>((resolve) => (answer = resolve)),
    );
    vi.stubGlobal("fetch", fetch);
    const retry = retrySession();
    expect(useSessionProblems.getState()).toMatchObject({
      bootstrap: problem,
      checking: true,
      retryAt: null,
    });
    // The request goes out once the auth cookie lock is held.
    await vi.waitFor(() => expect(fetch).toHaveBeenCalledOnce());
    answer(json(200, { user: ada, csrf_token: "back" }));
    await retry;
    expect(useSessionProblems.getState()).toMatchObject({
      bootstrap: null,
      checking: false,
      retryAt: null,
    });
    expect(useSession.getState().status).toBe("authenticated");
  });

  /** The waits between session checks that all end in `answer`. */
  async function waits(answer: () => Promise<Response>, checks: number) {
    vi.useFakeTimers();
    try {
      const at: number[] = [];
      const ask = vi.fn(() => {
        at.push(Date.now());
        return answer();
      });
      vi.stubGlobal("fetch", ask);
      await ensureSession();
      while (at.length <= checks) await vi.advanceTimersToNextTimerAsync();
      return at.slice(1).map((time, i) => (time - at[i]!) / 1000);
    } finally {
      vi.useRealTimers();
    }
  }
  const within = (wait: number, step: number) => {
    expect(wait).toBeGreaterThanOrEqual(step * 0.8 - 0.001);
    expect(wait).toBeLessThanOrEqual(step * 1.2 + 0.001);
  };

  // GEL-1102: whoever opens the app during a restart is in within moments.
  it.each([
    ["nobody answers", () => Promise.reject(new TypeError("offline"))],
    [
      "a proxy answers",
      () => Promise.resolve(new Response("", { status: 502 })),
    ],
  ])(
    "looks for an absent server every 2 s, then every 5 s: %s",
    async (_, answer) => {
      const seen = await waits(answer, 40);
      seen.slice(0, 30).forEach((wait) => within(wait, 2));
      seen.slice(30).forEach((wait) => within(wait, 5));
      // Apps that wait together do not ask together.
      expect(new Set(seen).size).toBeGreaterThan(1);
    },
  );

  it("asks a server that answers with an error less and less often", async () => {
    const seen = await waits(
      () => Promise.resolve(json(500, { error: "internal" })),
      5,
    );
    [2, 5, 15, 30, 30].forEach((step, i) => within(seen[i]!, step));
  });

  it("does not ask again before a limit has passed", async () => {
    const limited = { error: "rate_limited", retry_after: 47 };
    const seen = await waits(() => Promise.resolve(json(429, limited)), 3);
    for (const wait of seen) {
      expect(wait).toBeGreaterThanOrEqual(47);
      expect(wait).toBeLessThanOrEqual(48);
    }
  });

  it("lets a page nobody looks at wait longer", async () => {
    vi.stubGlobal(
      "document",
      Object.assign(new EventTarget(), { visibilityState: "hidden" }),
    );
    const seen = await waits(() => Promise.reject(new TypeError("offline")), 5);
    [2, 5, 15, 30, 30].forEach((step, i) => within(seen[i]!, step));
  });

  it("retries at once when the browser is back online", async () => {
    // The browser's global events, without a `window` the client would use.
    const page = new EventTarget();
    vi.stubGlobal("addEventListener", page.addEventListener.bind(page));
    vi.stubGlobal("removeEventListener", page.removeEventListener.bind(page));
    vi.stubGlobal(
      "fetch",
      vi.fn(() => Promise.reject(new TypeError("Failed to fetch"))),
    );
    await ensureSession();
    expect(useSession.getState().status).toBe("unknown");

    const calls = fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: ada, csrf_token: "online" }),
    });
    page.dispatchEvent(new Event("online"));
    await vi.waitFor(() =>
      expect(useSession.getState().status).toBe("authenticated"),
    );
    expect(calls).toEqual(["GET /api/auth/session"]);
    expect(useSessionProblems.getState().retryAt).toBeNull();
  });

  it("keeps why the server ended the session until the next sign-in (GEL-83)", async () => {
    noteSessionEnd("password_changed");
    expect(sessionEndReason()).toBe("password_changed");
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
    });
    await login("ada@example.com", "password123");
    // A later end the gateway does not explain is an expiry again.
    expect(sessionEndReason()).toBeNull();
  });

  it("login flips the store before the caller continues", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
    });

    const user = await login("ada@example.com", "password123");

    expect(user).toEqual(ada);
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c2");
  });

  it("signs an account with two-factor sign-in in only with its code (GEL-258)", async () => {
    const ticket = "ab".repeat(32);
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c0" }),
      "POST /api/auth/login": () => json(200, { mfa_required: true, ticket }),
      "POST /api/auth/login/mfa": () =>
        json(200, { user: ada, csrf_token: "c2" }),
    });
    const fetch = vi.mocked(globalThis.fetch);
    await ensureSession();

    expect(await login("ada@example.com", "password123")).toEqual({
      mfa_required: true,
      ticket,
    });
    await ensureSession();
    expect(useSession.getState().status).toBe("anonymous");

    expect(await signInWithCode(ticket, "123456")).toEqual(ada);
    expect(
      JSON.parse(String(fetch.mock.calls.at(-1)?.[1]?.body)) as unknown,
    ).toEqual({ ticket, code: "123456" });
    expect(useSession.getState().status).toBe("authenticated");
  });

  it("signs in with a passkey, and the store follows (GEL-262)", async () => {
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c0" }),
      "POST /api/auth/passkey/login/start": () =>
        json(200, { ceremony: "k", options: { publicKey: {} } }),
      "POST /api/auth/passkey/login/finish": () =>
        json(200, { user: ada, csrf_token: "c2" }),
    });
    await ensureSession();
    expect(await signInWithPasskey()).toEqual(ada);
    expect(useSession.getState().status).toBe("authenticated");
    expect(getCsrfToken()).toBe("c2");
  });

  it("refuses an unknown passkey with its own code (GEL-262)", async () => {
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c0" }),
      "POST /api/auth/passkey/login/start": () =>
        json(200, { ceremony: "k", options: { publicKey: {} } }),
      "POST /api/auth/passkey/login/finish": () =>
        json(401, { error: "passkey_rejected", message: "unknown" }),
    });
    await ensureSession();
    await expect(signInWithPasskey()).rejects.toMatchObject({
      code: "passkey_rejected",
    });
    expect(useSession.getState().status).toBe("anonymous");
  });

  it("asks for a confirmation mail unless the sign-in is only a check (GEL-243)", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
    });
    const fetch = vi.mocked(globalThis.fetch);
    const lastBody = (): unknown =>
      JSON.parse(String(fetch.mock.calls.at(-1)?.[1]?.body));

    await login("ada@example.com", "password123");
    expect(lastBody()).toEqual({
      email: "ada@example.com",
      password: "password123",
      resend_confirmation: true,
    });
    await login("ada@example.com", "password123", {
      resendConfirmation: false,
    });
    expect(lastBody()).toEqual({
      email: "ada@example.com",
      password: "password123",
      resend_confirmation: false,
    });
  });

  it("login failure leaves the store anonymous and rethrows the ApiError", async () => {
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c0" }),
      "POST /api/auth/login": () =>
        json(401, { error: "invalid_credentials", message: "wrong" }),
    });
    await ensureSession();

    await expect(login("ada@example.com", "nope")).rejects.toMatchObject({
      code: "invalid_credentials",
    });
    expect(useSession.getState()).toEqual({
      status: "anonymous",
      user: null,
      operator: false,
    });
  });

  it("login with an account the client cannot read fails, not signs out", async () => {
    const unreadable = { ...ada, locale: undefined };
    vi.spyOn(console, "warn").mockImplementation(() => {});
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c0" }),
      "POST /api/auth/login": () =>
        json(200, { user: unreadable, csrf_token: "c1" }),
    });
    await ensureSession();

    await expect(login("ada@example.com", "password123")).rejects.toMatchObject(
      { code: "internal" },
    );
    expect(useSession.getState().status).toBe("anonymous");
  });

  it("a bootstrap with an account the client cannot read retries, not signs out", async () => {
    const unreadable = { ...ada, locale: undefined };
    vi.spyOn(console, "warn").mockImplementation(() => {});
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: unreadable, csrf_token: "c1" }),
    });
    await ensureSession();
    expect(useSession.getState().status).toBe("unknown");
    expect(useSessionProblems.getState().bootstrap).not.toBeNull();
  });

  it("register signs in like login", async () => {
    fakeApi({
      "POST /api/auth/register": () =>
        json(201, { user: ada, csrf_token: "c3" }),
    });
    await register(
      "ada@example.com",
      "password123",
      "Ada",
      "ada",
      {},
      NO_CONSENT,
    );
    expect(useSession.getState().status).toBe("authenticated");
  });

  it("register asks for the language this device shows", async () => {
    let body: unknown;
    vi.stubGlobal(
      "fetch",
      vi.fn((_input: RequestInfo | URL, init?: RequestInit) => {
        body = JSON.parse(String(init?.body));
        return Promise.resolve(
          json(201, { user: { ...ada, locale: "en" }, csrf_token: "c3" }),
        );
      }),
    );
    setLocale("en", { persist: false });
    try {
      await register(
        "ada@example.com",
        "password123",
        "Ada",
        "ada",
        {},
        NO_CONSENT,
      );
    } finally {
      setLocale("de", { persist: false });
    }
    expect(body).toMatchObject({
      name: "Ada",
      username: "ada",
      locale: "en",
    });
  });

  it("register sends the admission codes it is given, and none otherwise", async () => {
    const bodies: unknown[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn((_input: RequestInfo | URL, init?: RequestInit) => {
        bodies.push(JSON.parse(String(init?.body)));
        return Promise.resolve(json(201, { user: ada, csrf_token: "c3" }));
      }),
    );
    await register(
      "ada@example.com",
      "password123",
      "Ada",
      "ada",
      {
        invitation: "k7m2p9qrs4tx",
        server_invite: "abcdefghjkmn",
      },
      { accept_terms: true, age_confirmed: true },
    );
    await register(
      "ada@example.com",
      "password123",
      "Ada",
      "ada",
      {},
      NO_CONSENT,
    );
    expect(bodies[0]).toMatchObject({
      invitation: "k7m2p9qrs4tx",
      server_invite: "abcdefghjkmn",
      accept_terms: true,
      age_confirmed: true,
    });
    expect(bodies[1]).not.toHaveProperty("invitation");
    expect(bodies[1]).not.toHaveProperty("server_invite");
  });

  it("register with account mail stays signed out until the link is opened", async () => {
    fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c0" }),
      "POST /api/auth/register": () =>
        json(202, { user: null, csrf_token: "c3", verification_sent: true }),
      "POST /api/auth/verify-email": () =>
        json(200, { user: ada, csrf_token: "c4" }),
    });
    await ensureSession();

    const user = await register(
      "ada@example.com",
      "password123",
      "Ada",
      "ada",
      {},
      NO_CONSENT,
    );
    expect(user).toBeNull();
    expect(useSession.getState()).toEqual({
      status: "anonymous",
      user: null,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c3");

    expect(await verifyEmail("f".repeat(64), "password123")).toEqual(ada);
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c4");
  });

  it("a reset link signs in; asking for one changes nothing", async () => {
    const calls = fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c0" }),
      "POST /api/auth/password-reset": () => json(202, {}),
      "POST /api/auth/password-reset/confirm": () =>
        json(200, { user: ada, csrf_token: "c5", providers_removed: 1 }),
    });
    await ensureSession();

    await requestPasswordReset("ada@example.com");
    expect(useSession.getState().status).toBe("anonymous");

    expect(await resetPassword("f".repeat(64), "password123")).toEqual({
      signedIn: ada,
      providersRemoved: 1,
    });
    expect(useSession.getState().status).toBe("authenticated");
    expect(calls).toContain("POST /api/auth/password-reset/confirm");
  });

  it("asking for a new confirmation link changes nothing either", async () => {
    const calls = fakeApi({
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c0" }),
      "POST /api/auth/verify-email/resend": () => json(202, {}),
    });
    const fetch = vi.mocked(globalThis.fetch);
    await ensureSession();

    await requestConfirmationMail("ada@example.com");
    const body: unknown = JSON.parse(
      String(fetch.mock.calls.at(-1)?.[1]?.body),
    );
    expect(body).toEqual({ email: "ada@example.com" });
    expect(calls).toContain("POST /api/auth/verify-email/resend");
    expect(useSession.getState().status).toBe("anonymous");
    expect(getCsrfToken()).toBe("c0");
  });

  it("logout is optimistic: the tab is out before the server answers", async () => {
    let release: (() => void) | undefined;
    const pending = new Promise<Response>((resolve) => {
      release = () => resolve(json(200, { csrf_token: "c4" }));
    });
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/auth/logout": () => pending,
    });
    await login("ada@example.com", "password123");

    const done = logout();
    expect(useSession.getState()).toEqual({
      status: "anonymous",
      user: null,
      operator: false,
    });

    release?.();
    await done;
    expect(getCsrfToken()).toBe("c4");
  });

  it("endAccount signs this tab out once the server deleted it", async () => {
    const calls = fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "DELETE /api/me": () => json(202, { csrf_token: "c7" }),
    });
    await login("ada@example.com", "password123");

    await endAccount(
      { end: "deleted", keepMessages: false },
      { password: "password123" },
    );
    expect(calls).toContain("DELETE /api/me");
    // The choice goes with every deletion; the API takes a missing one for
    // "delete them too" (GEL-291).
    const [, init] = vi
      .mocked(fetch)
      .mock.calls.find(([, sent]) => sent?.method === "DELETE")!;
    expect(JSON.parse(String(init!.body))).toEqual({
      password: "password123",
      keep_messages: false,
    });
    expect(useSession.getState()).toEqual({
      status: "anonymous",
      user: null,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c7");
    expect(loggedOutOnPurpose()).toBe(true);
    expect(accountEndedHere()).toBe("deleted");
  });

  it("endAccount leaves the tab signed in when it is refused", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "DELETE /api/me": () =>
        json(409, {
          error: "owns_servers",
          message: "Transfer or delete your servers first.",
          servers: [{ id: "s1", name: "Wohnzimmer", member_count: 5 }],
        }),
    });
    await login("ada@example.com", "password123");

    await expect(
      endAccount(
        { end: "deleted", keepMessages: true },
        { password: "password123" },
      ),
    ).rejects.toMatchObject({
      code: "owns_servers",
      body: { servers: [{ id: "s1", name: "Wohnzimmer", member_count: 5 }] },
    });
    expect(useSession.getState().status).toBe("authenticated");
    expect(loggedOutOnPurpose()).toBe(false);
    expect(accountEndedHere()).toBeNull();
  });

  it("changePassword keeps the account signed in with the new token", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/auth/password": () =>
        json(200, { user: ada, csrf_token: "c6" }),
    });
    await login("ada@example.com", "password123");

    vi.mocked(syncPush).mockClear();
    await expect(
      changePassword("password123", "battery staple"),
    ).resolves.toEqual(ada);
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c6");
    // The change ended every session, and with them this browser's push row.
    expect(syncPush).toHaveBeenCalledOnce();
  });

  it("changePassword surfaces a wrong current password as a field error", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/auth/password": () =>
        json(422, {
          error: "validation_failed",
          message: "Some fields are invalid.",
          fields: { current_password: "wrong" },
        }),
    });
    await login("ada@example.com", "password123");
    vi.mocked(syncPush).mockClear();

    await expect(
      changePassword("nope", "battery staple"),
    ).rejects.toMatchObject({
      code: "validation_failed",
      fields: { current_password: "wrong" },
    });
    expect(useSession.getState().status).toBe("authenticated");
    expect(syncPush).not.toHaveBeenCalled();
  });

  it("keeps local logout but exposes failed server revocation for retry", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/auth/logout": () => json(500, { error: "internal" }),
    });
    await login("ada@example.com", "password123");
    await expect(logout()).resolves.toBeUndefined();
    expect(useSession.getState().status).toBe("anonymous");
    expect(useSessionProblems.getState().logout).not.toBeNull();
    fakeApi({
      "POST /api/auth/logout": () => json(200, { csrf_token: "out" }),
    });
    await logout();
    expect(useSessionProblems.getState().logout).toBeNull();
  });

  it.each(["login", "register"])(
    "keeps failed revocation retry after a rejected %s attempt",
    async (operation) => {
      fakeApi({
        "POST /api/auth/login": () =>
          json(200, { user: ada, csrf_token: "c1" }),
        "POST /api/auth/logout": () => json(500, { error: "internal" }),
      });
      await login(ada.email, "password");
      await logout();
      const warning = useSessionProblems.getState().logout;
      fakeApi({
        [`POST /api/auth/${operation}`]: () =>
          json(422, { error: "validation_failed" }),
      });
      await expect(
        operation === "login"
          ? login(ada.email, "wrong")
          : register(ada.email, "wrong", "Ada", "ada", {}, NO_CONSENT),
      ).rejects.toBeInstanceOf(ApiError);
      expect(useSessionProblems.getState().logout).toBe(warning);
      fakeApi({
        "POST /api/auth/logout": () => json(200, { csrf_token: "out" }),
      });
      await logout();
      expect(useSessionProblems.getState().logout).toBeNull();
    },
  );

  it("does not let a late logout error overwrite a new login", async () => {
    let finish!: (response: Response) => void;
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "in" }),
      "POST /api/auth/logout": () =>
        new Promise<Response>((resolve) => {
          finish = resolve;
        }),
    });
    await login("ada@example.com", "password123");
    const out = logout();
    await vi.waitFor(() => expect(finish).toBeTypeOf("function"));
    const inAgain = login("ada@example.com", "password123");
    finish(json(500, { error: "internal" }));
    await Promise.all([out, inAgain]);
    expect(useSession.getState().user?.id).toBe(ada.id);
    expect(useSessionProblems.getState().logout).toBeNull();
  });

  it("profile update is optimistic and confirms with the server row", async () => {
    let resolveMe: ((r: Response) => void) | undefined;
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "PATCH /api/me": () =>
        new Promise<Response>((resolve) => {
          resolveMe = resolve;
        }),
    });
    await login("ada@example.com", "password123");

    const done = updateProfile({
      name: " Ada Lovelace ",
      avatar_url: "https://cdn.example/a.png",
    });
    expect(useSession.getState().user).toMatchObject({
      name: "Ada Lovelace",
      avatar_url: "https://cdn.example/a.png",
    });

    const fromServer = { ...ada, name: "Ada Lovelace", avatar_url: null };
    resolveMe?.(json(200, fromServer));
    await done;
    expect(useSession.getState().user).toEqual(fromServer);
  });

  it("checkSession signs the tab out when the server ended the session", async () => {
    let user: User | null = ada;
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "GET /api/auth/session": () => json(200, { user, csrf_token: "c3" }),
    });
    await login("ada@example.com", "password123");
    const generation = scopeGeneration();

    await checkSession();
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(scopeGeneration()).toBe(generation);

    user = null;
    await checkSession();
    expect(useSession.getState()).toEqual({
      status: "anonymous",
      user: null,
      operator: false,
    });
  });

  it("a 401 from any request flips the tab to anonymous", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "PATCH /api/me": () =>
        json(401, { error: "unauthenticated", message: "Sign in required." }),
    });
    await login("ada@example.com", "password123");
    expect(useSession.getState().status).toBe("authenticated");

    await expect(updateProfile({ name: "X" })).rejects.toMatchObject({
      code: "unauthenticated",
    });
    expect(useSession.getState()).toEqual({
      status: "anonymous",
      user: null,
      operator: false,
    });
  });

  it("a csrf re-bootstrap without a user flips the tab to anonymous", async () => {
    let attempt = 0;
    const calls = fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "GET /api/auth/session": () =>
        json(200, { user: null, csrf_token: "c9" }),
      "PATCH /api/me": () => {
        attempt += 1;
        return attempt === 1
          ? json(403, { error: "csrf_invalid", message: "stale" })
          : json(401, { error: "unauthenticated", message: "gone" });
      },
    });
    await login("ada@example.com", "password123");

    await expect(updateProfile({ name: "X" })).rejects.toMatchObject({
      name: "AbortError",
    });
    expect(useSession.getState()).toEqual({
      status: "anonymous",
      user: null,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c9");
    expect(calls.filter((call) => call === "PATCH /api/me")).toHaveLength(1);
  });

  it("a csrf re-bootstrap that still has the user keeps the tab signed in", async () => {
    let attempt = 0;
    const renamed = { ...ada, name: "Ada (other tab)" };
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "GET /api/auth/session": () =>
        json(200, { user: renamed, csrf_token: "c9" }),
      "PATCH /api/me": () => {
        attempt += 1;
        return attempt === 1
          ? json(403, { error: "csrf_invalid", message: "stale" })
          : json(200, { ...renamed, name: "X" });
      },
    });
    await login("ada@example.com", "password123");

    await updateProfile({ name: "X" });
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: { ...renamed, name: "X" },
      operator: false,
    });
  });

  it("avatar upload sends the image as is and stores the server row", async () => {
    const uploaded = {
      ...ada,
      avatar_url: "/api/avatars/u1/7c9e6679-7425-40de-944b-e07fc1f90ae7",
    };
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "PUT /api/me/avatar": () => json(200, uploaded),
    });
    const fetchMock = vi.mocked(fetch);
    await login("ada@example.com", "password123");

    const image = new Blob(["jpeg bytes"], { type: "image/jpeg" });
    const pending = uploadAvatar(image);
    // Not optimistic: nothing changes before the server stored the file.
    expect(useSession.getState().user).toEqual(ada);
    await expect(pending).resolves.toEqual(uploaded);
    const sent = fetchMock.mock.calls.at(-1)?.[1];
    expect(sent?.body).toBe(image);
    expect(new Headers(sent?.headers).get("Content-Type")).toBe("image/jpeg");
    expect(new Headers(sent?.headers).get("x-csrf-token")).toBe("c2");
    expect(useSession.getState().user).toEqual(uploaded);
  });

  // GEL-332
  it("choosing an earlier picture sends no body and stores the server row", async () => {
    const file = "7c9e6679-7425-40de-944b-e07fc1f90ae7";
    const chosen = { ...ada, avatar_url: `/api/avatars/u1/${file}` };
    const calls = fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      [`PUT /api/me/avatar/${file}`]: () => json(200, chosen),
    });
    await login("ada@example.com", "password123");

    await expect(chooseRecentAvatar(file)).resolves.toEqual(chosen);
    expect(calls.at(-1)).toBe(`PUT /api/me/avatar/${file}`);
    expect(vi.mocked(fetch).mock.calls.at(-1)?.[1]?.body).toBeUndefined();
    expect(useSession.getState().user).toEqual(chosen);
  });

  it("a failed avatar upload leaves the signed-in user unchanged", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "PUT /api/me/avatar": () =>
        json(429, { error: "rate_limited", message: "x" }),
    });
    await login("ada@example.com", "password123");

    const error = await uploadAvatar(new Blob(["x"], { type: "image/png" }))
      .then(() => null)
      .catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(useSession.getState().user).toEqual(ada);
  });

  it("profile update rolls back on error", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "PATCH /api/me": () =>
        json(422, {
          error: "validation_failed",
          message: "x",
          fields: { avatar_url: "invalid" },
        }),
    });
    await login("ada@example.com", "password123");

    const error = await updateProfile({ avatar_url: "javascript:x" }).catch(
      (e: unknown) => e,
    );
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).fields).toEqual({ avatar_url: "invalid" });
    expect(useSession.getState().user).toEqual(ada);
  });
});

describe("password change across tabs", () => {
  const FENCE = "gelabber:auth-generation";
  let storage: Map<string, string>;
  beforeEach(() => {
    resetSharedSessionForTests();
    resetSessionForTests();
    storage = new Map();
    vi.stubGlobal(
      "window",
      Object.assign(new EventTarget(), {
        localStorage: {
          getItem: (key: string) => storage.get(key) ?? null,
          setItem: (key: string, value: string) => void storage.set(key, value),
          removeItem: (key: string) => void storage.delete(key),
        },
      }),
    );
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    resetSharedSessionForTests();
  });

  it("a wrong current password leaves this tab signed in for its next request", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/auth/password": () =>
        json(422, {
          error: "validation_failed",
          message: "Some fields are invalid.",
          fields: { current_password: "wrong" },
        }),
      "GET /api/servers": () => json(200, []),
    });
    await login("ada@example.com", "password123");
    const generation = scopeGeneration();

    await expect(
      changePassword("nope", "battery staple"),
    ).rejects.toMatchObject({ code: "validation_failed" });
    // The unread poll, a few seconds later.
    await expect(api("/servers")).resolves.toEqual([]);
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(scopeGeneration()).toBe(generation);
  });

  it("a passkey sign-in for the desktop app leaves this tab signed in (GEL-262)", async () => {
    const redirect = "http://127.0.0.1:52417/callback?state=s&code=c";
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/auth/passkey/login/start": () =>
        json(200, { ceremony: "k", options: { publicKey: {} } }),
      "POST /api/auth/passkey/login/finish": () => json(200, { redirect }),
      "GET /api/servers": () => json(200, []),
    });
    await login("ada@example.com", "password123");
    const generation = scopeGeneration();
    const fetch = vi.mocked(globalThis.fetch);

    const desktop = { port: 52417, state: "s", challenge: "c" };
    expect(await signInForDesktop(desktop)).toBe(redirect);
    expect(
      JSON.parse(String(fetch.mock.calls.at(-1)?.[1]?.body)) as unknown,
    ).toEqual({ ceremony: "k", credential: { id: "AQI" }, desktop });
    await expect(api("/servers")).resolves.toEqual([]);
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(scopeGeneration()).toBe(generation);
  });

  it("a refused account deletion leaves this tab signed in for its next request", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "DELETE /api/me": () =>
        json(422, {
          error: "validation_failed",
          message: "Some fields are invalid.",
          fields: { password: "wrong" },
        }),
      "GET /api/servers": () => json(200, []),
    });
    await login("ada@example.com", "password123");
    const generation = scopeGeneration();

    await expect(
      endAccount({ end: "deleted", keepMessages: true }, { password: "nope" }),
    ).rejects.toMatchObject({
      code: "validation_failed",
    });
    await expect(api("/servers")).resolves.toEqual([]);
    expect(useSession.getState().status).toBe("authenticated");
    expect(scopeGeneration()).toBe(generation);
  });

  it("an account deletion settles the shared cookie state as signed out", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "DELETE /api/me": () => json(202, { csrf_token: "c7" }),
    });
    await login("ada@example.com", "password123");

    await endAccount(
      { end: "deleted", keepMessages: true },
      { email: "ada@example.com" },
    );
    expect(JSON.parse(storage.get(FENCE)!)).toMatchObject({
      phase: "settled",
      userId: null,
      ended: "deleted",
    });
    expect(JSON.parse(storage.get(FENCE)!)).not.toHaveProperty("keepsAccount");
    expect(useSession.getState().status).toBe("anonymous");
  });

  it("a deactivation signs this tab out and tells the other tabs why (GEL-287)", async () => {
    const calls = fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/me/deactivate": () => json(200, { csrf_token: "c8" }),
    });
    await login("ada@example.com", "password123");

    await endAccount({ end: "deactivated" }, { password: "password123" });
    expect(calls).toContain("POST /api/me/deactivate");
    const [, init] = vi
      .mocked(fetch)
      .mock.calls.find(([url]) => String(url).endsWith("/me/deactivate"))!;
    expect(JSON.parse(String(init!.body))).toEqual({ password: "password123" });
    expect(useSession.getState().status).toBe("anonymous");
    expect(getCsrfToken()).toBe("c8");
    expect(accountEndedHere()).toBe("deactivated");
    expect(JSON.parse(storage.get(FENCE)!)).toMatchObject({
      phase: "settled",
      userId: null,
      ended: "deactivated",
    });
    expect(accountEndedElsewhere()).toBe("deactivated");
  });

  it("a refused deactivation leaves this tab signed in", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/me/deactivate": () =>
        json(409, {
          error: "owns_servers",
          message: "Transfer or delete your servers first.",
          servers: [],
        }),
    });
    await login("ada@example.com", "password123");

    await expect(
      endAccount({ end: "deactivated" }, { password: "password123" }),
    ).rejects.toMatchObject({ code: "owns_servers" });
    expect(useSession.getState().status).toBe("authenticated");
    expect(accountEndedHere()).toBeNull();
  });

  it("another tab's account deletion is told apart from an expired session", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "GET /api/servers": () =>
        json(401, { error: "unauthenticated", message: "Sign in." }),
    });
    await login("ada@example.com", "password123");
    expect(accountEndedElsewhere()).toBeNull();

    storage.set(
      FENCE,
      JSON.stringify({
        generation: "g-deleted",
        phase: "settled",
        userId: null,
        ended: "deleted",
      }),
    );
    synchronizeSharedSession();
    expect(accountEndedElsewhere()).toBe("deleted");
    expect(accountEndedHere()).toBeNull();

    // This tab's own 401 settles the same sign-out and keeps the reason.
    await expect(api("/servers")).rejects.toMatchObject({
      code: "unauthenticated",
    });
    expect(accountEndedElsewhere()).toBe("deleted");

    // A plain logout elsewhere says nothing of a deletion.
    storage.set(
      FENCE,
      JSON.stringify({ generation: "g-out", phase: "settled", userId: null }),
    );
    expect(accountEndedElsewhere()).toBeNull();
  });

  it("a write's csrf re-bootstrap after another tab's password change keeps the mark", async () => {
    let posts = 0;
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "GET /api/auth/session": () => json(200, { user: ada, csrf_token: "c3" }),
      "POST /api/servers": () =>
        ++posts === 1
          ? json(403, { error: "csrf_invalid", message: "Bad token." })
          : json(200, {}),
    });
    await login("ada@example.com", "password123");
    const generation = scopeGeneration();
    const change = {
      generation: "g-change",
      phase: "settled",
      userId: ada.id,
      keepsAccount: true,
    };
    storage.set(FENCE, JSON.stringify(change));
    synchronizeSharedSession();

    // This tab's token was dropped; its first write re-bootstraps.
    await expect(
      api("/servers", { method: "POST", body: {} }),
    ).resolves.toEqual({});
    // Every other tab compares against this: no change for them either.
    expect(JSON.parse(storage.get(FENCE)!)).toEqual(change);
    expect(useSession.getState().status).toBe("authenticated");
    expect(scopeGeneration()).toBe(generation);
  });

  it("a refused change does not restore over another tab's newer sign-in", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "POST /api/auth/password": () => {
        // Without Web Locks another tab can sign in meanwhile.
        storage.set(
          FENCE,
          JSON.stringify({
            generation: "g-bob",
            phase: "settled",
            userId: "u2",
          }),
        );
        return json(422, {
          error: "validation_failed",
          message: "Some fields are invalid.",
          fields: { current_password: "wrong" },
        });
      },
    });
    await login("ada@example.com", "password123");

    await expect(
      changePassword("nope", "battery staple"),
    ).rejects.toMatchObject({ code: "validation_failed" });
    const fence = JSON.parse(storage.get(FENCE)!);
    expect(fence.userId).not.toBe(ada.id);
    expect(fence.phase).not.toBe("settled");
  });

  it("another tab's password change keeps this tab's account", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
    });
    await login("ada@example.com", "password123");
    const generation = scopeGeneration();
    const other = (state: object) => {
      storage.set(FENCE, JSON.stringify(state));
      synchronizeSharedSession();
    };

    const change = {
      generation: "g-change",
      userId: ada.id,
      keepsAccount: true,
    };
    other({ ...change, phase: "changing" });
    expect(useSession.getState().status).toBe("authenticated");
    other({ ...change, phase: "settled" });
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(scopeGeneration()).toBe(generation);

    // A fresh tab's bootstrap settles the same session again, unmarked.
    other({ generation: "g-change", phase: "settled", userId: ada.id });
    expect(useSession.getState().status).toBe("authenticated");
    expect(scopeGeneration()).toBe(generation);

    // A sign-in, even as the same user, still releases the account.
    other({ generation: "g-again", phase: "changing", userId: ada.id });
    expect(useSession.getState().status).toBe("unknown");
    expect(scopeGeneration()).not.toBe(generation);
  });
});

/** A window with an empty `localStorage`; the map is what that holds. */
function freshStorage(): Map<string, string> {
  const storage = new Map<string, string>();
  const local = {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => void storage.set(key, value),
    removeItem: (key: string) => void storage.delete(key),
  };
  vi.stubGlobal("localStorage", local);
  vi.stubGlobal(
    "window",
    Object.assign(new EventTarget(), { localStorage: local }),
  );
  return storage;
}

describe("several accounts on one browser (GEL-281)", () => {
  const FENCE = "gelabber:auth-generation";
  const bob: User = { ...ada, id: "u2", name: "Bob", username: "bob" };
  let storage: Map<string, string>;
  beforeEach(() => {
    resetSharedSessionForTests();
    resetSessionForTests();
    storage = freshStorage();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    resetSharedSessionForTests();
  });

  const fence = () => JSON.parse(storage.get(FENCE) ?? "null");

  it("switching loads the other account as a sign-in does, and Ada waits", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c1" }),
      "POST /api/auth/accounts/switch": () =>
        json(200, { user: bob, csrf_token: "c2", operator: false }),
    });
    const fetch = vi.mocked(globalThis.fetch);
    await login("ada@example.com", "password123");
    const generation = scopeGeneration();

    await expect(switchAccount("u2")).resolves.toEqual(bob);
    const sent: unknown = JSON.parse(
      String(fetch.mock.calls.at(-1)?.[1]?.body),
    );
    expect(sent).toEqual({ user_id: "u2" });
    expect(useSession.getState().user).toEqual(bob);
    expect(scopeGeneration()).toBeGreaterThan(generation);
    expect(getCsrfToken()).toBe("c2");
    expect(fence()).toMatchObject({ phase: "settled", userId: "u2" });
    expect(accountsHere()).toEqual(["u1"]);
  });

  it("adding an account signs the tab out and keeps Ada waiting", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c1" }),
      "POST /api/auth/accounts/add": () => json(200, { csrf_token: "c2" }),
    });
    await login("ada@example.com", "password123");

    await addAccount();
    expect(useSession.getState()).toEqual({
      status: "anonymous",
      user: null,
      operator: false,
    });
    expect(loggedOutOnPurpose()).toBe(true);
    expect(fence()).toMatchObject({ phase: "settled", userId: null });
    expect(accountsHere()).toEqual(["u1"]);
  });

  it("a sixth account is refused and the tab stays signed in", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c1" }),
      "POST /api/auth/accounts/add": () =>
        json(409, { error: "accounts_full", message: "full" }),
    });
    await login("ada@example.com", "password123");

    await expect(addAccount()).rejects.toMatchObject({ code: "accounts_full" });
    expect(useSession.getState().user).toEqual(ada);
  });

  it("a switch to an account no longer here keeps Ada and her caches", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c1" }),
      "POST /api/auth/accounts/switch": () =>
        json(404, { error: "not_found", message: "gone" }),
    });
    await login("ada@example.com", "password123");
    const generation = scopeGeneration();

    await expect(switchAccount("u2")).rejects.toMatchObject({
      code: "not_found",
    });
    synchronizeSharedSession();
    expect(useSession.getState().user).toEqual(ada);
    expect(scopeGeneration()).toBe(generation);
  });

  it("signing out of all accounts forgets every account here", async () => {
    const calls = fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c1" }),
      "POST /api/auth/accounts/logout": () => json(200, { csrf_token: "c2" }),
    });
    await login("ada@example.com", "password123");
    storage.set("gelabber:accounts-here", JSON.stringify(["u1", "u2"]));

    await logoutAll();
    expect(calls.at(-1)).toBe("POST /api/auth/accounts/logout");
    expect(useSession.getState().user).toBeNull();
    expect(accountsHere()).toEqual([]);
  });

  it("signing out keeps the other accounts here", async () => {
    fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c1" }),
      "POST /api/auth/logout": () => json(200, { csrf_token: "c2" }),
    });
    await login("ada@example.com", "password123");
    storage.set("gelabber:accounts-here", JSON.stringify(["u2", "u1"]));

    await logout();
    expect(accountsHere()).toEqual(["u2"]);
  });
});

describe("signing in by approval on another device (GEL-266)", () => {
  const FENCE = "gelabber:auth-generation";
  let storage: Map<string, string>;
  beforeEach(() => {
    resetSharedSessionForTests();
    resetSessionForTests();
    storage = freshStorage();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    resetSharedSessionForTests();
  });

  const anonymous = () => json(200, { user: null, csrf_token: "c0" });

  it("asks without a word to the other tabs while nobody approved", async () => {
    fakeApi({
      "GET /api/auth/session": anonymous,
      "POST /api/auth/device-sign-in/poll": () =>
        json(200, { result: "pending" }),
    });
    await ensureSession();
    const before = storage.get(FENCE);

    await expect(pollDeviceSignIn("s".repeat(64))).resolves.toBe("pending");
    // Every other tab reads this to see whether its account changed.
    expect(storage.get(FENCE)).toBe(before);
    expect(useSession.getState().status).toBe("anonymous");
  });

  it("signs this tab in once approved, as a password does", async () => {
    fakeApi({
      "GET /api/auth/session": anonymous,
      "POST /api/auth/device-sign-in/poll": () =>
        json(200, {
          result: "signed_in",
          user: ada,
          csrf_token: "c2",
          operator: false,
          server_version: "0.22.0",
        }),
    });
    const fetch = vi.mocked(globalThis.fetch);
    await ensureSession();

    await expect(pollDeviceSignIn("s".repeat(64))).resolves.toEqual(ada);
    expect(
      JSON.parse(String(fetch.mock.calls.at(-1)?.[1]?.body)) as unknown,
    ).toEqual({ secret: "s".repeat(64) });
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c2");
    expect(JSON.parse(storage.get(FENCE) ?? "null")).toMatchObject({
      phase: "settled",
      userId: ada.id,
    });
  });

  it("says a code that no longer works expired, and stays signed out", async () => {
    fakeApi({
      "GET /api/auth/session": anonymous,
      "POST /api/auth/device-sign-in/poll": () =>
        json(410, { error: "token_invalid", message: "gone" }),
    });
    await ensureSession();

    await expect(pollDeviceSignIn("s".repeat(64))).resolves.toBe("expired");
    expect(useSession.getState().status).toBe("anonymous");
  });
});

describe("profile write slot", () => {
  it("allows one profile write at a time, across form instances", () => {
    // Form A starts a write, unmounts; form B mounts and tries another.
    const releaseA = claimProfileWrite();
    expect(releaseA).not.toBeNull();
    expect(useProfileWrites.getState().pending).toBe(1);
    expect(claimProfileWrite()).toBeNull();

    releaseA?.();
    expect(useProfileWrites.getState().pending).toBe(0);
    const releaseB = claimProfileWrite();
    expect(releaseB).not.toBeNull();
    releaseB?.();
  });

  it("releases only once", () => {
    const release = claimProfileWrite();
    release?.();
    release?.();
    expect(useProfileWrites.getState().pending).toBe(0);
    const next = claimProfileWrite();
    expect(next).not.toBeNull();
    expect(claimProfileWrite()).toBeNull();
    next?.();
    expect(useProfileWrites.getState().pending).toBe(0);
  });
});

describe("sign-in through a provider", () => {
  /** A page that can be left; its storage holds nothing. */
  function stubPage(assign: (url: string) => void) {
    const listeners = new Set<(event: { persisted: boolean }) => void>();
    vi.stubGlobal("window", {
      location: { assign },
      localStorage: { getItem: () => null },
      addEventListener: (
        _: string,
        f: (event: { persisted: boolean }) => void,
      ) => listeners.add(f),
      removeEventListener: (
        _: string,
        f: (event: { persisted: boolean }) => void,
      ) => listeners.delete(f),
    });
    return {
      /** The browser brings the page back from its history. */
      back: () => listeners.forEach((f) => f({ persisted: true })),
    };
  }

  /** Whether `promise` has settled once pending work has run. */
  async function settled(promise: Promise<unknown>): Promise<boolean> {
    let done = false;
    void promise.then(
      () => (done = true),
      () => (done = true),
    );
    for (let i = 0; i < 20; i += 1) await Promise.resolve();
    return done;
  }

  beforeEach(() => resetSessionForTests());
  afterEach(() => vi.unstubAllGlobals());

  it("startOidc asks for the provider's address and goes there", async () => {
    const assign = vi.fn();
    stubPage(assign);
    const bodies: unknown[] = [];
    const calls: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
        calls.push(`${init?.method} ${String(input)}`);
        bodies.push(JSON.parse(String(init?.body)));
        return Promise.resolve(
          json(200, { url: "https://accounts.example.test/auth?state=s" }),
        );
      }),
    );

    vi.useFakeTimers();
    try {
      const first = startOidc("google", {
        purpose: "sign_in",
        redirect: "/invite/abc123",
        invitation: "k7m2p9qrs4tx",
      });
      await vi.advanceTimersByTimeAsync(OIDC_LEAVING_MS);
      await first;
      const second = startOidc("google", {
        purpose: "link",
        currentPassword: "pw",
      });
      await vi.advanceTimersByTimeAsync(OIDC_LEAVING_MS);
      await second;
    } finally {
      vi.useRealTimers();
    }

    expect(calls).toEqual([
      "POST /api/auth/oidc/google/start",
      "POST /api/auth/oidc/google/start",
    ]);
    expect(bodies).toEqual([
      {
        purpose: "sign_in",
        redirect: "/invite/abc123",
        invitation: "k7m2p9qrs4tx",
      },
      { purpose: "link", current_password: "pw" },
    ]);
    expect(assign).toHaveBeenCalledTimes(2);
    expect(assign).toHaveBeenCalledWith(
      "https://accounts.example.test/auth?state=s",
    );
  });

  it("startOidc stays busy while the page leaves", async () => {
    const assign = vi.fn();
    const page = stubPage(assign);
    fakeApi({
      "POST /api/auth/oidc/google/start": () =>
        json(200, { url: "https://accounts.example.test/auth?state=s" }),
    });
    vi.useFakeTimers();
    try {
      const leaving = startOidc("google", { purpose: "sign_in" });
      expect(await settled(leaving)).toBe(false);
      expect(assign).toHaveBeenCalledTimes(1);
      await vi.advanceTimersByTimeAsync(OIDC_LEAVING_MS - 1);
      expect(await settled(leaving)).toBe(false);
      // Back from the provider through the history: usable again at once.
      page.back();
      expect(await settled(leaving)).toBe(true);

      const stuck = startOidc("google", { purpose: "sign_in" });
      expect(await settled(stuck)).toBe(false);
      await vi.advanceTimersByTimeAsync(OIDC_LEAVING_MS);
      expect(await settled(stuck)).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it("startOidc stays on the page when the API refuses", async () => {
    const assign = vi.fn();
    stubPage(assign);
    fakeApi({
      "POST /api/auth/oidc/google/start": () =>
        json(409, { error: "oidc_wrong_origin", message: "wrong origin" }),
    });
    await expect(
      startOidc("google", { purpose: "sign_in" }),
    ).rejects.toMatchObject({ code: "oidc_wrong_origin", status: 409 });
    expect(assign).not.toHaveBeenCalled();
  });

  it("oidcPending peeks at the name step", async () => {
    const pending = {
      provider: { id: "google", name: "Google" },
      email: "lena@example.test",
      name: null,
    };
    const calls = fakeApi({
      "POST /api/auth/oidc/pending": () => json(200, pending),
    });
    await expect(oidcPending("ab".repeat(32))).resolves.toEqual(pending);
    expect(calls).toEqual(["POST /api/auth/oidc/pending"]);
    expect(useSession.getState().status).toBe("unknown");
  });

  it("completeOidc signs in like login and keeps the redirect", async () => {
    let body: unknown;
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
        expect(`${init?.method} ${String(input)}`).toBe(
          "POST /api/auth/oidc/complete",
        );
        body = JSON.parse(String(init?.body));
        return Promise.resolve(
          json(201, {
            user: ada,
            csrf_token: "c9",
            redirect: "/invite/abc123",
          }),
        );
      }),
    );

    const answer = await completeOidc("ab".repeat(32), "Ada", "ada", {
      accept_terms: true,
      age_confirmed: false,
    });

    expect(answer.redirect).toBe("/invite/abc123");
    expect(body).toEqual({
      token: "ab".repeat(32),
      name: "Ada",
      username: "ada",
      locale: "de",
      accept_terms: true,
      age_confirmed: false,
    });
    expect(useSession.getState()).toEqual({
      status: "authenticated",
      user: ada,
      operator: false,
    });
    expect(getCsrfToken()).toBe("c9");
  });

  it("lists, disconnects and sets a first password", async () => {
    const methods = {
      password: true,
      providers: [
        {
          id: "google",
          name: "Google",
          configured: true,
          connected: null,
        },
      ],
    };
    const calls = fakeApi({
      "POST /api/auth/login": () => json(200, { user: ada, csrf_token: "c2" }),
      "GET /api/auth/methods": () => json(200, methods),
      "DELETE /api/auth/oidc/google": () => json(200, methods),
      "POST /api/auth/password": () =>
        json(200, { user: ada, csrf_token: "c7" }),
    });
    await login("ada@example.com", "password123");
    await expect(signInMethods()).resolves.toEqual(methods);
    await expect(disconnectProvider("google")).resolves.toEqual(methods);
    await expect(setPassword("battery staple")).resolves.toEqual(ada);
    expect(calls).toEqual([
      "POST /api/auth/login",
      "GET /api/auth/methods",
      "DELETE /api/auth/oidc/google",
      "POST /api/auth/password",
    ]);
    expect(getCsrfToken()).toBe("c7");
  });
});
