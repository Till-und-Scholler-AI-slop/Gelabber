import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { scopeGeneration } from "../auth/scope.ts";
import type { PublicProfile, User } from "../auth/types.ts";
import { friendKeys } from "../friends/queries.ts";
import { setLocale } from "../i18n/locale.ts";
import type {
  Member,
  Permission,
  ServerDetail,
  ServerRole,
} from "../servers/types.ts";

/** What a profile says of someone who shares nothing with the viewer. */
const NOTHING_SHARED = {
  friends_since: null,
  mutual_servers: { items: [], more: 0 },
  mutual_friends: { items: [], more: 0 },
  operator: false,
  server_profile: null,
} satisfies Partial<PublicProfile>;

const fixture = vi.hoisted(() => ({
  user: null as unknown as User,
  card: undefined as PublicProfile | undefined,
}));
// Static markup reads a store's initial state: hand the dialog the user.
vi.mock("../auth/session.ts", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../auth/session.ts")>();
  return {
    ...actual,
    useSession: Object.assign(
      (select: (state: unknown) => unknown) => select({ user: fixture.user }),
      actual.useSession,
    ),
  };
});
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => fixture.user.id,
}));
vi.mock("../profile/queries.ts", () => ({
  useUserProfile: () => ({ data: fixture.card }),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
  useNavigate: () => vi.fn(),
  useRouter: () => ({}),
}));
// Static markup never opens a popover: show the role picker's content.
vi.mock("./ui/Popover.tsx", () => ({
  Popover: ({ label, children }: { label: string; children: ReactNode }) => (
    <div role="dialog" aria-label={label}>
      {children}
    </div>
  ),
}));

import { InServer } from "../people/InServer.tsx";
import { MemberProfileDialog } from "./MemberProfileDialog.tsx";

const created_at = "2026-09-13T00:00:00Z";
const role = (
  id: string,
  name: string,
  position: number,
  permissions: Permission[] = [],
): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color: "blue",
  color2: null,
  icon: null,
  permissions,
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at,
});
const member = (
  user_id: string,
  name: string,
  role_ids: string[] = [],
): Member => ({
  user_id,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: created_at,
  deactivated: false,
  bot: false,
  role: user_id === "lena" ? "owner" : "member",
  role_ids,
});
const user = (id: string, name: string): User => ({
  id,
  name,
  username: name.toLowerCase(),
  username_chosen: true,
  email: `${id}@example.test`,
  avatar_url: null,
  created_at: "2025-02-03T00:00:00Z",
  locale: "de",
});

function server(permissions: Permission[]): ServerDetail {
  return {
    default_notify_level: "all",
    afk_channel_id: null,
    afk_timeout_s: 900,
    system_channel_id: null,
    banner_url: null,
    description: "",
    role_choice: false,
    join_approval: false,
    join_request_prompt: null,
    join_message_required: false,
    needs_rules: false,
    rail_folder: null,
    stats_since: "2026-12-21T00:00:00Z",
    adult: false,
    adult_notice: false,
    accent: null,
    whiteboard: true,
    webhooks: true,
    id: "s1",
    name: "Wohnzimmer",
    owner_id: "lena",
    created_at,
    role: "member",
    permissions,
    member_permissions: [],
    blocked: false,
    timeout_until: null,
    waiting_until: null,
    joins_pause: null,
    categories: [],
    channels: [
      {
        id: "c1",
        server_id: "s1",
        category_id: null,
        name: "allgemein",
        kind: "text",
        created_at,
        limited: false,
        role_ids: [],
        user_limit: null,
        audio_quality: "standard",
        topic: null,
        content_warning: null,
      },
    ],
    // Out of position order on purpose.
    roles: [role("r-reg", "Stammgäste", 1), role("r-mod", "Moderation", 0)],
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    channel_notices: [],
    forums: true,
    rules: null,
    members: [
      member("lena", "Lena"),
      member("max", "Max", ["r-mod"]),
      member("mira", "Mira", ["r-reg", "r-mod"]),
      member("ada", "Ada"),
    ],
  };
}

function render(
  memberId: string,
  permissions: Permission[] = [],
  detail: ServerDetail = server(permissions),
) {
  const client = new QueryClient();
  client.setQueryData(friendKeys.list(fixture.user.id, scopeGeneration()), {
    friends: [],
    incoming: [],
    outgoing: [],
  });
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <InServer server={detail}>
        <MemberProfileDialog
          server={detail}
          memberId={memberId}
          onClose={() => {}}
        />
      </InServer>
    </QueryClientProvider>,
  );
}

/** The card's name lines, in order, without their markup. */
const identity = (html: string) =>
  [
    ...(
      html.match(/<div class="profile-card__identity">(.*?)<\/div>/)?.[1] ?? ""
    ).matchAll(/>([^<]+)</g),
  ].map((match) => match[1]);

/** The details as term and description, without their markup. */
const details = (html: string) =>
  Object.fromEntries(
    [...html.matchAll(/<dt>([^<]*)<\/dt><dd>(.*?)<\/dd>/g)].map((match) => [
      match[1],
      match[2]!.replace(/(<[^>]+>)+/g, " ").trim(),
    ]),
  );

describe("member profile in a server (GEL-91)", () => {
  afterEach(() => {
    fixture.card = undefined;
  });

  const named = (nickname: string | null) => {
    const detail = server([]);
    detail.members = detail.members.map((one) =>
      one.user_id === "mira" ? { ...one, nickname } : one,
    );
    return detail;
  };

  it("shows the member's nickname large, then the account's name and the username", () => {
    fixture.user = user("max", "Max");
    const html = render("mira", [], named("Mimi"));
    expect(identity(html)).toEqual(["Mimi", "Mira", "@mira"]);
    expect(html).toContain("Profil von Mimi");
  });

  it("shows the account's name alone without a nickname", () => {
    fixture.user = user("max", "Max");
    expect(identity(render("mira", [], named(null)))).toEqual([
      "Mira",
      "@mira",
    ]);
  });

  it("shows what the member set for the server and says so, the rest from the account (GEL-94)", () => {
    fixture.user = user("max", "Max");
    const id = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
    const picture = `/api/server-avatars/${id}/${id}/${id}`;
    const banner = `/api/server-banners/${id}/${id}/${id}`;
    const detail = named(null);
    detail.members = detail.members.map((one) =>
      one.user_id === "mira"
        ? { ...one, avatar_url: "/konto.webp", server_avatar_url: picture }
        : one,
    );
    fixture.card = {
      ...NOTHING_SHARED,
      id: "mira",
      name: "Mira",
      username: "mira",
      avatar_url: "/konto.webp",
      bio: "Über das Konto",
      pronouns: "sie/ihr",
      created_at,
      deactivated: false,
      bot: false,
      can_message: true,
      can_friend: true,
      tag: { server_id: "kino", text: "KINO", emoji: null },
      server_profile: {
        nickname: null,
        avatar_url: picture,
        banner_url: banner,
        bio: "Heilt im Raid",
        pronouns: null,
      },
    };
    const html = render("mira", [], detail);
    expect(html).toContain(`src="${picture}"`);
    expect(html).toContain(`src="${banner}"`);
    expect(html).toContain("Heilt im Raid");
    expect(html).toContain("sie/ihr");
    expect(html).toContain("Serverprofil");
    // The tag is the account's everywhere (GEL-98).
    expect(html).toContain("KINO");
    expect(html).not.toContain("Über das Konto");
    expect(html).not.toContain("/konto.webp");
  });

  it("does not say so while nothing is set", () => {
    fixture.user = user("max", "Max");
    expect(render("mira", [], named(null))).not.toContain("Serverprofil");
  });

  it("shows one's own nickname on one's own card", () => {
    fixture.user = user("mira", "Mira");
    expect(identity(render("mira", [], named("Mimi")))).toEqual([
      "Mimi",
      "Mira",
      "@mira",
    ]);
  });
});

describe("badges in a server's profile (GEL-106)", () => {
  afterEach(() => {
    fixture.card = undefined;
  });
  const badges = (html: string) =>
    [...html.matchAll(/role="img" aria-label="([^":]+): /g)].map(
      (match) => match[1],
    );
  const card = (id: string, more: Partial<PublicProfile> = {}) => ({
    ...NOTHING_SHARED,
    id,
    name: id,
    username: id,
    avatar_url: null,
    created_at: "2000-03-04T00:00:00Z",
    deactivated: false,
    bot: false,
    can_message: true,
    can_friend: true,
    ...more,
  });

  it("shows the operator, the server's owner and the account's age", () => {
    fixture.user = user("max", "Max");
    fixture.card = card("lena", { operator: true });
    expect(badges(render("lena"))).toEqual([
      "Betreiber",
      "Server-Inhaber",
      "5 Jahre dabei",
    ]);
    // Before the profile is there.
    fixture.card = undefined;
    expect(badges(render("lena"))).toEqual(["Server-Inhaber"]);
    fixture.card = card("mira");
    expect(badges(render("mira"))).toEqual(["5 Jahre dabei"]);
  });

  it("shows one's own, and none for a deactivated account", () => {
    fixture.user = {
      ...user("lena", "Lena"),
      created_at: "2000-03-04T00:00:00Z",
    };
    fixture.card = card("lena", { operator: true });
    expect(badges(render("lena"))).toEqual([
      "Betreiber",
      "Server-Inhaber",
      "5 Jahre dabei",
    ]);
    fixture.user = user("max", "Max");
    fixture.card = card("lena", { operator: false, deactivated: true });
    expect(badges(render("lena"))).toEqual([]);
  });
});

describe("member profile, roles and account (GEL-88)", () => {
  afterEach(() => {
    fixture.card = undefined;
    setLocale("de");
  });

  it("shows the member's roles as chips in position order, and when the account was made", () => {
    fixture.user = user("max", "Max");
    fixture.card = {
      ...NOTHING_SHARED,
      id: "mira",
      name: "Mira",
      username: "mira",
      avatar_url: null,
      created_at: "2025-03-04T00:00:00Z",
      deactivated: false,
      bot: false,
      can_message: true,
      can_friend: true,
    };
    const html = render("mira");
    expect(
      [...html.matchAll(/<li class="role-chip">.*?<\/span>([^<]+)</g)].map(
        (match) => match[1],
      ),
    ).toEqual(["Moderation", "Stammgäste"]);
    const rows = details(html);
    expect(rows["Rollen"]).toBe("Moderation Stammgäste");
    expect(rows["Konto erstellt"]).toBe("04.03.2025");
  });

  it("shows since when they are friends, and what both share (GEL-102)", () => {
    fixture.user = user("max", "Max");
    fixture.card = {
      ...NOTHING_SHARED,
      id: "mira",
      name: "Mira",
      username: "mira",
      avatar_url: null,
      created_at: "2025-03-04T00:00:00Z",
      deactivated: false,
      bot: false,
      can_message: true,
      can_friend: false,
      friends_since: "2026-11-05T12:00:00Z",
      mutual_servers: {
        items: [{ id: "s1", name: "Wohnzimmer", icon_url: null }],
        more: 0,
      },
      mutual_friends: { items: [], more: 0 },
    };
    const html = render("mira");
    expect(details(html)["Befreundet seit"]).toBe("05.11.2026");
    expect(html).toContain("<h4>Gemeinsame Server</h4>");
    expect(html).not.toContain("Gemeinsame Freunde");
  });

  it("leaves Rollen out for a member without roles", () => {
    fixture.user = user("max", "Max");
    const html = render("ada");
    expect(details(html)).not.toHaveProperty("Rollen");
    expect(html).not.toContain("role-chip");
  });

  it("takes one's own account date from the session", () => {
    fixture.user = user("max", "Max");
    expect(details(render("max"))["Konto erstellt"]).toBe("03.02.2025");
  });

  it("offers Rollen bearbeiten with manage_server, opening the role picker", () => {
    fixture.user = user("max", "Max");
    const html = render("mira", ["manage_server"]);
    expect(html).toMatch(
      /<button[^>]*aria-haspopup="dialog"[^>]*>Rollen bearbeiten<\/button>/,
    );
    const picker = html.match(
      /<div role="dialog" aria-label="Rollen für Mira">(.*?)<\/div><\/div>/,
    )?.[1];
    expect(picker).toContain("Rollen verwalten");
  });

  it("offers no Rollen bearbeiten without manage_server or for the owner", () => {
    fixture.user = user("max", "Max");
    expect(render("mira")).not.toContain("Rollen bearbeiten");
    expect(render("lena", ["manage_server"])).not.toContain(
      "Rollen bearbeiten",
    );
  });

  it("leads those who moderate to the member's messages (GEL-144)", () => {
    fixture.user = user("max", "Max");
    const entry = ">Nachrichten von Mira</button>";
    expect(render("mira", ["manage_messages"])).toContain(entry);
    expect(render("mira", ["moderate_members"])).toContain(entry);
    // Whom one may not remove too: the owner, and oneself.
    expect(render("lena", ["manage_messages"])).toContain(
      ">Nachrichten von Lena</button>",
    );
    expect(render("max", ["manage_messages"])).toContain(
      ">Nachrichten von Max</button>",
    );
    expect(render("mira", ["manage_server", "manage_channels"])).not.toContain(
      "Nachrichten von",
    );
  });

  it("speaks English", () => {
    setLocale("en");
    fixture.user = user("max", "Max");
    fixture.card = {
      ...NOTHING_SHARED,
      id: "mira",
      name: "Mira",
      username: "mira",
      avatar_url: null,
      created_at: "2025-03-04T00:00:00Z",
      deactivated: false,
      bot: false,
      can_message: true,
      can_friend: true,
    };
    const html = render("mira", ["manage_server"]);
    expect(Object.keys(details(html))).toEqual(
      expect.arrayContaining(["Roles", "Account created"]),
    );
    expect(html).toContain(">Edit roles</button>");
  });
});

// GEL-320: the card offers no button the server would refuse.
describe("member profile, what their settings allow", () => {
  afterEach(() => {
    fixture.card = undefined;
  });
  const mira = (allowed: { can_message: boolean; can_friend: boolean }) => ({
    ...NOTHING_SHARED,
    id: "mira",
    name: "Mira",
    username: "mira",
    avatar_url: null,
    created_at: "2025-03-04T00:00:00Z",
    deactivated: false,
    bot: false,
    ...allowed,
  });
  const actions = (html: string) =>
    [
      ...html.matchAll(/<button[^>]*>(?:<svg.*?<\/svg>)?([^<]+)<\/button>/g),
    ].map((m) => m[1]);

  it("offers Nachricht senden only when they may be written to", () => {
    fixture.user = user("max", "Max");
    fixture.card = mira({ can_message: false, can_friend: true });
    expect(actions(render("mira"))).not.toContain("Nachricht senden");
    fixture.card = mira({ can_message: true, can_friend: true });
    expect(actions(render("mira"))).toContain("Nachricht senden");
  });

  it("offers Freund hinzufügen only when they take the request", () => {
    fixture.user = user("max", "Max");
    fixture.card = mira({ can_message: true, can_friend: false });
    expect(actions(render("mira"))).not.toContain("Freund hinzufügen");
    fixture.card = mira({ can_message: true, can_friend: true });
    expect(actions(render("mira"))).toContain("Freund hinzufügen");
  });
});
