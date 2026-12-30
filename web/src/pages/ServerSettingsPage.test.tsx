import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type {
  DirectoryStatus,
  JoinRequest,
  ListingSettings,
} from "../discover/types.ts";
import { setLocale } from "../i18n/locale.ts";

import type {
  Ban,
  Invite,
  Member,
  MemberJoin,
  Permission,
  ServerDetail,
  ServerRole,
  ServerSafety,
} from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  server: null as unknown as ServerDetail,
  directory: undefined as DirectoryStatus | undefined,
  listing: undefined as ListingSettings | undefined,
  requests: [] as JoinRequest[],
  requestCount: undefined as number | undefined,
  user: null as { id: string } | null,
  invites: [] as Invite[],
  joins: undefined as MemberJoin[] | undefined,
  preview: null as { server: string; roles: string[] } | null,
  safety: undefined as ServerSafety | undefined,
  prunable: undefined as number | undefined,
  bans: [] as Ban[],
  hash: "",
}));
// Static markup reads a store's initial state: hand the page the user.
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
// The roles editor finds the signed-in member by this id.
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => fixture.user?.id ?? "",
}));
// Static markup reads a store's initial state: hand the page the preview.
vi.mock("../servers/preview.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/preview.ts")>()),
  usePreview: (serverId: string | undefined) =>
    fixture.preview?.server === serverId ? fixture.preview : null,
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
  Navigate: ({ hash }: { hash: string }) => <i data-navigate={hash} />,
  useBlocker: () => {},
  useCanGoBack: () => false,
  useLocation: ({ select }: { select: (at: unknown) => unknown }) =>
    select({ hash: fixture.hash, state: {}, pathname: "/s/s1/settings" }),
  useNavigate: () => vi.fn(),
  useParams: () => ({ serverId: "s1" }),
  useRouter: () => ({ subscribe: () => () => {} }),
  useRouterState: () => undefined,
}));
vi.mock("../servers/knownChannels.ts", () => ({
  useKnownChannels: () => [],
}));
vi.mock("../servers/queries.ts", () => {
  const mutation = () => ({ isPending: false, mutate: vi.fn() });
  return {
    isPendingId: (id: string) => id.startsWith("tmp:"),
    readServer: vi.fn(),
    useServer: () => ({ data: fixture.server, error: null }),
    useBans: () => ({ data: fixture.bans }),
    useBots: () => ({ data: [], error: null }),
    useBotChange: mutation,
    useWebhooks: () => ({ data: [], error: null }),
    useWebhookChange: mutation,
    useServerStats: () => ({ data: undefined, error: null }),
    useAuditLog: () => ({ data: undefined, isPending: true }),
    useInvites: () => ({ data: fixture.invites }),
    // Like the real query: a disabled one still answers from its cache.
    useMemberJoins: () => ({ data: fixture.joins }),
    useServerSafety: (_serverId: string, enabled: boolean) => ({
      data: enabled ? fixture.safety : undefined,
      error: null,
    }),
    useSaveServerSafety: mutation,
    useServerTemplate: () => ({ data: undefined, error: null }),
    useChangeTemplate: mutation,
    usePrunableCount: () => ({
      data:
        fixture.prunable === undefined
          ? undefined
          : { count: fixture.prunable },
      isError: false,
    }),
    usePruneMembers: mutation,
    useBanMember: mutation,
    useChangeServerEmoji: mutation,
    useBanMembers: mutation,
    useKickMember: mutation,
    useTimeoutMember: mutation,
    useLiftTimeout: mutation,
    useResetNickname: mutation,
    useKickMembers: mutation,
    useRevokeAllInvites: mutation,
    useSetRoleMembers: mutation,
    useCreateRole: mutation,
    useDeleteRole: mutation,
    useDuplicateRole: mutation,
    useDeleteServer: mutation,
    useReorderRoles: mutation,
    useLeaveServer: mutation,
    useRevokeInvite: mutation,
    useServerPicture: mutation,
    useSetMemberRoles: mutation,
    useTransferServer: mutation,
    useUnbanMember: mutation,
    useUpdateRole: mutation,
    useUpdateServer: mutation,
  };
});
vi.mock("../discover/queries.ts", () => {
  const mutation = () => ({ isPending: false, mutate: vi.fn() });
  return {
    useDirectoryStatus: () => ({ data: fixture.directory }),
    useListingSettings: () => ({ data: fixture.listing, error: null }),
    useJoinRequests: () => ({
      data: fixture.requests,
      isPending: false,
      error: null,
    }),
    useOpenJoinRequests: () => fixture.requestCount ?? 0,
    useDeclineJoinRequests: mutation,
    useSaveListingSettings: mutation,
    useAnswerJoinRequest: mutation,
    useDropJoinRequest: () => vi.fn(),
    useJoinListing: mutation,
    useWithdrawRequest: mutation,
  };
});
// Static markup has no window, which the field asks for a colour picker.
vi.mock("../theme/ColorField.tsx", () => ({ ColorField: () => null }));
// Static markup never opens a popover: show the role picker's content.
vi.mock("../components/ui/Popover.tsx", () => ({
  Popover: ({ label, children }: { label: string; children: ReactNode }) => (
    <div role="dialog" aria-label={label}>
      {children}
    </div>
  ),
}));

import {
  serverSettingsHash,
  type ServerSettingsPageId,
} from "./serverSettingsPages.ts";
import { PruneMembersDialog } from "./PruneMembers.tsx";
import { RolesEditor } from "./ServerRoles.tsx";
import { TransferDialog } from "../servers/TransferDialog.tsx";
import { ServerSettingsPage } from "./ServerSettingsPage.tsx";
import {
  fakeMember,
  fakeRole,
  fakeServerDetail,
} from "../servers/fixtures.testing.ts";

const created_at = "2026-09-13T00:00:00Z";
const role = (
  id: string,
  name: string,
  position: number,
  color: ServerRole["color"],
  permissions: Permission[] = [],
): ServerRole =>
  fakeRole(id, name, { color, permissions, position, created_at });
const member = (
  user_id: string,
  name: string,
  role_ids: string[] = [],
): Member =>
  fakeMember(user_id, name, {
    joined_at: created_at,
    role: user_id === "lena" ? "owner" : "member",
    role_ids,
  });
// The server of roles-editor.png and roles-members.png.
const moderation = role("r-mod", "Moderation", 0, "blue", [
  "moderate_members",
  "manage_messages",
  "mention_everyone",
]);
const regulars = role("r-reg", "Stammgäste", 1, "green");
const BASE: Permission[] = [
  "view_channels",
  "send_messages",
  "send_files",
  "add_reactions",
  "embed_links",
  "read_history",
  "join_voice",
  "speak",
  "camera",
  "voice_activity",
  "go_live",
];
const MEMBERS = [
  member("lena", "Lena"),
  member("jonas", "Jonas", ["r-mod", "r-reg"]),
  member("mira", "Mira", ["r-reg"]),
  member("tom", "Tom", ["r-reg"]),
  member("ada", "Ada"),
];

function detail(
  permissions: Permission[],
  overrides: Partial<ServerDetail> = {},
): ServerDetail {
  return fakeServerDetail({
    id: "s1",
    name: "Wohnzimmer",
    owner_id: "lena",
    created_at,
    role: "member",
    permissions,
    ...overrides,
  });
}

function render(node: ReactNode) {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      {node}
    </QueryClientProvider>,
  );
}

/** The page `id` of the server's settings. */
function page(
  id: ServerSettingsPageId | null,
  permissions: ServerDetail["permissions"],
  overrides: Partial<ServerDetail> = {},
) {
  fixture.hash = id ? serverSettingsHash(id) : "";
  fixture.server = detail(permissions, overrides);
  return render(<ServerSettingsPage />);
}
const text = (html: string) =>
  html
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
const title = (html: string) => text(/<h1.*?<\/h1>/.exec(html)?.[0] ?? "");

const withRoles = {
  member_permissions: BASE,
  members: MEMBERS,
  roles: [regulars, moderation],
};

/** The text of each row in the roles list, without its dot and lock. */
const roleRows = (html: string) =>
  [
    ...html.matchAll(
      /<button type="button" class="roles-editor__row"([^>]*)>.*?<span class="roles-editor__name">([^<]*)<\/span>.*?<span class="roles-editor__count">(\d+)<\/span><\/button>/g,
    ),
  ].map((match) => ({
    name: match[2],
    count: Number(match[3]),
    selected: match[1].includes('aria-current="true"'),
  }));
/** Each permission switch: its label, the note under it and the input. */
const switches = (html: string) =>
  [
    ...html.matchAll(
      /<div class="role-permissions__row[^"]*"[^>]*>.*?<label[^>]*>([^<]*)<\/label>(.*?)(<input[^>]*>)/g,
    ),
  ].map((match) => ({
    label: match[1],
    note: text(match[2]!),
    checked: match[3].includes('checked=""'),
    disabled: match[3].includes('disabled=""'),
  }));
const switchOf = (html: string, label: string) =>
  switches(html).find((row) => row.label === label);

afterEach(() => {
  setLocale("de", { persist: false });
  fixture.user = null;
});

describe("the frame", () => {
  it("shows one page under its name, with a way out", () => {
    const html = page("rollen", ["manage_server"]);
    expect(title(html)).toBe("Rollen");
    expect(html).toContain('aria-label="Einstellungen schließen"');
    expect(html).not.toContain("Mitglieder suchen");
  });

  it("without a page in the address goes to the first, or to what waits", () => {
    expect(page(null, ["manage_server"])).toContain(
      'data-navigate="server-settings-auftritt"',
    );
    fixture.requestCount = 2;
    expect(page(null, ["moderate_members"])).toContain(
      'data-navigate="server-settings-offen"',
    );
    fixture.requestCount = undefined;
  });

  it("does not show a page the viewer may not see, and a lone page needs no address", () => {
    expect(page("rollen", ["moderate_members"])).toContain(
      'data-navigate="server-settings-mitglieder"',
    );
    expect(title(page("rollen", []))).toBe("Mitglieder");
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = page("mitglieder", ["manage_server"], withRoles);
    expect(title(html)).toBe("Members");
    expect(html).toContain("Roles for Jonas");
  });
});

describe("roles editor", () => {
  // The owner changes every role, as before the hierarchy (GEL-317).
  beforeEach(() => {
    fixture.user = { id: "lena" };
  });

  it("lists Inhaber, the roles by position and Alle Mitglieder, with counts", () => {
    const html = page("rollen", ["manage_server"], withRoles);
    expect(roleRows(html)).toEqual([
      { name: "Inhaber", count: 1, selected: false },
      { name: "Moderation", count: 1, selected: true },
      { name: "Stammgäste", count: 3, selected: false },
      { name: "Alle Mitglieder", count: 5, selected: false },
    ]);
    expect(html).toMatch(/>Inhaber<\/span><svg[^>]*roles-editor__lock/);
  });

  it("switches what the first custom role adds, and says what everyone may already", () => {
    const html = page("rollen", ["manage_server"], withRoles);
    expect(html).toContain("<h2>Moderation</h2>");
    expect(
      switches(html).map(({ label, checked }) => [label, checked]),
    ).toEqual([
      ["Mitglieder moderieren", true],
      ["Nachrichten löschen", true],
      ["Nachrichten anpinnen", true],
      ["@everyone und @here", true],
      ["Einladen", false],
      ["Kanäle verwalten", false],
      ["Server verwalten", false],
      ["Administrator", false],
    ]);
    // Deleting includes pinning (GEL-116).
    expect(switchOf(html, "Nachrichten anpinnen")).toMatchObject({
      note: "In „Nachrichten löschen“ enthalten",
      disabled: true,
    });
    const said = text(html);
    expect(said).toContain(
      "Kann zusätzlich: Mitglieder moderieren , Nachrichten löschen , @everyone und @here",
    );
    expect(said).toContain(
      "Von „Alle Mitglieder“: Kanäle sehen, Verlauf lesen",
    );
  });

  it("opens on Alle Mitglieder without custom roles, every switch its own", () => {
    const html = page("rollen", ["manage_server"], {
      member_permissions: BASE,
      members: MEMBERS,
    });
    expect(roleRows(html).filter((row) => row.selected)).toEqual([
      { name: "Alle Mitglieder", count: 5, selected: true },
    ]);
    const rows = switches(html);
    expect(rows.filter((row) => row.checked)).toHaveLength(BASE.length);
    expect(rows.some((row) => row.label === "Administrator")).toBe(false);
    expect(rows.every((row) => !row.disabled && row.note === "")).toBe(true);
  });

  it("only says of the owner that every right is there", () => {
    const html = render(
      <RolesEditor
        server={detail(["manage_server"], withRoles)}
        initial="owner"
      />,
    );
    expect(html).toContain("<h2>Inhaber</h2>");
    expect(switches(html)).toEqual([]);
  });

  it("falls back to the first custom role when the chosen one is gone", () => {
    const html = render(
      <RolesEditor
        server={detail(["manage_server"], withRoles)}
        initial="r-deleted"
      />,
    );
    expect(html).toContain("<h2>Moderation</h2>");
  });
});

describe("members", () => {
  beforeEach(() => {
    fixture.user = { id: "lena" };
  });

  it("shows role chips and the role picker, and a badge for the owner alone", () => {
    const html = page(
      "mitglieder",
      ["manage_server", "moderate_members"],
      withRoles,
    );
    expect(html).not.toContain(">Mitglied<");
    const jonas = html.slice(html.indexOf(">Jonas<"), html.indexOf(">Mira<"));
    expect(
      [...jonas.matchAll(/<li class="role-chip">.*?<\/span>([^<]+)</g)].map(
        (match) => match[1],
      ),
    ).toEqual(["Moderation", "Stammgäste"]);
    expect(jonas).toMatch(/<button[^>]*aria-label="Rollen für Jonas"/);
    const lena = html.slice(html.indexOf(">Lena<"), html.indexOf(">Jonas<"));
    expect(lena).toContain("Inhaber");
    expect(lena).not.toContain("Rollen für");
  });

  it("lists the custom roles in the picker, checked where held", () => {
    const html = page("mitglieder", ["manage_server"], withRoles);
    expect(pickerRows(html, "Mira")).toEqual([
      ["Moderation", false, false],
      ["Stammgäste", true, false],
    ]);
  });

  it("says there are no roles yet when the server has none", () => {
    const html = page("mitglieder", ["manage_server"], { members: MEMBERS });
    expect(html).toContain("Noch keine Rollen.");
    expect(html).toContain("Rollen verwalten");
  });

  it("shows chips to every member, but the picker only with manage_server", () => {
    const html = page("mitglieder", ["moderate_members"], withRoles);
    expect(html).toContain('<li class="role-chip">');
    expect(html).not.toContain("Rollen für");
  });

  it("offers search, sort and the role filter with every custom role", () => {
    const html = page("mitglieder", [], withRoles);
    expect(html).toMatch(
      /<input[^>]*type="search"[^>]*aria-label="Mitglieder suchen"/,
    );
    for (const option of [
      "Älteste zuerst",
      "Neueste zuerst",
      "Name A–Z",
      "Alle Rollen",
      "Keine Rolle",
      "Stammgäste",
      "Moderation",
    ])
      expect(html).toContain(`>${option}</option>`);
  });

  it("marks who holds a blocked word, the owner too, for moderators only (GEL-154)", () => {
    const FLAG = "Name enthält ein gesperrtes Wort";
    fixture.safety = {
      mention_limit: 20,
      blocked_name_words: ["spam"],
      wait_minutes: null,
      min_account_age_days: null,
      flagged_members: ["lena", "mira"],
    };
    const row = (html: string, name: string, next: string) =>
      html.slice(html.indexOf(`>${name}<`), html.indexOf(`>${next}<`));
    const html = page("mitglieder", ["moderate_members"], withRoles);
    expect(row(html, "Lena", "Jonas")).toContain(FLAG);
    expect(row(html, "Jonas", "Mira")).not.toContain(FLAG);
    expect(row(html, "Mira", "Tom")).toContain(FLAG);
    expect(page("mitglieder", ["send_messages"], withRoles)).not.toContain(
      FLAG,
    );
    fixture.safety = undefined;
  });
});

/** Each row of a member's role picker: name, checked, fixed. */
const pickerRows = (html: string, name: string) =>
  [
    ...html
      .match(
        new RegExp(
          `<div role="dialog" aria-label="Rollen für ${name}">(.*?)</div></li>`,
        ),
      )![1]!
      .matchAll(
        /<label class="ui-choice-row role-picker__row"><input type="checkbox"([^>]*)>.*?<\/span>([^<]+)<\/span>/g,
      ),
  ].map((match) => [
    match[2],
    match[1].includes('checked=""'),
    match[1].includes('disabled=""'),
  ]);

describe("members: remove inactive members (GEL-126)", () => {
  afterEach(() => {
    fixture.prunable = undefined;
  });

  it("says how many it removes before anything happens", () => {
    fixture.prunable = 3;
    const html = render(
      <PruneMembersDialog serverId="s1" open onClose={() => {}} />,
    );
    const days = [
      ...html.matchAll(
        /<button[^>]*role="radio" aria-checked="(true|false)"[^>]*>([^<]+)</g,
      ),
    ].map((match) => [match[2], match[1] === "true"]);
    expect(days).toEqual([
      ["7 Tage", false],
      ["30 Tage", true],
      ["90 Tage", false],
    ]);
    expect(html).toContain("Das entfernt 3 Mitglieder.");
    expect(html).toMatch(
      /<button type="submit"(?![^>]*disabled)[^>]*>Entfernen</,
    );
  });

  it("removes nothing while counting or when nobody is inactive", () => {
    let html = render(
      <PruneMembersDialog serverId="s1" open onClose={() => {}} />,
    );
    expect(html).toMatch(/<button type="submit"[^>]*disabled[^>]*>Entfernen</);
    fixture.prunable = 0;
    html = render(<PruneMembersDialog serverId="s1" open onClose={() => {}} />);
    expect(html).toContain("Das entfernt 0 Mitglieder.");
    expect(html).toMatch(/<button type="submit"[^>]*disabled[^>]*>Entfernen</);
  });
});

describe("members: the invite filter (GEL-166)", () => {
  beforeEach(() => {
    fixture.joins = ["jonas", "mira", "tom"].map((user_id, index) => ({
      user_id,
      via: "invite" as const,
      invite_code: index === 1 ? "xyz789" : "abc123",
      invited_by: null,
    }));
  });
  afterEach(() => {
    fixture.joins = undefined;
  });

  it("offers a moderator each code once, and a plain member none", () => {
    const html = page("mitglieder", ["moderate_members"], withRoles);
    expect(html).toContain(">Alle Einladungen</option>");
    expect(html.match(/<option value="abc123">/g)).toHaveLength(1);
    expect(html).toContain('<option value="xyz789">xyz789</option>');
    expect(page("mitglieder", [], withRoles)).not.toContain("Einladung");
  });
});

describe("bans: when, by whom and why (GEL-118)", () => {
  const ban = (overrides: Partial<Ban>): Ban => ({
    user_id: "mira",
    name: "Mira",
    avatar_url: null,
    banned_by: "lena",
    banned_at: "2026-09-13T00:00:00Z",
    banned_by_name: "Lena",
    reason: null,
    ...overrides,
  });
  beforeEach(() => {
    fixture.bans = [
      ban({ reason: "Spam im Chat" }),
      ban({
        user_id: "tom",
        name: "Tom",
        banned_by: null,
        banned_by_name: null,
      }),
    ];
  });
  afterEach(() => {
    fixture.bans = [];
  });

  it("shows the date, who banned and the reason given", () => {
    const html = page("sperren", ["moderate_members"]);
    expect(html).toContain(
      'title="Gesperrt von Lena, 13.09.2026">Spam im Chat</span>',
    );
    expect(html).toContain(">Gesperrt von einem gelöschten Konto</span>");
  });
});

describe("role hierarchy (GEL-317)", () => {
  // Kai holds Stammgäste and Helfer: ranked below Admins and Moderation,
  // above Helfer and Gäste, and managing the server only through Helfer.
  const admins = role("r-admin", "Admins", 0, "amber", [
    "manage_server",
    "moderate_members",
  ]);
  const mods = role("r-mod", "Moderation", 1, "blue", [
    "manage_server",
    "manage_messages",
  ]);
  const regs = role("r-reg", "Stammgäste", 2, "green", ["manage_messages"]);
  const helpers = role("r-help", "Helfer", 3, "violet", ["manage_server"]);
  const guests = role("r-guest", "Gäste", 4, "pink", ["send_files"]);
  const ranked = {
    member_permissions: ["send_messages"] as Permission[],
    members: [
      member("lena", "Lena"),
      member("ari", "Ari", ["r-admin"]),
      member("kai", "Kai", ["r-reg", "r-help"]),
      member("mira", "Mira", ["r-guest"]),
      member("ada", "Ada"),
    ],
    roles: [admins, mods, regs, helpers, guests],
  };
  const editor = (initial: string) =>
    render(
      <RolesEditor
        server={detail(["manage_server", "manage_messages"], ranked)}
        initial={initial}
      />,
    );

  beforeEach(() => {
    fixture.user = { id: "kai" };
  });

  it("locks the roles at or above one's own, in the list and in the panel", () => {
    const html = editor("r-mod");
    const locked = [
      ...html.matchAll(
        /<span class="roles-editor__name">([^<]*)<\/span>(<svg[^>]*roles-editor__lock)?/g,
      ),
    ].map((match) => [match[1], Boolean(match[2])]);
    expect(locked).toEqual([
      ["Inhaber", true],
      ["Admins", true],
      ["Moderation", true],
      ["Stammgäste", true],
      ["Helfer", false],
      ["Gäste", false],
      ["Alle Mitglieder", false],
    ]);
    expect(html).toContain("roles-editor__note");
    expect(switches(html).every((row) => row.disabled)).toBe(true);
  });

  it("offers move arrows only on roles below one's own", () => {
    const html = editor("r-help");
    const arrows = [...html.matchAll(/<button[^>]*aria-label="([^"]+)"[^>]*>/g)]
      .filter((match) => match[1].includes("nach "))
      .map((match) => [match[1], match[0].includes('disabled=""')]);
    expect(arrows).toEqual([
      ["„Helfer“ nach oben", true],
      ["„Helfer“ nach unten", false],
      ["„Gäste“ nach oben", false],
      ["„Gäste“ nach unten", true],
    ]);
  });

  it("disables switching on a right one lacks, saying so", () => {
    const notHeld = "Hast du selbst nicht";
    let html = editor("r-guest");
    expect(switchOf(html, "Mitglieder moderieren")).toEqual({
      label: "Mitglieder moderieren",
      note: notHeld,
      checked: false,
      disabled: true,
    });
    expect(switchOf(html, "Nachrichten löschen")).toMatchObject({
      note: "",
      disabled: false,
    });
    // Switching off a right one lacks is fine.
    expect(switchOf(html, "Dateien senden")).toMatchObject({
      checked: true,
      disabled: false,
    });
    html = editor("base");
    expect(switchOf(html, "Mitglieder moderieren")).toMatchObject({
      note: notHeld,
      disabled: true,
    });
    expect(switchOf(html, "Server verwalten")).toMatchObject({
      note: "",
      disabled: false,
    });
  });

  it("keeps one's own Server verwalten", () => {
    expect(switchOf(editor("r-help"), "Server verwalten")).toEqual({
      label: "Server verwalten",
      note: "Du würdest dir „Server verwalten“ selbst wegnehmen.",
      checked: true,
      disabled: true,
    });
  });

  it("leaves the owner every switch", () => {
    fixture.user = { id: "lena" };
    const html = editor("r-admin");
    expect(html).not.toContain("roles-editor__note");
    expect(switches(html).every((row) => !row.disabled)).toBe(true);
  });

  it("offers in the picker only roles one may assign, and fixes the rest", () => {
    const html = page(
      "mitglieder",
      ["manage_server", "manage_messages"],
      ranked,
    );
    // Gäste has a right Kai lacks; Admins and Moderation rank above.
    expect(pickerRows(html, "Ada")).toEqual([["Helfer", false, false]]);
    expect(pickerRows(html, "Ari")).toEqual([
      ["Admins", true, true],
      ["Helfer", false, false],
    ]);
    expect(pickerRows(html, "Mira")).toEqual([
      ["Helfer", false, false],
      ["Gäste", true, false],
    ]);
    // Kai's own Stammgäste is not below Kai; Helfer is Kai's manage_server.
    expect(pickerRows(html, "Kai")).toEqual([
      ["Stammgäste", true, true],
      ["Helfer", true, true],
    ]);
  });

  it("hides kick and ban for members ranked at or above oneself", () => {
    const html = page(
      "mitglieder",
      ["manage_server", "moderate_members"],
      ranked,
    );
    const menus = [
      ...html.matchAll(/<button[^>]*aria-label="Aktionen für ([^"]+)"/g),
    ].map((match) => match[1]);
    expect(menus).toEqual(["Mira", "Ada"]);
    // Rows without a menu keep its column.
    expect(html.match(/server-settings-row__menu-slot/g)).toHaveLength(3);
  });
});

describe("invites", () => {
  afterEach(() => {
    fixture.invites = [];
  });

  const jonasLink: Invite = {
    code: "abcdefghjkmn",
    server_id: "s1",
    created_by: "jonas",
    created_at: "2026-12-01T12:00:00Z",
    expires_at: null,
    max_uses: null,
    uses: 2,
    creator_name: "Jonas",
    creator_avatar_url: null,
    role_ids: [],
    admits_directly: false,
  };

  it("names who made each link, how often it was used and when it ends", () => {
    fixture.invites = [jonasLink];
    expect(text(page("einladungen", ["manage_server"]))).toContain(
      "Link von Jonas 2-mal benutzt, läuft nie ab",
    );
  });

  it("shows the roles a link gives (GEL-127)", () => {
    const [first] = withRoles.roles;
    fixture.invites = [{ ...jonasLink, role_ids: [first!.id, "deleted"] }];
    const html = page("einladungen", ["manage_server"], withRoles);
    expect(html.match(/class="role-chip"/g)).toHaveLength(1);
    expect(html).toContain(first!.name);
  });

  it("offers the approval to the owner, and says which links go without (GEL-153)", () => {
    const setting = "Beitritt nur mit Freigabe";
    const direct = "Direkter Beitritt";
    fixture.invites = [{ ...jonasLink, admits_directly: true }];
    const owner = page("einladungen", [], {
      role: "owner",
      join_approval: true,
    });
    expect(owner).toContain(setting);
    expect(owner).toContain(direct);
    // Off, every link lets people in: nothing to tell apart.
    const off = page("einladungen", [], {
      role: "owner",
      join_approval: false,
    });
    expect(off).toContain(setting);
    expect(off).not.toContain(direct);
    expect(
      page("einladungen", ["manage_server"], { join_approval: true }),
    ).not.toContain(setting);
  });
});

describe("the directory", () => {
  const LANGUAGES = [
    { code: "de", name: "Deutsch", listings: 3 },
    { code: "en", name: "English", listings: 1 },
  ];
  const listing = (overrides: Partial<ListingSettings> = {}) => ({
    listed: true,
    description: "Gemütliche Abende mit Freunden.",
    language: "de",
    topic: "gaming",
    join_mode: "request" as const,
    request_prompt: null,
    message_required: false,
    delisted: false,
    delisting: null,
    listed_at: created_at,
    tag: null,
    tag_emoji: null,
    ...overrides,
  });
  const owner = () =>
    page("verzeichnis", [], {
      role: "owner",
      members: MEMBERS,
      description: fixture.listing?.description ?? "",
    });

  beforeEach(() => {
    fixture.directory = { enabled: true, languages: LANGUAGES, topics: [] };
    fixture.listing = listing();
  });
  afterEach(() => {
    fixture.directory = undefined;
  });

  // GEL-219: the page stayed away, and nobody knew why.
  it("says so where the instance switched it off", () => {
    fixture.directory = { enabled: false, languages: [], topics: [] };
    const html = owner();
    expect(title(html)).toBe("Verzeichnis");
    expect(html).toContain("ausgeschaltet");
    expect(html).not.toContain("Im Verzeichnis zeigen");
  });

  it("previews the row as Entdecken shows it, without working buttons", () => {
    const html = owner();
    expect(html).toMatch(
      /<ul[^>]*class="discover-list"[^>]*inert=""|<ul[^>]*inert=""[^>]*class="discover-list"/,
    );
    expect(text(html)).toMatch(
      /Wo Wohnzimmer Gemütliche Abende mit Freunden\. Deutsch, .*5 Mitglieder Beitritt anfragen/,
    );
    expect(html).not.toContain("Weitere Aktionen für Wohnzimmer");
  });

  it("tells the owner why the operator took the server out, and whom to ask (GEL-176)", () => {
    fixture.listing = listing({
      delisted: true,
      delisting: {
        reason: "Beschreibung passt nicht",
        until: null,
        contact: "https://example.org/kontakt",
      },
    });
    const html = owner();
    expect(html).toContain('<a href="https://example.org/kontakt"');
    const body = text(html);
    expect(body).toContain("Grund: Beschreibung passt nicht");
    expect(body).not.toContain("Bis ");
  });
});

describe("Offen: requests to join (GEL-121, GEL-146)", () => {
  const kai: JoinRequest = {
    user_id: "kai",
    name: "Kai",
    avatar_url: null,
    message: "Ich bin Jonas’ Bruder.",
    created_at,
    invite: null,
  };

  it("answers each with Annehmen or Ablehnen, naming whose it is", () => {
    fixture.requests = [kai];
    const html = page("offen", ["moderate_members"], { members: MEMBERS });
    expect(text(html)).toMatch(
      /Kai .*Ich bin Jonas’ Bruder\. Annehmen Ablehnen/,
    );
    const id = html.match(/<span id="([^"]+)">Kai<\/span>/)?.[1];
    expect(
      html.match(new RegExp(`aria-describedby="${id}"`, "g")),
    ).toHaveLength(2);
    fixture.requests = [];
    expect(page("offen", ["moderate_members"])).toContain(
      "Keine offenen Anfragen.",
    );
  });

  it("shows whoever only deletes messages the reports alone", () => {
    const html = page("offen", ["manage_messages"]);
    expect(html).toContain("Gemeldete Nachrichten");
    expect(html).not.toContain("Beitrittsanfragen");
  });
});

describe("Weitergeben oder löschen", () => {
  beforeEach(() => {
    fixture.user = { id: "lena" };
  });
  const transfer = (html: string) =>
    /<button([^>]*)>Übergeben…<\/button>/.exec(html)?.[1];

  it("hands the server on above deleting it", () => {
    const html = page("weitergeben", [], { role: "owner", members: MEMBERS });
    expect(transfer(html)).not.toContain("disabled");
    expect(html.indexOf("Server übergeben")).toBeLessThan(
      html.indexOf("Server löschen"),
    );
  });

  it("is disabled with no other member, and says to invite someone", () => {
    const html = page("weitergeben", [], {
      role: "owner",
      members: [MEMBERS[0]!],
    });
    expect(transfer(html)).toContain('disabled=""');
    expect(html).toContain("Lade zuerst jemanden ein");
  });

  it("asks for the new owner with nobody chosen yet", () => {
    const html = render(
      <TransferDialog
        server={detail([], { role: "owner", members: MEMBERS })}
        open
        onClose={() => {}}
      />,
    );
    expect(html).toContain("Neuer Inhaber");
    expect(html).toMatch(/<button type="submit"[^>]*disabled[^>]*>Übergeben</);
  });
});
