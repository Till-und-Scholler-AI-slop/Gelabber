import { isNotFound, isRedirect } from "@tanstack/react-router";
import { renderToStaticMarkup } from "react-dom/server";
import { createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { scopeGeneration } from "./auth/scope.ts";
import { useSession } from "./auth/session.ts";
import { directoryKeys } from "./discover/queries.ts";
import { validateDiscoverSearch } from "./discover/search.ts";
import { feedbackKeys } from "./feedback/queries.ts";
import { clearMessageJump, peekMessageJump } from "./messages/messageJump.ts";
import { OPERATOR_PAGES } from "./operator/areas.ts";
import { SETTINGS_AREAS } from "./pages/settingsAreas.ts";
import { settingsOrigin } from "./pages/settingsClose.ts";
import { router, signedInTarget, validateAuthSearch } from "./routes.tsx";
import { useRecentPlaces } from "./servers/recentPlaces.ts";
import { queryClient, setQueryScope } from "./queryClient.ts";

/** What a route's guard gets of the address: its query and hash. */
type At = { search?: Record<string, unknown>; hash?: string };

/** Runs a route's guard and returns what it threw, if anything. */
function guard(
  routeId: string,
  params: Record<string, string> = {},
  { search = {}, hash = "" }: At = {},
) {
  const beforeLoad = (
    router.routesById as Record<
      string,
      { options: { beforeLoad?: (context: unknown) => unknown } }
    >
  )[routeId].options.beforeLoad;
  try {
    beforeLoad?.({ params, search, location: { search, hash } });
  } catch (thrown) {
    return thrown;
  }
  return undefined;
}

/** The address a guard's redirect leads to, query and hash included. */
function redirectedTo(thrown: unknown): string {
  expect(isRedirect(thrown)).toBe(true);
  const { options } = thrown as {
    options: Parameters<typeof router.buildLocation>[0] & { replace?: boolean };
  };
  // Forwarding replaces the old address, so Back skips it.
  expect(options.replace).toBe(true);
  return router.buildLocation(options).href;
}

describe("router", () => {
  it("shows the first page as soon as the bootstrap request is done", () => {
    // Pending UI shows at once and is not held: TanStack's default minimum
    // of 500 ms left every cold start blank (#227). It carries on the
    // static splash instead of leaving the page empty.
    expect(router.options.defaultPendingMs).toBe(0);
    expect(router.options.defaultPendingMinMs).toBe(0);
    const pending = router.options.defaultPendingComponent;
    expect(pending).toBeDefined();
    const html = renderToStaticMarkup(createElement(pending!));
    expect(html).toContain("<strong>Gelabber</strong>");
    expect(html).toContain('<span role="status">Verbinde…</span>');
  });

  it("shows a German error with a reload when a page throws", () => {
    // TanStack's own fallback is an English "Something went wrong!".
    const failed = router.options.defaultErrorComponent;
    expect(failed).toBeDefined();
    const html = renderToStaticMarkup(
      createElement(failed!, { error: new Error("kaputt"), reset: () => {} }),
    );
    expect(html).toContain("Etwas ist schiefgelaufen");
    expect(html).toContain("Seite neu laden");
    expect(html).not.toContain("kaputt");
  });

  it("opens an invite without a session (GEL-123)", async () => {
    useSession.setState({ status: "anonymous", user: null });
    const guard = router.routesById["/auth/invite/$code"].options.beforeLoad;
    await expect(
      guard?.({ location: { href: "/invite/x" } } as never),
    ).resolves.toBeUndefined();
  });

  it("leads a template link through the sign-in and back (GEL-142)", async () => {
    useSession.setState({ status: "anonymous", user: null });
    const guard = router.routesById["/auth/template/$code"].options.beforeLoad;
    await expect(
      guard?.({ location: { href: "/template/k7xm2pqrstuv" } } as never),
    ).rejects.toMatchObject({
      options: { to: "/login", search: { redirect: "/template/k7xm2pqrstuv" } },
    });
  });

  it("lets a signed-in user ask for a new password", async () => {
    // Expired reset links and the verify page link here signed in too.
    useSession.setState({
      status: "authenticated",
      user: { id: "u1", name: "Ada", email: "ada@example.org" } as never,
    });
    try {
      await expect(
        router.routesById["/auth/forgot-password"].options.beforeLoad?.({
          search: {},
        } as never),
      ).resolves.toBeUndefined();
    } finally {
      useSession.setState({ status: "anonymous", user: null });
    }
  });

  it("hands a failed confirmation sign-in back to Sicherheit with its error", async () => {
    useSession.setState({
      status: "authenticated",
      user: { id: "u1", name: "Ada", email: "ada@example.org" } as never,
    });
    const login = router.routesById["/auth/login"].options.beforeLoad;
    const target = async (search: Record<string, unknown>) => {
      try {
        await login?.({ search: validateAuthSearch(search) } as never);
      } catch (thrown) {
        return (thrown as { options: { href?: string } }).options.href;
      }
      return undefined;
    };
    try {
      expect(
        await target({
          oidc_error: "cancelled",
          redirect: "/settings/security",
        }),
      ).toBe("/settings/security?oidc_error=cancelled");
      expect(await target({ redirect: "/settings/security" })).toBe(
        "/settings/security",
      );
      // Elsewhere a signed-in visitor still just goes on.
      expect(
        await target({ oidc_error: "cancelled", redirect: "/invite/x" }),
      ).toBe("/invite/x");
      expect(await target({ oidc_error: "expired" })).toBe("/");
    } finally {
      useSession.setState({ status: "anonymous", user: null });
    }
  });

  it("keeps only known auth search values", () => {
    expect(
      validateAuthSearch({
        redirect: "/invite/x",
        reason: "expired",
        email: "ada@example.org",
      }),
    ).toEqual({
      redirect: "/invite/x",
      reason: "expired",
      email: "ada@example.org",
    });
    for (const reason of [
      "signed_out",
      "password_changed",
      "disabled",
      "deleted",
    ]) {
      expect(validateAuthSearch({ reason })).toEqual({ reason });
    }
    expect(
      validateAuthSearch({
        redirect: "//evil.example",
        reason: "hacked",
        email: 42,
      }),
    ).toEqual({});
    expect(validateAuthSearch({ email: "x".repeat(255) })).toEqual({});
  });

  it("keeps the notice after an account deletion", () => {
    expect(validateAuthSearch({ reason: "deleted" })).toEqual({
      reason: "deleted",
    });
  });

  it("keeps the date a scheduled deletion is carried out, and only a date (GEL-291)", () => {
    expect(
      validateAuthSearch({ reason: "deleted", until: "2027-01-01T12:00:00Z" }),
    ).toEqual({ reason: "deleted", until: "2027-01-01T12:00:00Z" });
    expect(validateAuthSearch({ until: "bald" })).toEqual({});
    expect(validateAuthSearch({ until: 1_798_800_000_000 })).toEqual({});
  });

  it("keeps an invitation code and a sign-in's admission refusal", () => {
    expect(
      validateAuthSearch({
        invitation: "k7m2p9qrs4tx",
        oidc_error: "invitation_invalid",
      }),
    ).toEqual({ invitation: "k7m2p9qrs4tx", oidc_error: "invitation_invalid" });
    expect(validateAuthSearch({ oidc_error: "invitation_required" })).toEqual({
      oidc_error: "invitation_required",
    });
    // The router parses an all-digit code as a number.
    expect(validateAuthSearch({ invitation: 234567892345 })).toEqual({
      invitation: "234567892345",
    });
    expect(
      validateAuthSearch({
        invitation: "<script>",
        oidc_error: "registration_closed",
      }),
    ).toEqual({});
    expect(validateAuthSearch({ invitation: "a".repeat(65) })).toEqual({});
    expect(validateAuthSearch({ invitation: "" })).toEqual({});
  });

  it("keeps every known oidc_error and drops the rest", () => {
    for (const code of [
      "cancelled",
      "expired",
      "failed",
      "email_unverified",
      "account_unverified",
      "identity_taken",
      "insecure_transport",
      "session_changed",
      "account_disabled",
    ])
      expect(validateAuthSearch({ oidc_error: code })).toEqual({
        oidc_error: code,
      });
    for (const code of ["registration_closed", "oidc_unavailable", "", 1])
      expect(validateAuthSearch({ oidc_error: code })).toEqual({});
  });

  it("draws the front door without the app header", () => {
    for (const id of [
      "/auth/login",
      "/auth/register",
      "/auth/forgot-password",
      "/auth/reset-password",
      "/auth/verify-email",
      "/auth/confirm-email",
      "/auth/invite/$code",
      "/auth/template/$code",
      "/auth/sign-in/name",
      "/auth/sign-in/code",
      "/auth/passkey-sign-in",
    ] as const) {
      expect(router.routesById[id].parentRoute.options.staticData).toEqual({
        bare: true,
      });
    }
  });
});

describe("where a signed-in visitor of the login page goes", () => {
  it("takes a failed provider sign-in on to Sicherheit, with its error", () => {
    expect(signedInTarget({})).toBe("/");
    expect(signedInTarget({ redirect: "/d" })).toBe("/d");
    expect(
      signedInTarget({ redirect: "/settings/security", oidc_error: "failed" }),
    ).toBe("/settings/security?oidc_error=failed");
    expect(
      signedInTarget({
        redirect: "/settings/security?delete=1",
        oidc_error: "failed",
      }),
    ).toBe("/settings/security?delete=1&oidc_error=failed");
    expect(signedInTarget({ redirect: "/d", oidc_error: "failed" })).toBe("/d");
  });
});

describe("settings routes", () => {
  it("gives every settings area its own address inside the workspace", () => {
    for (const { id } of SETTINGS_AREAS) {
      const matches = router.matchRoutes(`/settings/${id}`, {});
      expect(matches.map((match) => match.routeId)).toEqual([
        "__root__",
        "/workspace",
        "/workspace/settings/$area",
      ]);
      expect(matches.at(-1)?.params).toMatchObject({ area: id });
      expect(guard("/workspace/settings/$area", { area: id })).toBeUndefined();
    }
  });

  it("knows no other areas", () => {
    expect(
      isNotFound(guard("/workspace/settings/$area", { area: "unbekannt" })),
    ).toBe(true);
  });

  it("has English addresses", () => {
    expect(SETTINGS_AREAS.map(({ id }) => id)).toEqual([
      "profile",
      "security",
      "feedback",
      "blocked",
      "appearance",
      "chat",
      "themes",
      "audio",
      "video",
      "shortcuts",
      "notifications",
      "privacy",
      "advanced",
      "app",
      "about",
    ]);
  });

  it("opens a scanned device code in Sicherheit, the code kept in the fragment (GEL-266)", () => {
    expect(
      redirectedTo(guard("/approve-device", {}, { hash: "abcd-2345" })),
    ).toBe("/settings/security#device=ABCD2345");
    // Anything else still opens Sicherheit, with nothing to approve.
    expect(
      redirectedTo(guard("/approve-device", {}, { hash: "<script>" })),
    ).toBe("/settings/security");
  });

  it("asks for a sign-in at /share and comes back to it (GEL-348)", async () => {
    useSession.setState({ status: "anonymous", user: null });
    const share = router.routesById["/workspace/share"];
    const beforeLoad = share.parentRoute.options.beforeLoad as (
      at: unknown,
    ) => Promise<void>;
    await expect(
      beforeLoad({ location: { href: "/share?failed=true" } }),
    ).rejects.toMatchObject({
      options: { to: "/login", search: { redirect: "/share?failed=true" } },
    });
  });

  it("sends a signed-out visitor of an approval to the sign-in and back (GEL-266)", async () => {
    useSession.setState({ status: "anonymous", user: null });
    const workspace = router.routesById["/workspace"].options.beforeLoad;
    let thrown: unknown;
    try {
      await workspace?.({
        location: { href: "/settings/security#device=ABCD2345" },
      } as never);
    } catch (error) {
      thrown = error;
    }
    expect((thrown as { options: unknown }).options).toMatchObject({
      to: "/login",
      search: { redirect: "/settings/security#device=ABCD2345" },
    });
  });

  it("sends old profile links to the profile area", () => {
    expect(redirectedTo(guard("/profile"))).toBe("/settings/profile");
  });

  it("forwards every old area address, with what the link carries", () => {
    // Mails already sent link to the German addresses, so they stay.
    for (const [old, now] of [
      ["profil", "profile"],
      ["profilkarte", "profile"],
      ["konto", "security"],
      ["blockiert", "blocked"],
      ["darstellung", "appearance"],
      ["benachrichtigungen", "notifications"],
    ]) {
      expect(
        redirectedTo(guard("/workspace/settings/$area", { area: old })),
      ).toBe(`/settings/${now}`);
    }
    // After linking a provider, and a failed one.
    expect(
      redirectedTo(
        guard(
          "/workspace/settings/$area",
          { area: "konto" },
          { search: { connected: "google" } },
        ),
      ),
    ).toBe("/settings/security?connected=google");
    expect(
      redirectedTo(
        guard(
          "/workspace/settings/$area",
          { area: "konto" },
          { search: { oidc_error: "cancelled" }, hash: "devices" },
        ),
      ),
    ).toBe("/settings/security?oidc_error=cancelled#devices");
    // Names an object's own keys do not count as old areas.
    expect(
      isNotFound(guard("/workspace/settings/$area", { area: "constructor" })),
    ).toBe(true);
  });

  it("opens Darstellung where the sidebar already lists the areas", () => {
    // No window in this test, so it counts as a wide screen.
    expect(redirectedTo(guard("/workspace/settings"))).toBe(
      "/settings/appearance",
    );
  });
});

describe("settings origin", () => {
  it("records where settings were opened from", () => {
    for (const path of ["/d/abc", "/settings/audio"])
      router.emit({
        type: "onResolved",
        fromLocation: undefined,
        toLocation: { pathname: path, href: path },
        pathChanged: true,
        hrefChanged: true,
        hashChanged: false,
      } as never);
    expect(settingsOrigin()).toBe("/d/abc");
  });
});

describe("recent places", () => {
  it("records the conversations opened, not overviews or settings (GEL-196)", () => {
    const [first, second] = [
      "00000000-0000-4000-8000-0000000000c1",
      "00000000-0000-4000-8000-0000000000d1",
    ];
    useSession.setState({
      status: "authenticated",
      user: { id: "u1", name: "Ada", email: "ada@example.org" } as never,
    });
    try {
      for (const path of [
        `/s/s1/c/${first}`,
        `/d/${second}`,
        "/s/s1",
        "/settings/audio",
      ])
        router.emit({
          type: "onResolved",
          fromLocation: undefined,
          toLocation: { pathname: path, href: path },
          pathChanged: true,
          hrefChanged: true,
          hashChanged: false,
        } as never);
    } finally {
      useSession.setState({ status: "anonymous", user: null });
    }
    expect(useRecentPlaces.getState().byUser).toEqual({ u1: [second, first] });
  });
});

describe("operator routes", () => {
  type OperatorRoute =
    | "/workspace/operator"
    | "/workspace/operator/$page"
    | "/workspace/betrieb"
    | "/workspace/betrieb/$page";

  /** Runs an async guard and returns what it threw, if anything. */
  async function guardAsync(
    routeId: OperatorRoute,
    params: Record<string, string> = {},
    { search = {}, hash = "" }: At = {},
  ) {
    try {
      await router.routesById[routeId].options.beforeLoad?.({
        params,
        search,
        location: { search, hash },
      } as never);
    } catch (thrown) {
      return thrown;
    }
    return undefined;
  }

  const signIn = (operator: boolean) =>
    useSession.setState({
      status: "authenticated",
      user: { id: "u1", name: "Lena", email: "lena@example.test" } as never,
      operator,
    });
  afterEach(() =>
    useSession.setState({ status: "anonymous", user: null, operator: false }),
  );

  /** The German page slugs of `/betrieb/<page>` and where they went. */
  const OLD_PAGES = [
    ["einladungen", "invites"],
    ["konten", "accounts"],
    ["server", "servers"],
    ["meldungen", "reports"],
    ["feedback", "feedback"],
    ["auslastung", "usage"],
  ] as const;

  it("gives every page of Betrieb its own address inside the workspace", async () => {
    signIn(true);
    // Hinweis (GEL-308) came after the move and has no old address.
    expect(OPERATOR_PAGES).toEqual([
      ...OLD_PAGES.map(([, now]) => now),
      "notice",
    ]);
    for (const page of OPERATOR_PAGES) {
      const matches = router.matchRoutes(`/operator/${page}`, {});
      expect(matches.map((match) => match.routeId)).toEqual([
        "__root__",
        "/workspace",
        "/workspace/operator/$page",
      ]);
      expect(
        await guardAsync("/workspace/operator/$page", { page }),
      ).toBeUndefined();
    }
  });

  it("opens Server for /operator", async () => {
    signIn(true);
    expect(redirectedTo(await guardAsync("/workspace/operator"))).toBe(
      "/operator/servers",
    );
  });

  it("forwards every old address, with its search and mail entry", async () => {
    signIn(true);
    expect(redirectedTo(await guardAsync("/workspace/betrieb"))).toBe(
      "/operator",
    );
    for (const [old, now] of OLD_PAGES) {
      expect(router.matchRoutes(`/betrieb/${old}`, {}).at(-1)?.routeId).toBe(
        "/workspace/betrieb/$page",
      );
      expect(
        redirectedTo(
          await guardAsync("/workspace/betrieb/$page", { page: old }),
        ),
      ).toBe(`/operator/${now}`);
    }
    // "Zum Server" from Meldungen, and the entry an operator mail names.
    expect(
      redirectedTo(
        await guardAsync(
          "/workspace/betrieb/$page",
          { page: "server" },
          { search: { q: "Wohnzimmer" } },
        ),
      ),
    ).toBe("/operator/servers?q=Wohnzimmer");
    const entry = "0b7e6c52-4d55-4c1e-9a43-3f1d8a2b9c10";
    expect(
      redirectedTo(
        await guardAsync(
          "/workspace/betrieb/$page",
          { page: "feedback" },
          { search: { entry } },
        ),
      ),
    ).toBe(`/operator/feedback?entry=${entry}`);
  });

  it("is not found for anyone but an operator", async () => {
    signIn(false);
    expect(isNotFound(await guardAsync("/workspace/operator"))).toBe(true);
    expect(isNotFound(await guardAsync("/workspace/betrieb"))).toBe(true);
    for (const page of OPERATOR_PAGES)
      expect(
        isNotFound(await guardAsync("/workspace/operator/$page", { page })),
      ).toBe(true);
    for (const [old] of OLD_PAGES)
      expect(
        isNotFound(await guardAsync("/workspace/betrieb/$page", { page: old })),
      ).toBe(true);
  });

  it("knows no other pages", async () => {
    signIn(true);
    expect(
      isNotFound(
        await guardAsync("/workspace/operator/$page", { page: "audit" }),
      ),
    ).toBe(true);
    for (const page of ["audit", "constructor"])
      expect(
        isNotFound(await guardAsync("/workspace/betrieb/$page", { page })),
      ).toBe(true);
  });
});

describe("the directory route", () => {
  const status = (enabled: boolean) =>
    queryClient.setQueryData(directoryKeys.status("u1", scopeGeneration()), {
      enabled,
      languages: [],
      topics: [],
    });
  async function guardDiscover() {
    try {
      await router.routesById["/workspace/discover"].options.beforeLoad?.(
        {} as never,
      );
    } catch (thrown) {
      return thrown;
    }
    return undefined;
  }
  beforeEach(() => {
    useSession.setState({
      status: "authenticated",
      user: { id: "u1", name: "Lena", email: "lena@example.test" } as never,
    });
    setQueryScope("u1", scopeGeneration());
  });
  afterEach(() => {
    queryClient.clear();
    setQueryScope(null, 0);
    useSession.setState({ status: "anonymous", user: null });
  });

  it("lives inside the workspace at /discover", () => {
    expect(
      router.matchRoutes("/discover", {}).map((match) => match.routeId),
    ).toEqual(["__root__", "/workspace", "/workspace/discover"]);
  });

  it("is not found while the directory is off", async () => {
    status(false);
    expect(isNotFound(await guardDiscover())).toBe(true);
  });

  it("opens while the directory is on", async () => {
    status(true);
    expect(await guardDiscover()).toBeUndefined();
  });

  it("keeps a search, a language code and a topic from the address", () => {
    expect(validateDiscoverSearch({ q: "  rust ", lang: "en" })).toEqual({
      q: "rust",
      lang: "en",
    });
    expect(validateDiscoverSearch({ lang: "de", topic: "music" })).toEqual({
      lang: "de",
      topic: "music",
    });
    expect(validateDiscoverSearch({ q: 1984 })).toEqual({ q: "1984" });
    expect(validateDiscoverSearch({ q: "   ", lang: "english" })).toEqual({});
    expect(validateDiscoverSearch({ q: "x".repeat(150) }).q).toHaveLength(100);
  });

  // The router lays what a route keeps over the raw address, so a value that
  // was only left out would still reach the page.
  it("shows all for a topic or a language it does not know (GEL-168)", () => {
    const match = router
      .matchRoutes("/discover", { topic: "sports", lang: "english" })
      .at(-1);
    expect(match?.search).toEqual({});
  });
});

describe("the friends page", () => {
  it("opens the tab its address names, and none for any other", () => {
    const tabOf = (search: string) =>
      router.matchRoutes("/d/friends", { tab: search }).at(-1)?.search;
    expect(tabOf("online")).toEqual({ tab: "online" });
    expect(tabOf("all")).toEqual({ tab: "all" });
    expect(tabOf("add")).toEqual({ tab: "add" });
    expect(tabOf("pending")).toEqual({ tab: "pending" });
    // The page then picks Online or Alle itself.
    expect(tabOf("blocked")).toEqual({ tab: undefined });
  });

  it("keeps a friend code from the address only in its stored shape", () => {
    const codeOf = (code: unknown) =>
      (
        router.matchRoutes("/d/friends", { tab: "add", code }).at(-1)
          ?.search as { code?: string } | undefined
      )?.code;
    expect(codeOf("k7qx-m2pd")).toBe("K7QX-M2PD");
    expect(codeOf("K7QXM2PD")).toBe("K7QX-M2PD");
    expect(codeOf(23456789)).toBe("2345-6789");
    expect(codeOf("<script>")).toBeUndefined();
    expect(codeOf("K7QX-M2P")).toBeUndefined();
  });
});

// GEL-285: the link a friend code is shared as.
describe("a friend link", () => {
  it("opens Hinzufügen with the code in the field", () => {
    expect(
      router.matchRoutes("/friend/K7QX-M2PD", {}).map((m) => m.routeId),
    ).toEqual(["__root__", "/friend/$code"]);
    expect(redirectedTo(guard("/friend/$code", { code: "k7qx-m2pd" }))).toBe(
      "/d/friends?tab=add&code=K7QX-M2PD",
    );
  });

  it("opens Hinzufügen with an empty field for a code that cannot be one", () => {
    expect(redirectedTo(guard("/friend/$code", { code: "<b>x</b>" }))).toBe(
      "/d/friends?tab=add",
    );
  });

  it("goes through the sign-in and back", async () => {
    useSession.setState({ status: "anonymous", user: null });
    const target = redirectedTo(guard("/friend/$code", { code: "K7QX-M2PD" }));
    const workspace = router.routesById["/workspace"].options.beforeLoad;
    let thrown: unknown;
    try {
      await workspace?.({ location: { href: target } } as never);
    } catch (error) {
      thrown = error;
    }
    expect((thrown as { options: unknown }).options).toMatchObject({
      to: "/login",
      search: { redirect: "/d/friends?tab=add&code=K7QX-M2PD" },
    });
  });
});

describe("a link to a message", () => {
  const server = "5b1c3f0e-8a2d-4c7e-9f10-2b3c4d5e6f70";
  const channel = "0f8fad5b-d9cb-469f-a165-70867728950e";
  const message = "7c9e6679-7425-40de-944b-e07fc1f90ae7";
  afterEach(() => clearMessageJump(channel));

  it("opens the conversation at the message and drops it from the address", () => {
    for (const [routeId, path, params] of [
      [
        "/workspace/s/$serverId/c/$channelId",
        `/s/${server}/c/${channel}`,
        { serverId: server, channelId: channel },
      ],
      ["/workspace/d/$channelId", `/d/${channel}`, { channelId: channel }],
    ] as const) {
      const search = router.matchRoutes(path, { m: message }).at(-1)?.search;
      expect(search).toEqual({ m: message });
      expect(
        redirectedTo(guard(routeId, params, { search, hash: "chat" })),
      ).toBe(`${path}#chat`);
      expect(peekMessageJump(channel)).toBe(message);
      clearMessageJump(channel);
    }
  });

  it("opens the conversation as usual without a message, or with a broken one", () => {
    const path = `/s/${server}/c/${channel}`;
    const search = router.matchRoutes(path, { m: "abc" }).at(-1)?.search;
    expect(search).toMatchObject({ m: undefined });
    expect(
      guard("/workspace/s/$serverId/c/$channelId", {}, { search }),
    ).toBeUndefined();
    expect(peekMessageJump(channel)).toBeNull();
  });
});

describe("the feedback settings area", () => {
  async function guardFeedback() {
    try {
      await router.routesById["/workspace/settings/$area"].options.beforeLoad?.(
        { params: { area: "feedback" } } as never,
      );
    } catch (thrown) {
      return thrown;
    }
    return undefined;
  }
  const status = (enabled: boolean) =>
    queryClient.setQueryData(feedbackKeys.status("u1", scopeGeneration()), {
      enabled,
      unread: 0,
    });
  beforeEach(() => {
    useSession.setState({
      status: "authenticated",
      user: { id: "u1", name: "Tom", email: "tom@example.test" } as never,
    });
    setQueryScope("u1", scopeGeneration());
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    queryClient.clear();
    setQueryScope(null, 0);
    useSession.setState({ status: "anonymous", user: null });
  });

  it("is not found while the instance takes no feedback", async () => {
    status(false);
    expect(isNotFound(await guardFeedback())).toBe(true);
  });

  it("opens while it does", async () => {
    status(true);
    expect(await guardFeedback()).toBeUndefined();
  });

  it("waits for nothing in the other areas", () => {
    const beforeLoad =
      router.routesById["/workspace/settings/$area"].options.beforeLoad;
    expect(
      beforeLoad?.({ params: { area: "security" } } as never),
    ).toBeUndefined();
  });
});
