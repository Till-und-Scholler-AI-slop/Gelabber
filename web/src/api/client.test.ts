import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  ApiError,
  REQUEST_TIMEOUT_MS,
  api,
  getCsrfToken,
  serverNow,
  setCsrfToken,
  timeoutSignal,
} from "./client.ts";
import { useServerVersion } from "../serverVersion.ts";

type Call = { url: string; init: RequestInit };

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function install(handler: (call: Call, index: number) => Response) {
  const calls: Call[] = [];
  const fetchMock = vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
    const call = { url: String(input), init: init ?? {} };
    calls.push(call);
    return Promise.resolve(handler(call, calls.length - 1));
  });
  vi.stubGlobal("fetch", fetchMock);
  return calls;
}

function header(call: Call, name: string): string | null {
  return new Headers(call.init.headers).get(name);
}

describe("api client", () => {
  beforeEach(() => setCsrfToken(null));
  afterEach(() => vi.unstubAllGlobals());

  it("tracks the server clock from response Date headers", async () => {
    const server = Date.parse("2026-10-06T12:00:00Z");
    install(
      () =>
        new Response("{}", {
          headers: { Date: new Date(server).toUTCString() },
        }),
    );
    vi.useFakeTimers({ now: server + 120_000, toFake: ["Date"] });
    try {
      await api("/auth/session");
      expect(serverNow()).toBe(server);
      vi.setSystemTime(server + 125_000);
      expect(serverNow()).toBe(server + 5_000);
    } finally {
      vi.useRealTimers();
    }
  });

  it("sends JSON with same-origin credentials under the /api base", async () => {
    const calls = install(() => jsonResponse(200, { ok: true }));

    await expect(api("/auth/session")).resolves.toEqual({ ok: true });

    expect(calls[0]?.url).toBe("/api/auth/session");
    expect(calls[0]?.init.method).toBe("GET");
    expect(calls[0]?.init.credentials).toBe("same-origin");
    expect(header(calls[0]!, "Accept")).toBe("application/json");
  });

  // GEL-283: every session answer names the server's version.
  it("takes the server's version from a session answer", async () => {
    useServerVersion.setState({ server: null });
    install(() =>
      jsonResponse(200, {
        user: null,
        csrf_token: "tok-1",
        server_version: "0.15.0",
      }),
    );
    await api("/auth/session");
    expect(useServerVersion.getState().server).toBe("0.15.0");
    useServerVersion.setState({ server: null });
  });

  it("remembers the csrf token from any body and sends it on mutations only", async () => {
    const calls = install(() =>
      jsonResponse(200, { user: null, csrf_token: "tok-1" }),
    );

    await api("/auth/session");
    expect(getCsrfToken()).toBe("tok-1");
    expect(header(calls[0]!, "X-CSRF-Token")).toBeNull();

    await api("/auth/login", { method: "POST", body: { email: "a@b.co" } });
    expect(header(calls[1]!, "X-CSRF-Token")).toBe("tok-1");
    expect(header(calls[1]!, "Content-Type")).toBe("application/json");
    expect(calls[1]?.init.body).toBe(JSON.stringify({ email: "a@b.co" }));
  });

  it("sends a Blob body raw with its own type", async () => {
    setCsrfToken("tok-1");
    const calls = install(() => jsonResponse(200, { id: "u" }));
    const image = new Blob(["RIFF....WEBP"], { type: "image/webp" });

    await api("/me/avatar", { method: "PUT", body: image });

    expect(calls[0]?.init.body).toBe(image);
    expect(header(calls[0]!, "Content-Type")).toBe("image/webp");
    expect(header(calls[0]!, "X-CSRF-Token")).toBe("tok-1");
  });

  it("surfaces the error envelope as ApiError with fields", async () => {
    install(() =>
      jsonResponse(422, {
        error: "validation_failed",
        message: "Some fields are invalid.",
        fields: { email: "invalid", password: "too_short" },
      }),
    );

    const error = await api("/auth/register", {
      method: "POST",
      body: {},
    }).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    const apiError = error as ApiError;
    expect(apiError.code).toBe("validation_failed");
    expect(apiError.status).toBe(422);
    expect(apiError.fields).toEqual({
      email: "invalid",
      password: "too_short",
    });
  });

  // The bodies as backend/api/src/error.rs sends them for the directory.
  it.each([
    {
      path: "join",
      body: {
        error: "join_request_required",
        message: "This server takes requests to join.",
      },
      retryAfter: null,
    },
    {
      path: "request",
      body: {
        error: "join_request_declined",
        message:
          "Your request to join was not accepted. You can ask again later.",
        retry_after: 259_200,
      },
      retryAfter: 259_200,
    },
    {
      path: "request",
      body: {
        error: "join_requests_full",
        message: "Too many open requests to join. Try again later.",
      },
      retryAfter: null,
    },
    {
      path: "request",
      body: {
        error: "already_member",
        message: "You are already a member of this server.",
      },
      retryAfter: null,
    },
  ])(
    "passes the directory's $body.error through with its retry_after",
    async ({ path, body, retryAfter }) => {
      install(() => jsonResponse(409, body));
      const error = (await api(`/directory/listings/s1/${path}`, {
        method: "POST",
        body: {},
      }).catch((e: unknown) => e)) as ApiError;
      expect(error).toBeInstanceOf(ApiError);
      expect(error.code).toBe(body.error);
      expect(error.status).toBe(409);
      expect(error.retryAfter).toBe(retryAfter);
    },
  );

  it("passes a join refused for a blocked name through (GEL-154)", async () => {
    install(() =>
      jsonResponse(403, {
        error: "name_blocked",
        message: "Your name is not allowed on this server.",
      }),
    );
    const error = (await api("/invites/k7xm2pqrstuv", {
      method: "POST",
    }).catch((e: unknown) => e)) as ApiError;
    expect(error.code).toBe("name_blocked");
    expect(error.status).toBe(403);
  });

  it("maps unknown codes and empty bodies to internal", async () => {
    install(() => new Response("", { status: 502 }));
    const error = (await api("/me").catch((e: unknown) => e)) as ApiError;
    expect(error.code).toBe("internal");
    expect(error.status).toBe(502);
  });

  it("re-bootstraps once on csrf_invalid and retries the mutation", async () => {
    setCsrfToken("stale");
    const calls = install((call, index) => {
      if (index === 0) {
        return jsonResponse(403, { error: "csrf_invalid", message: "nope" });
      }
      if (call.url.endsWith("/auth/session")) {
        return jsonResponse(200, { user: null, csrf_token: "fresh" });
      }
      return jsonResponse(200, {
        user: {
          id: "u1",
          email: "u1@example.test",
          name: "U1",
          username: "u1",
          username_chosen: true,
          avatar_url: null,
          created_at: "2026-01-01T00:00:00Z",
          locale: "de",
        },
        csrf_token: "rotated",
      });
    });

    const result = await api<{ csrf_token: string }>("/auth/login", {
      method: "POST",
      body: {},
    });

    expect(calls.map((c) => c.url)).toEqual([
      "/api/auth/login",
      "/api/auth/session",
      "/api/auth/login",
    ]);
    expect(header(calls[0]!, "X-CSRF-Token")).toBe("stale");
    expect(header(calls[2]!, "X-CSRF-Token")).toBe("fresh");
    expect(result.csrf_token).toBe("rotated");
    expect(getCsrfToken()).toBe("rotated");
  });

  it("gives up after the single retry", async () => {
    setCsrfToken("stale");
    const calls = install((call) =>
      call.url.endsWith("/auth/session")
        ? jsonResponse(200, { user: null, csrf_token: "fresh" })
        : jsonResponse(403, { error: "csrf_invalid", message: "nope" }),
    );

    const error = (await api("/me", { method: "PATCH", body: {} }).catch(
      (e: unknown) => e,
    )) as ApiError;
    expect(error.code).toBe("csrf_invalid");
    expect(calls).toHaveLength(3);
  });

  it("does not retry a 403 that is not about csrf", async () => {
    const calls = install(() =>
      jsonResponse(403, { error: "forbidden_other", message: "no" }),
    );
    await expect(
      api("/me", { method: "PATCH", body: {} }),
    ).rejects.toBeInstanceOf(ApiError);
    expect(calls).toHaveLength(1);
  });

  it.each([
    [503, { error: "internal", csrf_token: "untrusted" }],
    [200, {}],
    [200, { user: null }],
    [200, { user: { id: "" }, csrf_token: "untrusted" }],
    [200, { user: { id: "u1" }, csrf_token: "untrusted" }],
    [200, { user: null, csrf_token: "" }],
  ])(
    "does not retry after an unsuccessful or malformed bootstrap (%s, %j)",
    async (status, payload) => {
      setCsrfToken("original");
      const calls = install((call) =>
        call.url.endsWith("/auth/session")
          ? jsonResponse(status as number, payload)
          : jsonResponse(403, { error: "csrf_invalid" }),
      );
      await expect(
        api("/me", { method: "PATCH", body: {} }),
      ).rejects.toMatchObject({
        code: "csrf_invalid",
      });
      expect(calls).toHaveLength(2);
      expect(getCsrfToken()).toBe("original");
    },
  );

  // GEL-311: without the header the server leaves groups out of every
  // answer, so a v0.27 client never sees one.
  it("says on every request, reads and writes, that it knows groups", async () => {
    const calls = install(() => jsonResponse(200, {}));
    await api("/dms");
    await api("/dms/groups", { method: "POST", body: { user_ids: [] } });
    expect(calls.map((call) => header(call, "X-Gelabber-Knows"))).toEqual([
      "groups",
      "groups",
    ]);
  });

  it("keeps a refused group member's sentence as the server says it (GEL-311)", async () => {
    install(() =>
      jsonResponse(403, {
        error: "group_member_refused",
        message: "Anna kann nicht hinzugefügt werden.",
      }),
    );
    await expect(api("/dms/groups", { method: "POST" })).rejects.toMatchObject({
      code: "group_member_refused",
      message: "Anna kann nicht hinzugefügt werden.",
    });
  });

  it("keeps peer_deleted, so a DM to a deleted account says why (GEL-291)", async () => {
    install(() =>
      jsonResponse(409, {
        error: "peer_deleted",
        message: "This account was deleted.",
      }),
    );
    await expect(api("/dms/d1")).rejects.toMatchObject({
      code: "peer_deleted",
      status: 409,
    });
  });

  it("turns a fetch failure into a network ApiError", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(() => Promise.reject(new TypeError("Failed to fetch"))),
    );
    const error = (await api("/me").catch((e: unknown) => e)) as ApiError;
    expect(error).toBeInstanceOf(ApiError);
    expect(error.code).toBe("network");
  });

  it("surfaces a 429 rate_limited envelope without hanging", async () => {
    install(() =>
      jsonResponse(429, {
        error: "rate_limited",
        message: "Too many requests. Try again in a moment.",
        retry_after: 8,
      }),
    );
    const error = (await api("/auth/login", {
      method: "POST",
      body: {},
    }).catch((e: unknown) => e)) as ApiError;
    expect(error.code).toBe("rate_limited");
    expect(error.status).toBe(429);
    expect(error.retryAfter).toBe(8);
  });

  it("combines the caller's signal and the timeout without AbortSignal.any", async () => {
    // Safari before 17.4, Firefox before 124, Chrome before 116.
    const any = Object.getOwnPropertyDescriptor(AbortSignal, "any");
    Object.defineProperty(AbortSignal, "any", {
      value: undefined,
      configurable: true,
    });
    try {
      const calls = install(() => jsonResponse(200, { ok: true }));
      const controller = new AbortController();
      await expect(api("/me", { signal: controller.signal })).resolves.toEqual({
        ok: true,
      });
      const sent = calls[0]?.init.signal;
      expect(sent?.aborted).toBe(false);
      controller.abort();
      expect(sent?.aborted).toBe(true);

      const late = timeoutSignal(5, new AbortController().signal);
      await new Promise((done) => setTimeout(done, 20));
      expect(late.aborted).toBe(true);
      expect((late.reason as DOMException).name).toBe("TimeoutError");
    } finally {
      if (any) Object.defineProperty(AbortSignal, "any", any);
    }
  });

  it("takes timeoutMs instead of the default timeout", async () => {
    install(() => jsonResponse(200, { ok: true }));
    const timeout = vi.spyOn(AbortSignal, "timeout");
    try {
      await api("/me");
      expect(timeout).toHaveBeenLastCalledWith(REQUEST_TIMEOUT_MS);
      await api("/feedback/images", {
        method: "POST",
        body: new Blob(["x"], { type: "image/png" }),
        timeoutMs: 180_000,
      });
      expect(timeout).toHaveBeenLastCalledWith(180_000);
    } finally {
      timeout.mockRestore();
    }
  });

  it("turns a timeout into a timeout ApiError", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(() =>
        Promise.reject(
          new DOMException("The operation timed out.", "TimeoutError"),
        ),
      ),
    );
    const error = (await api("/me").catch((e: unknown) => e)) as ApiError;
    expect(error.code).toBe("timeout");
  });
});
