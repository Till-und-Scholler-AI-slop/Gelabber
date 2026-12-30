import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import { ApiError } from "../api/client.ts";
import type { DesktopPlatform } from "../pwa/desktopRelease.ts";

const fixture = vi.hoisted(() => ({
  status: "authenticated" as "authenticated" | "anonymous" | "unknown",
  preview: {} as Record<string, unknown>,
  /** What the same invite answers without a session. */
  publicPreview: {} as Record<string, unknown>,
  join: { error: null as unknown, isPending: false, mutate: () => {} },
  desktop: null as DesktopPlatform | null,
}));

vi.mock("@tanstack/react-router", () => ({
  useParams: () => ({ code: "k7xm2pqrstuv" }),
  useNavigate: () => () => Promise.resolve(),
  Link: ({
    children,
    to,
    search,
  }: {
    children: ReactNode;
    to: string;
    search?: Record<string, string>;
  }) => (
    <a href={search ? `${to}?${new URLSearchParams(search)}` : to}>
      {children}
    </a>
  ),
}));
vi.mock("../auth/session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/session.ts")>()),
  useSession: (select: (state: { status: string }) => unknown) =>
    select({ status: fixture.status }),
}));
vi.mock("../pwa/install.ts", () => ({
  useInstallation: (select: (state: { desktop: unknown }) => unknown) =>
    select({ desktop: fixture.desktop }),
}));
vi.mock("../servers/queries.ts", () => ({
  useInvitePreview: () => fixture.preview,
  usePublicInvitePreview: () => fixture.publicPreview,
  useJoinInvite: () => fixture.join,
}));

vi.mock("../discover/queries.ts", () => {
  const mutation = () => ({ isPending: false, mutate: () => {} });
  return { useRequestInvite: mutation, useWithdrawRequest: mutation };
});

import { InvitePage } from "./InvitePage.tsx";

const loaded = (overrides: Record<string, unknown> = {}) => ({
  isPending: false,
  isError: false,
  isFetching: false,
  error: null,
  refetch: vi.fn(),
  data: {
    code: "k7xm2pqrstuv",
    server: { id: "s1", name: "Spieleabend", member_count: 3 },
    expires_at: null,
    member: false,
    ...overrides,
  },
});

const failed = (code: ConstructorParameters<typeof ApiError>[0]) => ({
  isPending: false,
  isError: true,
  isFetching: false,
  error: new ApiError(code, 500, code),
  refetch: vi.fn(),
  data: undefined,
});

beforeEach(() => {
  fixture.status = "authenticated";
  fixture.join = { error: null, isPending: false, mutate: () => {} };
  fixture.desktop = null;
});

describe("invite page without a session (GEL-123)", () => {
  const BACK = "?redirect=%2Finvite%2Fk7xm2pqrstuv";
  beforeEach(() => {
    fixture.status = "anonymous";
    // Only the public preview answers someone signed out.
    fixture.preview = { isPending: true };
  });

  it("shows the server and leads through the account back to the invite", () => {
    const { data, ...answer } = loaded();
    fixture.publicPreview = {
      ...answer,
      data: {
        code: data.code,
        server: {
          name: "Spieleabend",
          icon_url: "/api/invites/k7xm2pqrstuv/public/picture",
          banner_url: "/api/invites/k7xm2pqrstuv/public/banner",
          description: "Jeden Freitag ein Spiel.",
          member_count: 3,
        },
        expires_at: null,
      },
    };
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain('<h1 id="invite-server-name">Spieleabend</h1>');
    expect(html).toContain("<p>3 Mitglieder</p>");
    expect(html).toContain('src="/api/invites/k7xm2pqrstuv/public/picture"');
    // GEL-130: the banner over the picture, the description under the name.
    expect(html).toMatch(
      /<img src="\/api\/invites\/k7xm2pqrstuv\/public\/banner"[^>]*><span [^>]*class="invite-tile"/,
    );
    expect(html).toContain(
      'Spieleabend</h1><p class="invite-description">Jeden Freitag ein Spiel.</p>',
    );
    expect(html).toContain(
      `<a href="/register${BACK}">Konto anlegen und beitreten</a>`,
    );
    expect(html).toContain(`<a href="/login${BACK}">Anmelden</a>`);
    expect(html).not.toContain(">Beitreten</button>");
  });

  it("says that the way in is a request, not what the server asks (GEL-153)", () => {
    fixture.publicPreview = loaded({ needs_approval: true });
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("Neue Mitglieder brauchen eine Freigabe.");
    expect(html).toContain(
      `<a href="/register${BACK}">Konto anlegen und Beitritt anfragen</a>`,
    );
    expect(html).toContain(`<a href="/login${BACK}">Anmelden</a>`);
    expect(html).not.toContain("<form");
  });

  it("shows the dead invite with the way to the sign-in", () => {
    fixture.publicPreview = failed("invite_invalid");
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("<h1>Einladung nicht nutzbar</h1>");
    expect(html).toContain(
      "Dieser Einladungslink ist falsch, abgelaufen oder aufgebraucht.",
    );
    expect(html).toContain('<a href="/login">Zur Anmeldung</a>');
    expect(html).not.toContain("Erneut versuchen");
  });

  it("offers a retry while joins are paused or too many looks came in", () => {
    for (const [code, title] of [
      ["joins_paused", "Beitritt gerade pausiert"],
      ["rate_limited", "Einladung konnte nicht geladen werden"],
    ] as const) {
      fixture.publicPreview = failed(code);
      const html = renderToStaticMarkup(<InvitePage />);
      expect(html).toContain(`<h1>${title}</h1>`);
      expect(html).toContain(">Erneut versuchen</button>");
      expect(html).toContain(`<a href="/login${BACK}">Zur Anmeldung</a>`);
    }
  });

  it("waits for the session check before it takes the visitor for signed out", () => {
    fixture.status = "unknown";
    fixture.publicPreview = failed("invite_invalid");
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("Verbinde…");
    expect(html).not.toContain("Einladung");
  });
});

describe("invite page", () => {
  it("shows the server and one way in, plus a way out", () => {
    fixture.preview = loaded();
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain('<span aria-hidden="true" class="invite-tile"');
    expect(html).toContain(">S</span>");
    expect(html).toContain('<h1 id="invite-server-name">Spieleabend</h1>');
    expect(html).toContain("<p>3 Mitglieder</p>");
    expect(html).toMatch(/ui-button--primary[^>]*>Beitreten<\/button>/);
    expect(html).toContain('<a href="/">Abbrechen</a>');
  });

  it("asks to join where the link leads to a request (GEL-153)", () => {
    const approval = (request: string | null, retry_at: string | null) => {
      fixture.preview = loaded({
        approval: {
          request_prompt: "Was spielst du gern?",
          message_required: true,
          request,
          retry_at,
        },
      });
      return renderToStaticMarkup(<InvitePage />);
    };
    let html = approval(null, null);
    expect(html).toContain("Was spielst du gern?");
    expect(html).toMatch(/ui-button--primary[^>]*>Beitritt anfragen<\/button>/);
    expect(html).not.toContain(">Beitreten</button>");

    html = approval("pending", null);
    expect(html).toContain("Deine Anfrage wartet auf eine Antwort.");
    expect(html).toContain(">Anfrage zurückziehen</button>");
    expect(html).not.toContain("Was spielst du gern?");

    html = approval("declined", "2026-12-29T10:00:00Z");
    expect(html).toContain(
      "Du kannst ab dem 29. Dezember 2026 wieder anfragen.",
    );
    expect(html).not.toContain("Was spielst du gern?");
  });

  it("shows the server's banner and description, when it has them (GEL-130)", () => {
    const server = { id: "s1", name: "Spieleabend", member_count: 3 };
    const show = (extra: Record<string, unknown>) => {
      fixture.preview = loaded({ server: { ...server, ...extra } });
      return renderToStaticMarkup(<InvitePage />);
    };
    const html = show({
      banner_url: "/api/server-banners/s1/b",
      description: "Jeden Freitag ein Spiel.",
    });
    expect(html).toContain('src="/api/server-banners/s1/b"');
    expect(html).toContain("Jeden Freitag ein Spiel.");
    const plain = show({ banner_url: null, description: "" });
    expect(plain).not.toContain("invite-banner");
    expect(plain).not.toContain("invite-description");
  });

  it("offers the desktop app only where it runs", () => {
    vi.stubGlobal("location", { host: "chat.example.org:8443" });
    try {
      for (const member of [false, true]) {
        fixture.preview = loaded({ member });
        fixture.desktop = null;
        expect(renderToStaticMarkup(<InvitePage />)).not.toContain(
          "Desktop-App",
        );
        for (const desktop of ["windows", "linux"] as const) {
          fixture.desktop = desktop;
          expect(renderToStaticMarkup(<InvitePage />)).toContain(
            '<a href="gelabber://chat.example.org:8443/invite/k7xm2pqrstuv" class="ui-button ui-button--secondary ui-button--lg">In der Desktop-App öffnen</a>',
          );
        }
      }
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("keeps a loaded invite when a refetch fails", () => {
    fixture.preview = {
      ...loaded(),
      isError: true,
      error: new ApiError("internal", 502, "internal"),
    };
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain('<h1 id="invite-server-name">Spieleabend</h1>');
    expect(html).not.toContain("Einladung konnte nicht geladen werden");
  });

  it("says when the link runs out", () => {
    // The days are the calendar's: the last minute of a day would add one.
    vi.useFakeTimers({ now: new Date("2026-12-14T12:00:00Z") });
    onTestFinished(() => void vi.useRealTimers());
    fixture.preview = loaded({ expires_at: "2026-12-20T12:01:00Z" });
    expect(renderToStaticMarkup(<InvitePage />)).toContain(
      "<p>3 Mitglieder · läuft in 6 Tagen ab</p>",
    );
  });

  it("loads with a placeholder instead of a blank page", () => {
    fixture.preview = { isPending: true };
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("invite-skeleton");
    expect(html).toContain("Wird geladen…");
  });

  it("offers a retry when the preview could not be loaded", () => {
    for (const code of [
      "network",
      "timeout",
      "internal",
      "rate_limited",
    ] as const) {
      fixture.preview = failed(code);
      const html = renderToStaticMarkup(<InvitePage />);
      expect(html).toContain("Einladung konnte nicht geladen werden");
      expect(html).toContain(">Erneut versuchen</button>");
      expect(html).not.toContain("Einladung nicht nutzbar");
    }
  });

  it("says the server takes nobody new while joins are paused, from preview or join (GEL-157)", () => {
    fixture.preview = failed("joins_paused");
    let html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("<h1>Beitritt gerade pausiert</h1>");
    expect(html).toContain(
      "Dieser Server nimmt gerade keine neuen Mitglieder auf.",
    );
    // The pause ends: trying again later can work.
    expect(html).toContain(">Erneut versuchen</button>");

    fixture.preview = loaded();
    fixture.join = {
      error: new ApiError("joins_paused", 403, "paused"),
      isPending: false,
      mutate: () => {},
    };
    html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain(
      "Dieser Server nimmt gerade keine neuen Mitglieder auf.",
    );
    expect(html).toContain('<h1 id="invite-server-name">Spieleabend</h1>');
  });

  it("asks for a new link when this one is dead", () => {
    for (const code of ["not_found", "invite_invalid"] as const) {
      fixture.preview = failed(code);
      const html = renderToStaticMarkup(<InvitePage />);
      expect(html).toContain("Einladung nicht nutzbar");
      expect(html).toContain("Frag nach einem neuen Link.");
      expect(html).not.toContain("Erneut versuchen");
    }
    fixture.preview = failed("banned");
    expect(renderToStaticMarkup(<InvitePage />)).toContain("Kein Zutritt");
  });

  it("tells a banned account why, and who can lift the ban (GEL-118)", () => {
    const banned = (body: Record<string, unknown>) =>
      new ApiError("banned", 403, "banned", {}, null, {
        error: "banned",
        ...body,
      });
    fixture.preview = {
      ...failed("banned"),
      error: banned({ reason: "Spam" }),
    };
    let html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("<h1>Kein Zutritt</h1>");
    expect(html).toContain("<p>Grund: Spam</p>");
    expect(html).toContain(
      "Nur die Moderatoren dieses Servers können die Sperre aufheben.",
    );
    expect(html).not.toContain("Frag nach einem neuen Link.");

    // Without a reason, no reason line; the join's answer counts as well.
    fixture.preview = loaded();
    fixture.join = { error: banned({}), isPending: false, mutate: () => {} };
    html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("<h1>Kein Zutritt</h1>");
    expect(html).not.toContain("Grund:");
    expect(html).toContain(
      "Nur die Moderatoren dieses Servers können die Sperre aufheben.",
    );

    fixture.join = {
      error: banned({ reason: "Beleidigungen" }),
      isPending: false,
      mutate: () => {},
    };
    expect(renderToStaticMarkup(<InvitePage />)).toContain(
      "<p>Grund: Beleidigungen</p>",
    );
  });

  it("turns a join that finds the link used up into that state", () => {
    fixture.preview = loaded();
    fixture.join = {
      error: new ApiError("invite_invalid", 410, "gone"),
      isPending: false,
      mutate: () => {},
    };
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("Einladung nicht nutzbar");
    expect(html).not.toContain(">Beitreten</button>");
  });

  it("says why a join was refused for the person's name, keeping the invite (GEL-154)", () => {
    fixture.preview = loaded();
    fixture.join = {
      error: new ApiError("name_blocked", 403, "blocked name"),
      isPending: false,
      mutate: () => {},
    };
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("Dein Name ist auf diesem Server nicht erlaubt.");
    expect(html).toContain('<h1 id="invite-server-name">Spieleabend</h1>');
  });

  it("shows a blocked server as a dead invite, from preview or join", () => {
    const blocked = () => {
      const html = renderToStaticMarkup(<InvitePage />);
      expect(html).toContain("Einladung nicht nutzbar");
      expect(html).toContain("Dieser Server wurde vom Betreiber gesperrt.");
      expect(html).toContain('<a href="/">Zu deinen Servern</a>');
      expect(html).not.toContain("Frag nach einem neuen Link.");
      expect(html).not.toContain("Erneut versuchen");
      expect(html).not.toContain(">Beitreten</button>");
    };
    fixture.preview = failed("server_blocked");
    blocked();
    fixture.preview = loaded();
    fixture.join = {
      error: new ApiError("server_blocked", 403, "blocked"),
      isPending: false,
      mutate: () => {},
    };
    blocked();
  });
});
