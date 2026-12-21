import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { scopeGeneration } from "../auth/scope.ts";
import type { User } from "../auth/types.ts";
import type { PublicProfile } from "../auth/types.ts";
import { blockKeys } from "../blocks/queries.ts";
import type { BlockedUser } from "../blocks/types.ts";
import { friendKeys } from "../friends/queries.ts";
import { profileKeys } from "../profile/queries.ts";
import { UserProfileDialog } from "./UserProfileDialog.tsx";
import { UserProfilePanel } from "./UserProfilePanel.tsx";
import { withCard } from "./profileStyle.ts";

// Server rendering reads a store's initial state, so the signed-in user
// comes from here.
const session = vi.hoisted(() => ({ user: null as User | null }));
vi.mock("../auth/store.ts", async (importOriginal) => {
  const real = await importOriginal<typeof import("../auth/store.ts")>();
  const useSession = Object.assign(
    <T,>(select: (state: ReturnType<typeof real.useSession.getState>) => T) =>
      select({ ...real.useSession.getState(), user: session.user }),
    real.useSession,
  );
  return { ...real, useSession };
});

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));

const PEER = "22222222-2222-4222-8222-222222222222";
const OTHER = "33333333-3333-4333-8333-333333333333";

const card = (id: string, extra: Partial<PublicProfile>): PublicProfile => ({
  id,
  name: "Bob",
  username: "bob",
  avatar_url: null,
  created_at: "2026-10-01T00:00:00Z",
  deactivated: false,
  can_message: true,
  can_friend: true,
  ...extra,
});

describe("card merge (member rows and DM peers)", () => {
  const known = { name: "Bob", avatar_url: null, status_text: "Alt" };

  it("shows what is known until the card is loaded", () => {
    expect(withCard(known, undefined, PEER)).toEqual(known);
  });

  it("lets the fetched card win, including cleared fields", () => {
    const merged = withCard(
      known,
      card(PEER, { name: "Bobby", status_text: null, bio: "Hi" }),
      PEER,
    );
    expect(merged.name).toBe("Bobby");
    expect(merged.status_text).toBeNull();
    expect(merged.bio).toBe("Hi");
  });

  it("ignores a cached card of someone else", () => {
    expect(withCard(known, card(OTHER, { bio: "Fremd" }), PEER)).toEqual(known);
  });
});

describe("DM peer profile dialog", () => {
  function render(
    cached?: PublicProfile,
    blocked: BlockedUser[] = [],
    column = false,
  ) {
    const client = new QueryClient();
    // Server rendering reads the session store's initial state (nobody
    // signed in), so the card's query key carries an empty user id.
    if (cached)
      client.setQueryData(
        profileKeys.detail("", scopeGeneration(), PEER),
        cached,
      );
    client.setQueryData(friendKeys.list("", scopeGeneration()), {
      friends: [],
      incoming: [],
      outgoing: [],
    });
    client.setQueryData(blockKeys.list("", scopeGeneration()), blocked);
    return renderToStaticMarkup(
      <QueryClientProvider client={client}>
        {column ? (
          <UserProfilePanel
            userId={PEER}
            known={{ name: "Bob", avatar_url: null }}
            presence="i"
            active
          />
        ) : (
          <UserProfileDialog
            userId={PEER}
            known={{ name: "Bob", avatar_url: null }}
            presence="i"
            open
            onClose={() => {}}
          />
        )}
      </QueryClientProvider>,
    );
  }

  it("opens with the peer's known name and presence", () => {
    const html = render();
    expect(html).toContain("Profil von Bob");
    expect(html).toContain(
      '<h3><span class="styled-name"><span class="styled-name__text">Bob</span></span></h3>',
    );
    expect(html).toContain("Abwesend");
    expect(html).not.toContain("Über mich");
  });

  afterEach(() => {
    session.user = null;
  });

  it("offers Melden right after Blockieren, not on my own profile", () => {
    const actions = (html: string) =>
      [...html.matchAll(/<button[^>]*>([^<]+)<\/button>/g)].map((m) => m[1]);
    expect(actions(render())).toEqual(
      expect.arrayContaining(["Blockieren", "Melden"]),
    );
    const shown = actions(render());
    expect(shown.indexOf("Melden")).toBe(shown.indexOf("Blockieren") + 1);

    session.user = {
      id: PEER,
      email: "bob@example.com",
      name: "Bob",
      username: "bob",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    };
    const mine = actions(render());
    expect(mine).not.toContain("Melden");
    expect(mine).not.toContain("Blockieren");
  });

  // GEL-316: the block ended any friendship; lifting it offers one again.
  it("offers no friendship while the peer is blocked", () => {
    const actions = (html: string) =>
      [...html.matchAll(/<button[^>]*>([^<]+)<\/button>/g)].map((m) => m[1]);
    const blocked = actions(
      render(undefined, [
        { id: PEER, name: "Bob", avatar_url: null, created_at: "2026-12-01" },
      ]),
    );
    expect(blocked).toContain("Blockierung aufheben");
    expect(blocked).not.toContain("Freund hinzufügen");

    const lifted = actions(render());
    expect(lifted).toContain("Blockieren");
    expect(lifted).toContain("Freund hinzufügen");
  });

  // GEL-320: no "Freund hinzufügen" that their settings would refuse.
  it("offers a friend request only when the card allows one", () => {
    const actions = (html: string) =>
      [...html.matchAll(/<button[^>]*>([^<]+)<\/button>/g)].map((m) => m[1]);
    expect(actions(render(card(PEER, { can_friend: false })))).not.toContain(
      "Freund hinzufügen",
    );
    expect(actions(render(card(PEER, { can_friend: true })))).toContain(
      "Freund hinzufügen",
    );
  });

  // GEL-324: the profile column beside a direct message shows the same
  // body; its header button closes it, not a "Schließen" of its own.
  it("shares its body with the profile column, which has no Schließen", () => {
    const actions = (html: string) =>
      [...html.matchAll(/<button[^>]*>([^<]+)<\/button>/g)].map((m) => m[1]);
    const dialog = render(card(PEER, { bio: "Baut Brücken." }));
    const column = render(card(PEER, { bio: "Baut Brücken." }), [], true);
    expect(actions(dialog).at(-1)).toBe("Schließen");
    expect(actions(column)).toEqual(actions(dialog).slice(0, -1));
    for (const html of [dialog, column]) {
      expect(html).toContain(
        '<h3><span class="styled-name"><span class="styled-name__text">Bob</span></span></h3>',
      );
      expect(html).toContain("Abwesend");
      expect(html).toContain("Baut Brücken.");
    }
  });

  it("fills in the fetched card", () => {
    const html = render(
      card(PEER, {
        pronouns: "er/ihm",
        status_text: "Unterwegs",
        bio: "Baut Brücken.",
      }),
    );
    expect(html).toContain("er/ihm");
    expect(html).toContain("Unterwegs");
    expect(html).toContain("Baut Brücken.");
  });

  // GEL-102: what the viewer and the person share, in the dialog and in the
  // column beside the direct message.
  describe("what the two share", () => {
    const facts = (html: string) =>
      Object.fromEntries(
        [...html.matchAll(/<dt>([^<]*)<\/dt><dd>([^<]*)<\/dd>/g)].map(
          (match) => [match[1], match[2]],
        ),
      );
    const section = (html: string, title: string) =>
      html
        .match(
          new RegExp(`<section[^>]*><h4>${title}</h4>(.*?)</section>`),
        )?.[1]
        ?.replace(/(<[^>]+>)+/g, " ")
        .trim();
    const shared = card(PEER, {
      friends_since: "2026-11-05T12:00:00Z",
      mutual_servers: {
        items: [
          { id: "s1", name: "Wohnzimmer", icon_url: "/api/icons/s1.webp" },
        ],
        more: 0,
      },
      mutual_friends: {
        items: [
          { id: OTHER, name: "Cara", username: "cara", avatar_url: null },
        ],
        more: 3,
      },
    });

    it.each([false, true])(
      "shows the dates and both lists (column: %s)",
      (column) => {
        const html = render(shared, [], column);
        expect(facts(html)).toEqual({
          "Konto erstellt": "01.10.2026",
          "Befreundet seit": "05.11.2026",
        });
        expect(section(html, "Gemeinsame Server")).toBe("Wohnzimmer");
        expect(html).toContain('src="/api/icons/s1.webp"');
        expect(section(html, "Gemeinsame Freunde")).toMatch(
          /Cara und 3 weitere$/,
        );
      },
    );

    it("leaves out what there is nothing to say about", () => {
      const nothing = card(PEER, {
        friends_since: null,
        mutual_servers: { items: [], more: 0 },
        mutual_friends: { items: [], more: 0 },
      });
      // A v0.28 server sends none of the three (remove in v0.30).
      for (const html of [render(nothing), render(card(PEER, {}))]) {
        expect(facts(html)).toEqual({ "Konto erstellt": "01.10.2026" });
        expect(html).not.toContain("Gemeinsame");
      }
    });
  });
});
