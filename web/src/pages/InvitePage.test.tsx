import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "../api/client.ts";
import type { DesktopPlatform } from "../pwa/desktopRelease.ts";

const fixture = vi.hoisted(() => ({
  preview: {} as Record<string, unknown>,
  join: { error: null as unknown, isPending: false, mutate: () => {} },
  desktop: null as DesktopPlatform | null,
}));

vi.mock("@tanstack/react-router", () => ({
  useParams: () => ({ code: "k7xm2pqrstuv" }),
  useNavigate: () => () => Promise.resolve(),
  Link: ({ children, to }: { children: ReactNode; to: string }) => (
    <a href={to}>{children}</a>
  ),
}));
vi.mock("../pwa/install.ts", () => ({
  useInstallation: (select: (state: { desktop: unknown }) => unknown) =>
    select({ desktop: fixture.desktop }),
}));
vi.mock("../servers/queries.ts", () => ({
  useInvitePreview: () => fixture.preview,
  useJoinInvite: () => fixture.join,
}));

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
  fixture.join = { error: null, isPending: false, mutate: () => {} };
  fixture.desktop = null;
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
    const inSixDays = new Date(Date.now() + 6 * 86_400_000 + 60_000);
    fixture.preview = loaded({ expires_at: inSixDays.toISOString() });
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
