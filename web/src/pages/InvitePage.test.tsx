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

  it("says when the link runs out", () => {
    // The days are the calendar's: the last minute of a day would add one.
    vi.useFakeTimers({ now: new Date("2026-12-14T12:00:00Z") });
    onTestFinished(() => void vi.useRealTimers());
    fixture.publicPreview = loaded({ expires_at: "2026-12-20T12:01:00Z" });
    expect(renderToStaticMarkup(<InvitePage />)).toContain(
      "<p>3 Mitglieder, läuft in 6 Tagen ab</p>",
    );
  });

  it("says that the way in is a request, not what the server asks (GEL-153)", () => {
    fixture.publicPreview = loaded({ needs_approval: true });
    const html = renderToStaticMarkup(<InvitePage />);
    expect(html).toContain("Der Beitritt braucht eine Freigabe.");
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
    expect(html).toContain("Dieser Link gilt nicht mehr.");
    expect(html).toContain('<a href="/login">Zur Anmeldung</a>');
    expect(html).not.toContain("Erneut versuchen");
  });

  it("offers a retry while joins are paused or too many looks came in", () => {
    for (const [code, title] of [
      ["joins_paused", "Beitritt gerade pausiert"],
      ["rate_limited", "Einladung nicht geladen"],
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
    expect(html).toContain("Verbinde …");
    expect(html).not.toContain("Einladung");
  });
});
