import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { DirectMessage } from "../dms/types.ts";

const fixture = vi.hoisted(() => ({
  drawer: false,
  dms: [] as unknown[],
  rows: 0,
  friends: [] as unknown[],
  servers: [] as unknown[],
  friendRequests: 0,
  messageRequests: 0,
  lastId: null as string | null,
  /** The operators' official messages (GEL-191). */
  official: 0,
}));

vi.mock("@tanstack/react-query", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-query")>()),
  useQueryClient: () => ({}),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  // A plain link to the address the route would build.
  Link: ({
    to,
    search,
    ...props
  }: Record<string, unknown> & { to: string; search?: object }) => (
    <a
      href={`${to}${search ? `?${new URLSearchParams(search as Record<string, string>)}` : ""}`}
      {...Object.fromEntries(
        Object.entries(props).filter(([name]) => name !== "activeProps"),
      )}
    />
  ),
}));
vi.mock("../friends/queries.ts", () => ({
  usePendingRequests: () => ({
    friends: fixture.friendRequests,
    messages: fixture.messageRequests,
  }),
  usePendingRequestCount: () =>
    fixture.friendRequests + fixture.messageRequests,
  useFriends: () => ({ data: { friends: fixture.friends } }),
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServers: () => ({ data: fixture.servers }),
}));
vi.mock("../operatorMessages/queries.ts", () => ({
  useOperatorInbox: () => ({
    data: {
      instance: "gelabber.example",
      contact: null,
      unread: fixture.official,
      messages: Array.from({ length: fixture.official }, (_, n) => ({
        id: `m${n}`,
        content: "Hallo",
        created_at: "2026-12-16T10:00:00Z",
        read: false,
      })),
    },
  }),
}));
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "u1",
}));
vi.mock("../components/useMediaQuery.ts", () => ({
  useMediaQuery: (query: string) => {
    expect(query).toBe("(max-width: 800px)");
    return fixture.drawer;
  },
}));
vi.mock("../components/DmSidebar.tsx", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../components/DmSidebar.tsx")>()),
  DmRow: ({ dm }: { dm: DirectMessage }) => {
    fixture.rows++;
    return <a className="dm-row">{dm.peer.name}</a>;
  },
}));
vi.mock("../dms/lastDm.ts", () => ({
  lastDmId: () => fixture.lastId,
  useLastDm: (select: (state: unknown) => unknown) =>
    select({ byUser: {}, forget: () => {} }),
}));
vi.mock("../dms/queries.ts", () => ({
  forgetDm: () => {},
  useDm: () => ({ isError: false, error: null }),
  useDms: () => ({
    data: fixture.dms,
    isPending: false,
    isError: false,
    isFetching: false,
    refetch: () => {},
  }),
}));

import { DmIndexPage } from "./DmIndexPage.tsx";

const dm = (id: string, name: string) => ({
  id,
  peer: { id: `p-${id}`, name },
});

beforeEach(() => {
  fixture.rows = 0;
  fixture.dms = [dm("d1", "Silas"), dm("d2", "Rafi")];
  fixture.friendRequests = 2;
  fixture.messageRequests = 1;
  fixture.lastId = null;
  fixture.official = 0;
  fixture.friends = [];
  fixture.servers = [{ id: "s1" }];
});

/** "Leute" with the number of open requests, as the sidebar has it. */
function expectFriendNav(html: string) {
  expect(html).toMatch(
    /href="\/d\/friends"[^>]*><span class="dm-row-name">Leute<\/span><span[^>]*>3<\/span>/,
  );
}

describe("DM index", () => {
  // GEL-265: the sidebar heading, a link or the back button lead here; the
  // rail's tile opens the last conversation itself.
  it("shows the overview although the last conversation is still listed", () => {
    fixture.drawer = true;
    fixture.lastId = "d1";
    const html = renderToStaticMarkup(<DmIndexPage />);
    expect(html).toContain("<h1>Direktnachrichten</h1>");
    expectFriendNav(html);
    expect(html).toContain(">Rafi</a>");
  });

  it("lists the conversations while the navigation is a drawer", () => {
    fixture.drawer = true;
    const html = renderToStaticMarkup(<DmIndexPage />);
    expect(html).toContain('<nav aria-label="Unterhaltungen"');
    expect(html).toContain("<h1>Direktnachrichten</h1>");
    expect(html).toContain(">Silas</a>");
    expect(html).toContain(">Rafi</a>");
    expect(html).not.toContain("Wähle eine Unterhaltung");
    expect(html).toContain("Neue Nachricht</button>");
  });

  it("puts Leute above the conversations in the drawer", () => {
    fixture.drawer = true;
    const html = renderToStaticMarkup(<DmIndexPage />);
    expectFriendNav(html);
    expect(html.indexOf(">Leute<")).toBeLessThan(html.indexOf(">Silas</a>"));
  });

  // GEL-191: the operators' conversation is pinned above the others.
  it("puts the operators' conversation above the conversations in the drawer", () => {
    fixture.drawer = true;
    expect(renderToStaticMarkup(<DmIndexPage />)).not.toContain("(Operator)");
    fixture.official = 1;
    const html = renderToStaticMarkup(<DmIndexPage />);
    expect(html).toMatch(/href="\/d\/operator"/);
    expect(html.indexOf(">Leute<")).toBeLessThan(
      html.indexOf("gelabber.example (Operator)"),
    );
    expect(html.indexOf("gelabber.example (Operator)")).toBeLessThan(
      html.indexOf(">Silas</a>"),
    );
    // Also without a conversation of its own.
    fixture.dms = [];
    expect(renderToStaticMarkup(<DmIndexPage />)).toContain(
      "gelabber.example (Operator)",
    );
  });

  it("mounts no rows beside a visible sidebar", () => {
    fixture.drawer = false;
    const html = renderToStaticMarkup(<DmIndexPage />);
    expect(html).toContain("Wähle eine Unterhaltung.");
    expect(html).toContain("Neue Nachricht</button>");
    expect(html).not.toContain("<nav");
    expect(fixture.rows).toBe(0);
  });

  it("offers a message to whoever knows somebody, else to add a friend", () => {
    fixture.drawer = false;
    fixture.dms = [];
    const known = renderToStaticMarkup(<DmIndexPage />);
    expect(known).toContain("<h1>Noch keine Direktnachrichten.</h1>");
    expect(known).toMatch(/ui-button--primary[^>]*>.*Neue Nachricht<\/button>/);
    expect(known).not.toContain("Freund hinzufügen");
    // The sidebar beside it has "Leute".
    expect(known).not.toContain("<nav");

    fixture.servers = [];
    const alone = renderToStaticMarkup(<DmIndexPage />);
    expect(alone).toMatch(
      /<a href="\/d\/friends\?tab=add" class="ui-button[^"]*--primary[^"]*">Freund hinzufügen<\/a>/,
    );
    expect(alone).not.toContain("Neue Nachricht");
  });

  it("keeps Leute reachable in the drawer without conversations", () => {
    fixture.drawer = true;
    fixture.dms = [];
    const html = renderToStaticMarkup(<DmIndexPage />);
    expectFriendNav(html);
    expect(html.indexOf(">Leute<")).toBeLessThan(
      html.indexOf("Noch keine Direktnachrichten."),
    );
  });
});
