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
  useBlocker: () => {},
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
// Static markup never opens a popover: show the role picker's content.
vi.mock("../components/ui/Popover.tsx", () => ({
  Popover: ({ label, children }: { label: string; children: ReactNode }) => (
    <div role="dialog" aria-label={label}>
      {children}
    </div>
  ),
}));

import {
  dangerRows,
  serverSettingsSections,
  transferCandidates,
} from "./serverSettingsSections.ts";
import { PruneMembersDialog } from "./PruneMembers.tsx";
import { RolesEditor } from "./ServerRoles.tsx";
import { TransferDialog } from "../servers/TransferDialog.tsx";
import { ServerSettingsPage } from "./ServerSettingsPage.tsx";

const created_at = "2026-09-13T00:00:00Z";
const role = (
  id: string,
  name: string,
  position: number,
  color: ServerRole["color"],
  permissions: Permission[] = [],
): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color,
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
  return {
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
    categories: [],
    channels: [],
    members: [],
    roles: [],
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    rules: null,
    ...overrides,
  };
}

function render(node: ReactNode) {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      {node}
    </QueryClientProvider>,
  );
}

function page(
  permissions: ServerDetail["permissions"],
  overrides: Partial<ServerDetail> = {},
) {
  fixture.server = detail(permissions, overrides);
  return render(<ServerSettingsPage />);
}

const withRoles = {
  member_permissions: BASE,
  members: MEMBERS,
  roles: [regulars, moderation],
};

const marked = (html: string) =>
  [...html.matchAll(/<a [^>]*aria-current="location"[^>]*>([^<]*)</g)].map(
    (match) => match[1],
  );
const anchors = (html: string) =>
  [...html.matchAll(/<a href="#server-settings-[^"]*"[^>]*>([^<]*)</g)].map(
    (match) => match[1],
  );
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
/** Each switch row of the panel: its label, the note and the input. */
const switches = (html: string) =>
  [
    ...html.matchAll(
      /<label class="[^"]*roles-permission">.*?<span class="ui-choice-text">([^<]*)<small>.*?<\/span>(.*?)(<input[^>]*>)<\/label>/g,
    ),
  ].map((match) => ({
    label: match[1],
    note: match[2].replace(/<[^>]+>/g, ""),
    checked: match[3].includes('checked=""'),
    disabled: match[3].includes('disabled=""'),
  }));

describe("server settings sections", () => {
  const sections = (permissions: Permission[], owner = false) =>
    serverSettingsSections(
      { role: owner ? "owner" : "member", permissions, members: [] },
      undefined,
    );

  it("follow manage_server and moderate_members", () => {
    expect(sections(["manage_server", "moderate_members"])).toEqual([
      "allgemein",
      "regeln",
      "emojis",
      "rollen",
      "einladungen",
      "sicherheit",
      "gemeldet",
      "mitglieder",
      "sperren",
      "protokoll",
      "gefahrenzone",
    ]);
    // The ban list needs moderate_members, as unbanning does; the audit
    // log either (GEL-140).
    expect(sections(["manage_server"])).toEqual([
      "allgemein",
      "regeln",
      "emojis",
      "rollen",
      "einladungen",
      "sicherheit",
      "mitglieder",
      "protokoll",
      "gefahrenzone",
    ]);
    expect(sections(["moderate_members"])).toEqual([
      "emojis",
      "gemeldet",
      "mitglieder",
      "sperren",
      "protokoll",
      "gefahrenzone",
    ]);
    expect(sections(["send_messages"])).toEqual([
      "emojis",
      "mitglieder",
      "gefahrenzone",
    ]);
    // The statistics need manage_server, and a v0.31 server has none
    // (GEL-288, remove in v0.33): the lists above.
    const stats = (permissions: Permission[]) =>
      serverSettingsSections(
        {
          role: "member",
          permissions,
          members: [],
          stats_since: "2026-12-21T00:00:00Z",
        },
        undefined,
      );
    expect(stats(["manage_server"]).slice(-4)).toEqual([
      "statistik",
      "mitglieder",
      "protokoll",
      "gefahrenzone",
    ]);
    expect(stats(["moderate_members"])).not.toContain("statistik");
    // The bots need manage_server and a server whose members say whether
    // they are one: a v0.31 server's do not (GEL-292).
    const bots = (permissions: Permission[], bot?: boolean) =>
      serverSettingsSections(
        {
          role: "member",
          permissions,
          members: [{ user_id: "a", bot } as Member],
        },
        undefined,
      );
    expect(bots(["manage_server"], false).slice(3, 6)).toEqual([
      "rollen",
      "bots",
      "einladungen",
    ]);
    expect(bots(["manage_server"])).not.toContain("bots");
    expect(bots(["moderate_members"], false)).not.toContain("bots");
    // Integrationen needs manage_server and a server with webhooks: a v0.31
    // server has none (GEL-337, remove in v0.33).
    const webhooks = (permissions: Permission[], webhooks?: boolean) =>
      serverSettingsSections(
        { role: "member", permissions, members: [], webhooks },
        undefined,
      );
    expect(webhooks(["manage_server"], true).slice(3, 6)).toEqual([
      "rollen",
      "integrationen",
      "einladungen",
    ]);
    expect(webhooks(["manage_server"])).not.toContain("integrationen");
    expect(webhooks(["moderate_members"], true)).not.toContain("integrationen");
    // The template link is the owner's alone (GEL-142).
    expect(sections([], true)).toEqual([
      "allgemein",
      "regeln",
      "emojis",
      "rollen",
      "einladungen",
      "sicherheit",
      "vorlagen",
      "gemeldet",
      "mitglieder",
      "sperren",
      "protokoll",
      "gefahrenzone",
    ]);
  });

  it("show in the anchor row, with Rollen where Rechte was", () => {
    expect(anchors(page(["manage_server", "moderate_members"]))).toEqual([
      "Allgemein",
      "Regeln",
      "Emoji",
      "Rollen",
      "Einladungen",
      "Sicherheit",
      "Gemeldete Nachrichten",
      "Mitglieder",
      "Sperren",
      "Audit-Log",
      "Gefahrenzone",
    ]);
    expect(anchors(page(["moderate_members"]))).toEqual([
      "Emoji",
      "Gemeldete Nachrichten",
      "Mitglieder",
      "Sperren",
      "Audit-Log",
      "Gefahrenzone",
    ]);
  });

  // GEL-136: flags go to whoever may act on a message or its author.
  it("show Gemeldete Nachrichten only to flag moderators", () => {
    expect(sections(["manage_messages"])).toContain("gemeldet");
    expect(sections(["moderate_members"])).toContain("gemeldet");
    expect(sections([], true)).toContain("gemeldet");
    expect(sections(["manage_server", "send_messages"])).not.toContain(
      "gemeldet",
    );
    expect(anchors(page(["manage_messages"]))).toEqual([
      "Emoji",
      "Gemeldete Nachrichten",
      "Mitglieder",
      "Gefahrenzone",
    ]);
    expect(anchors(page(["send_messages"]))).not.toContain(
      "Gemeldete Nachrichten",
    );
  });
});

describe("server settings page", () => {
  it("offers a way out next to the title", () => {
    const header =
      /<header class="lr-channel-header settings-header">.*?<\/header>/.exec(
        page(["manage_server"]),
      )?.[0];
    expect(header).toContain('aria-label="Einstellungen schließen"');
  });

  it("marks the first section in the anchor row, and only that one", () => {
    expect(marked(page(["manage_server"]))).toEqual(["Allgemein"]);
    // Members without manage_server start at Emoji.
    expect(marked(page([]))).toEqual(["Emoji"]);
  });

  it("says what applies at once and what waits for Speichern", () => {
    const html = page(["manage_server"]);
    expect(html).toContain(
      "Bild und Banner gelten sofort, Namen, Beschreibung und Willkommenstext übernimmst du mit Speichern.",
    );
    expect(html).toContain(
      "Eine Rolle bündelt Rechte. Wer mehrere Rollen hat, bekommt die Rechte aller zusammen.",
    );
  });

  it("offers no Gefahrenzone during a role preview (GEL-110)", () => {
    fixture.user = { id: "lena" };
    try {
      expect(page([])).toContain("Server verlassen");
      fixture.preview = { server: "s1", roles: [] };
      const html = page([]);
      expect(anchors(html)).toEqual(["Emoji", "Mitglieder"]);
      expect(html).not.toContain("Server verlassen");
    } finally {
      fixture.user = null;
      fixture.preview = null;
    }
  });

  it("tells why Speichern waits while the name is unchanged", () => {
    const html = page(["manage_server"]);
    const hint = html.match(/<span id="([^"]+)"[^>]*>Keine Änderungen\.</);
    expect(hint).not.toBeNull();
    expect(html).toMatch(
      new RegExp(`<button[^>]*aria-describedby="${hint?.[1]}"[^>]*>Speichern`),
    );
  });
});

describe("roles editor", () => {
  // The owner changes every role, as before the hierarchy (GEL-317).
  beforeEach(() => {
    fixture.user = { id: "lena" };
  });
  afterEach(() => {
    fixture.user = null;
  });

  it("lists Inhaber, the roles by position and Alle Mitglieder, with counts", () => {
    const html = page(["manage_server"], withRoles);
    expect(roleRows(html)).toEqual([
      { name: "Inhaber", count: 1, selected: false },
      { name: "Moderation", count: 1, selected: true },
      { name: "Stammgäste", count: 3, selected: false },
      { name: "Alle Mitglieder", count: 5, selected: false },
    ]);
    expect(html).toMatch(/>Inhaber<\/span><svg[^>]*roles-editor__lock/);
    expect(html).toMatch(/<button[^>]*>.*Neue Rolle<\/button>/);
  });

  it("edits the first custom role: name, colour and the nineteen switches", () => {
    const html = page(["manage_server"], withRoles);
    expect(html).toContain("<h3>Moderation</h3>");
    expect(html).toMatch(/<button[^>]*>Rolle löschen<\/button>/);
    expect(html).toMatch(
      /<input[^>]*id="role-name-r-mod"[^>]*maxLength="32"[^>]*value="Moderation"/,
    );
    const swatches = [
      ...html.matchAll(/<input type="radio"[^>]*aria-label="([^"]+)"[^>]*>/g),
    ].map((match) => [match[1], match[0].includes('checked=""')]);
    expect(swatches).toEqual([
      ["Bernstein", false],
      ["Blau", true],
      ["Grün", false],
      ["Rosa", false],
      ["Violett", false],
      ["Koralle", false],
      ["Rot", false],
      ["Gelb", false],
      ["Limette", false],
      ["Türkis", false],
      ["Indigo", false],
      ["Fuchsie", false],
      ["Keine Farbe", false],
    ]);
    // "In der Mitgliederliste getrennt anzeigen" (GEL-321), off.
    expect(html).toMatch(
      /<label class="[^"]*roles-hoist"><span class="ui-choice-text">In der Mitgliederliste getrennt anzeigen<small>[^<]*<\/small><\/span><input type="checkbox" role="switch" class="ui-switch"\/><\/label>/,
    );
    const via = "über „Alle Mitglieder“";
    expect(switches(html)).toEqual([
      { label: "Administrator", note: "", checked: false, disabled: false },
      { label: "Kanäle sehen", note: via, checked: true, disabled: true },
      { label: "Server verwalten", note: "", checked: false, disabled: false },
      {
        label: "Mitglieder moderieren",
        note: "",
        checked: true,
        disabled: false,
      },
      { label: "Einladen", note: "", checked: false, disabled: false },
      { label: "Kanäle verwalten", note: "", checked: false, disabled: false },
      {
        label: "Nachrichten löschen",
        note: "",
        checked: true,
        disabled: false,
      },
      {
        label: "Nachrichten anpinnen",
        note: "",
        checked: false,
        disabled: false,
      },
      {
        label: "@everyone und @here",
        note: "",
        checked: true,
        disabled: false,
      },
      {
        label: "Nachrichten schreiben",
        note: via,
        checked: true,
        disabled: true,
      },
      { label: "Dateien senden", note: via, checked: true, disabled: true },
      { label: "Reagieren", note: via, checked: true, disabled: true },
      { label: "Link-Vorschauen", note: via, checked: true, disabled: true },
      { label: "Verlauf lesen", note: via, checked: true, disabled: true },
      {
        label: "Sprachkanälen beitreten",
        note: via,
        checked: true,
        disabled: true,
      },
      { label: "Sprechen", note: via, checked: true, disabled: true },
      { label: "Kamera", note: via, checked: true, disabled: true },
      { label: "Sprachaktivität", note: via, checked: true, disabled: true },
      { label: "Live gehen", note: via, checked: true, disabled: true },
    ]);
  });

  it("lists speaking, the camera and voice activity with their hints (GEL-84)", () => {
    const html = page(["manage_server"], {
      member_permissions: BASE,
      members: MEMBERS,
    });
    const rows = [
      ...html.matchAll(
        /<label class="[^"]*roles-permission">.*?<span class="ui-choice-text">([^<]*)<small>([^<]*)<\/small>/g,
      ),
    ].map((match) => [match[1], match[2]]);
    const at = rows.findIndex(([label]) => label === "Sprachkanälen beitreten");
    expect(rows.slice(at, at + 5)).toEqual([
      ["Sprachkanälen beitreten", "Sprachkanälen beitreten und dort zuhören."],
      [
        "Sprechen",
        "Im Sprachkanal sprechen. Ohne diese Berechtigung hören Mitglieder nur zu.",
      ],
      ["Kamera", "Im Sprachkanal die Kamera einschalten."],
      [
        "Sprachaktivität",
        "Das Mikrofon öffnet sich, sobald man spricht. Ohne diese Berechtigung gilt in diesem Server nur Push-to-Talk.",
      ],
      [
        "Live gehen",
        "Im Sprachkanal einen Bildschirm oder ein Fenster für alle dort zeigen.",
      ],
    ]);
  });

  it("opens on Alle Mitglieder without custom roles: no name, colour or delete", () => {
    const html = page(["manage_server"], {
      member_permissions: BASE,
      members: MEMBERS,
    });
    expect(roleRows(html).filter((row) => row.selected)).toEqual([
      { name: "Alle Mitglieder", count: 5, selected: true },
    ]);
    expect(html).toContain("<h3>Alle Mitglieder</h3>");
    expect(html).not.toContain("Rolle löschen");
    // Allgemein has radios of its own (GEL-203); the roles editor none.
    expect(
      html.slice(
        html.indexOf('id="server-settings-rollen"'),
        html.indexOf('id="server-settings-einladungen"'),
      ),
    ).not.toContain('type="radio"');
    expect(html).not.toContain('id="role-name-');
    const rows = switches(html);
    expect(rows.map((row) => row.checked)).toEqual([
      true,
      false,
      false,
      false,
      false,
      false,
      false,
      false,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
      true,
    ]);
    expect(rows.every((row) => !row.disabled && row.note === "")).toBe(true);
  });

  it("shows the owner read-only, with every switch on", () => {
    const html = render(
      <RolesEditor
        server={detail(["manage_server"], withRoles)}
        initial="owner"
      />,
    );
    expect(html).toContain("<h3>Inhaber</h3>");
    expect(html).toContain(
      "Der Inhaber hat immer alle Rechte und sieht jeden Kanal.",
    );
    expect(html).not.toContain("Rolle löschen");
    const rows = switches(html);
    expect(rows).toHaveLength(19);
    expect(rows.every((row) => row.checked && row.disabled)).toBe(true);
  });

  it("falls back to the first custom role when the chosen one is gone", () => {
    const html = render(
      <RolesEditor
        server={detail(["manage_server"], withRoles)}
        initial="r-deleted"
      />,
    );
    expect(roleRows(html).filter((row) => row.selected)).toEqual([
      { name: "Moderation", count: 1, selected: true },
    ]);
    expect(html).toContain("<h3>Moderation</h3>");
  });
});

describe("members section", () => {
  // The owner changes every role, as before the hierarchy (GEL-317).
  beforeEach(() => {
    fixture.user = { id: "lena" };
  });
  afterEach(() => {
    fixture.user = null;
  });

  it("shows role chips, the role picker and no Mitglied badge", () => {
    const html = page(["manage_server", "moderate_members"], withRoles);
    expect(html).toContain(
      "Hier vergibst du Rollen. Was eine Rolle darf, stellst du unter „Rollen“ ein.",
    );
    expect(html).not.toContain(">Mitglied<");
    const jonas = html.slice(html.indexOf(">Jonas<"), html.indexOf(">Mira<"));
    expect(
      [...jonas.matchAll(/<li class="role-chip">.*?<\/span>([^<]+)</g)].map(
        (match) => match[1],
      ),
    ).toEqual(["Moderation", "Stammgäste"]);
    expect(jonas).toMatch(/<button[^>]*aria-label="Rollen für Jonas"/);
    // The owner keeps the badge and gets no picker.
    const lena = html.slice(html.indexOf(">Lena<"), html.indexOf(">Jonas<"));
    expect(lena).toContain("Inhaber");
    expect(lena).not.toContain("Rollen für");
  });

  it("lists the custom roles in the picker, checked where held", () => {
    const html = page(["manage_server"], withRoles);
    const picker = html.match(
      /<div role="dialog" aria-label="Rollen für Mira">(.*?)<\/div><\/li>/,
    )?.[1];
    expect(picker).toBeDefined();
    const rows = [
      ...picker!.matchAll(
        /<label class="ui-choice-row role-picker__row"><input type="checkbox"([^>]*)>.*?<\/span>([^<]+)<\/span>/g,
      ),
    ].map((match) => [match[2], match[1].includes('checked=""')]);
    expect(rows).toEqual([
      ["Moderation", false],
      ["Stammgäste", true],
    ]);
    expect(picker).toContain("Rollen verwalten");
    expect(picker).not.toContain("Noch keine Rollen.");
  });

  it("says there are no roles yet when the server has none", () => {
    const html = page(["manage_server"], { members: MEMBERS });
    expect(html).toContain("Noch keine Rollen.");
    expect(html).toContain("Rollen verwalten");
  });

  it("shows chips to every member, but the picker only with manage_server", () => {
    const html = page(["moderate_members"], withRoles);
    expect(html).toContain('<li class="role-chip">');
    expect(html).not.toContain("Rollen für");
    expect(html).not.toContain("Hier vergibst du Rollen.");
  });
});

describe("members: remove inactive members (GEL-126)", () => {
  afterEach(() => {
    fixture.prunable = undefined;
  });

  it("offers it only to members who moderate", () => {
    expect(page(["moderate_members"], withRoles)).toContain(
      "Inaktive Mitglieder entfernen…",
    );
    expect(page(["manage_server"], withRoles)).not.toContain(
      "Inaktive Mitglieder entfernen…",
    );
  });

  it("says how many it removes before anything happens", () => {
    fixture.prunable = 3;
    const html = render(
      <PruneMembersDialog serverId="s1" open onClose={() => {}} />,
    );
    expect(html).toContain(">Inaktive Mitglieder entfernen</h2>");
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
    expect(html).toMatch(
      /<input type="checkbox"(?![^>]*checked)[^>]*>.*?Mitglieder mit Rollen einbeziehen/,
    );
    expect(html).toContain('aria-live="polite">Das entfernt 3 Mitglieder.</p>');
    expect(html).toMatch(
      /<button type="submit"(?![^>]*disabled)[^>]*>Entfernen</,
    );
  });

  it("removes nothing while counting or when nobody is inactive", () => {
    let html = render(
      <PruneMembersDialog serverId="s1" open onClose={() => {}} />,
    );
    expect(html).toContain("Wird gezählt…");
    expect(html).toMatch(/<button type="submit"[^>]*disabled[^>]*>Entfernen</);
    fixture.prunable = 0;
    html = render(<PruneMembersDialog serverId="s1" open onClose={() => {}} />);
    expect(html).toContain("Das entfernt 0 Mitglieder.");
    expect(html).toMatch(/<button type="submit"[^>]*disabled[^>]*>Entfernen</);
  });
});

describe("members: when and how each joined (GEL-166)", () => {
  const JOINS: MemberJoin[] = [
    { user_id: "lena", via: "created", invite_code: null, invited_by: null },
    {
      user_id: "jonas",
      via: "invite",
      invite_code: "abc123",
      invited_by: { id: "lena", name: "Lena" },
    },
    { user_id: "mira", via: "invite", invite_code: "xyz789", invited_by: null },
    { user_id: "tom", via: "directory", invite_code: null, invited_by: null },
  ];
  beforeEach(() => {
    fixture.joins = JOINS;
  });
  afterEach(() => {
    fixture.joins = undefined;
  });
  /** The row's line under the name, tags stripped. */
  const line = (html: string, name: string) =>
    new RegExp(`>${name}</span><span class="settings-hint">(.*?)</span></div>`)
      .exec(html)?.[1]
      .replace(/<[^>]+>/g, "");

  it("shows a moderator the join date and how each member joined", () => {
    const html = page(["moderate_members"], withRoles);
    expect(line(html, "Lena")).toBe(
      "Beigetreten am 13.09.2026 · Hat den Server erstellt",
    );
    expect(line(html, "Jonas")).toBe(
      "Beigetreten am 13.09.2026 · Einladung abc123 von Lena",
    );
    expect(line(html, "Mira")).toBe(
      "Beigetreten am 13.09.2026 · Einladung xyz789",
    );
    expect(line(html, "Tom")).toBe("Beigetreten am 13.09.2026 · Verzeichnis");
    // Not in the list: joined before sources were kept.
    expect(line(html, "Ada")).toBe("Beigetreten am 13.09.2026 · Unbekannt");
    // The date is a tab stop for its exact time.
    expect(html).toMatch(/<time dateTime="2026-09-13T00:00:00Z" tabindex="0"/);
  });

  it("offers a moderator the invite filter with each code once", () => {
    const html = page(["moderate_members"], withRoles);
    expect(html).toContain(">Alle Einladungen</option>");
    expect(html).toContain('<option value="abc123">abc123</option>');
    expect(html).toContain('<option value="xyz789">xyz789</option>');
  });

  it("shows a plain member only the join date, and no invite filter", () => {
    const html = page([], withRoles);
    expect(line(html, "Jonas")).toBe("Beigetreten am 13.09.2026");
    expect(line(html, "Ada")).toBe("Beigetreten am 13.09.2026");
    expect(html).not.toContain("Einladung");
    expect(html).not.toContain("Unbekannt");
  });

  it("offers search, sort and the role filter with every custom role", () => {
    const html = page([], withRoles);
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

  it("speaks English", () => {
    setLocale("en", { persist: false });
    try {
      const html = page(["moderate_members"], withRoles);
      expect(line(html, "Jonas")).toBe(
        "Joined 13 Sept 2026 · Invite abc123 by Lena",
      );
    } finally {
      setLocale("de", { persist: false });
    }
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
  /** The row's lines under the name, tags stripped. */
  const lines = (html: string, name: string) =>
    [
      ...(new RegExp(
        `>${name}</span>((?:<span class="settings-hint[^"]*">.*?</span>)+)</div>`,
      )
        .exec(html)?.[1]
        .matchAll(/<span class="settings-hint[^"]*">(.*?)<\/span>/g) ?? []),
    ].map((match) => match[1].replace(/<[^>]+>/g, ""));

  it("shows the date, who banned and the reason given", () => {
    const html = page(["moderate_members"]);
    expect(lines(html, "Mira")).toEqual([
      "13.09.2026 · Gesperrt von Lena",
      "Grund: Spam im Chat",
    ]);
    expect(html).toContain('<time dateTime="2026-09-13T00:00:00Z">');
  });

  it("names a deleted issuer's account as such, without a reason line", () => {
    expect(lines(page(["moderate_members"]), "Tom")).toEqual([
      "13.09.2026 · Gesperrt von einem gelöschten Konto",
    ]);
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    try {
      const html = page(["moderate_members"]);
      expect(lines(html, "Mira")).toEqual([
        "13 Sept 2026 · Banned by Lena",
        "Reason: Spam im Chat",
      ]);
      expect(lines(html, "Tom")).toEqual([
        "13 Sept 2026 · Banned by a deleted account",
      ]);
    } finally {
      setLocale("de", { persist: false });
    }
  });
});

describe("server settings title (GEL-166)", () => {
  const title = (html: string) =>
    /<h1>(.*?)<\/h1>/.exec(html)?.[1].replace(/<[^>]+>/g, "");

  it("says Mitglieder, as the server menu does, without manage_server", () => {
    expect(title(page(["moderate_members"]))).toBe("Mitglieder · Wohnzimmer");
    expect(title(page([]))).toBe("Mitglieder · Wohnzimmer");
  });

  it("stays Servereinstellungen with manage_server", () => {
    expect(title(page(["manage_server"]))).toBe(
      "Servereinstellungen · Wohnzimmer",
    );
  });
});

describe("Sicherheit (GEL-154)", () => {
  const FLAG = "Name enthält ein gesperrtes Wort";
  beforeEach(() => {
    fixture.user = { id: "lena" };
    fixture.safety = {
      mention_limit: 20,
      blocked_name_words: ["spam", "bot"],
      wait_minutes: null,
      min_account_age_days: null,
      flagged_members: ["lena", "mira"],
    };
  });
  afterEach(() => {
    fixture.user = null;
    fixture.safety = undefined;
  });
  /** The member's row, from their name to the next one's. */
  const row = (html: string, name: string, next: string) =>
    html.slice(html.indexOf(`>${name}<`), html.indexOf(`>${next}<`));

  it("shows the saved limit and words, one a line, with what they do", () => {
    const html = page(["manage_server"], withRoles);
    const section = html.slice(
      html.indexOf('id="server-settings-sicherheit"'),
      html.indexOf('id="server-settings-mitglieder"'),
    );
    expect(section).toMatch(
      /<label[^>]*>Erwähnungen pro Nachricht<\/label><input[^>]*inputMode="numeric"[^>]*value="20"/,
    );
    expect(section).toContain(
      "Leer lassen für kein Limit. 5 bis 100. Mitglieder mit „Server verwalten“ oder „Mitglieder moderieren“ sind ausgenommen.",
    );
    expect(section).toMatch(
      /<label[^>]*>Gesperrte Wörter in Namen<\/label><textarea[^>]*>spam\nbot<\/textarea>/,
    );
    expect(section).toContain(
      "Ein Wort pro Zeile, höchstens 100. Groß- und Kleinschreibung zählt nicht, und ein Wort zählt auch innerhalb eines längeren Wortes. Wer einen Namen damit hat, kann nicht beitreten.",
    );
  });

  it("marks flagged members, the owner too, for moderators only", () => {
    for (const permissions of [
      ["moderate_members"],
      ["manage_server"],
    ] as Permission[][]) {
      const html = page(permissions, withRoles);
      expect(row(html, "Lena", "Jonas")).toContain(FLAG);
      expect(row(html, "Jonas", "Mira")).not.toContain(FLAG);
      expect(row(html, "Mira", "Tom")).toContain(FLAG);
    }
    expect(page(["send_messages"], withRoles)).not.toContain(FLAG);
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
  const switchOf = (html: string, label: string) =>
    switches(html).find((row) => row.label === label)!;

  beforeEach(() => {
    fixture.user = { id: "kai" };
  });
  afterEach(() => {
    fixture.user = null;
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
    expect(html).toContain(
      "Diese Rolle steht nicht unter deiner höchsten Rolle. Nur Inhaber und höhere Rollen können sie ändern.",
    );
    expect(html).toMatch(
      /<button[^>]*disabled=""[^>]*>Rolle löschen<\/button>/,
    );
    expect(html).toMatch(/<input[^>]*id="role-name-r-mod"[^>]*disabled=""/);
    expect(
      [...html.matchAll(/<input type="radio"[^>]*>/g)].every((radio) =>
        radio[0].includes('disabled=""'),
      ),
    ).toBe(true);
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
    expect(html).toContain(
      "Höhere Rollen stehen oben. Du kannst Rollen und Mitglieder unter deiner höchsten Rolle bearbeiten.",
    );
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

  it("keeps one's own Server verwalten: its switch and the role's delete", () => {
    const own = "Du würdest dir „Server verwalten“ selbst wegnehmen.";
    const html = editor("r-help");
    expect(switchOf(html, "Server verwalten")).toEqual({
      label: "Server verwalten",
      note: own,
      checked: true,
      disabled: true,
    });
    expect(html).toMatch(
      /<button[^>]*disabled=""[^>]*>Rolle löschen<\/button>/,
    );
    expect(html).toContain(`<p class="roles-editor__note">${own}</p>`);
  });

  it("leaves the owner every role, switch and delete", () => {
    fixture.user = { id: "lena" };
    const html = editor("r-admin");
    expect(html).not.toContain("roles-editor__note");
    expect(html).toMatch(/<button[^>]*>Rolle löschen<\/button>/);
    expect(html).not.toMatch(/disabled=""[^>]*>Rolle löschen/);
    // Only the flag "Alle Mitglieder" grants stays fixed.
    expect(
      switches(html)
        .filter((row) => row.disabled)
        .map((row) => row.label),
    ).toEqual(["Nachrichten schreiben"]);
  });

  it("offers in the picker only roles one may assign, and fixes the rest", () => {
    const html = page(["manage_server", "manage_messages"], ranked);
    const picker = (name: string) =>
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
    // Gäste has a right Kai lacks; Admins and Moderation rank above.
    expect(picker("Ada")).toEqual([["Helfer", false, false]]);
    expect(picker("Ari")).toEqual([
      ["Admins", true, true],
      ["Helfer", false, false],
    ]);
    expect(picker("Mira")).toEqual([
      ["Helfer", false, false],
      ["Gäste", true, false],
    ]);
    // Kai's own Stammgäste is not below Kai; Helfer is Kai's manage_server.
    expect(picker("Kai")).toEqual([
      ["Stammgäste", true, true],
      ["Helfer", true, true],
    ]);
  });

  it("hides kick and ban for members ranked at or above oneself", () => {
    const html = page(["manage_server", "moderate_members"], ranked);
    const menus = [
      ...html.matchAll(/<button[^>]*aria-label="Aktionen für ([^"]+)"/g),
    ].map((match) => match[1]);
    expect(menus).toEqual(["Mira", "Ada"]);
    // Rows without a menu keep its column.
    expect(html.match(/server-settings-row__menu-slot/g)).toHaveLength(3);
  });
});

describe("invites section", () => {
  afterEach(() => {
    fixture.invites = [];
    setLocale("de", { persist: false });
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
  /** The list row of that link. */
  const row = (html: string) =>
    html.match(
      /<li class="server-settings-row">(?:(?!<\/li>).)*abcdefghjkmn(?:(?!<\/li>).)*<\/li>/,
    )?.[0] ?? "";

  it("names who made each link and when", () => {
    fixture.invites = [jonasLink];
    const html = row(page(["manage_server"]));
    expect(html).toContain(
      "Jonas · erstellt am 01.12.2026 · 2/∞ benutzt · läuft nie ab",
    );
    expect(html.match(/class="gel-avatar /g)).toHaveLength(1);
  });

  it("shows the roles a link gives (GEL-127)", () => {
    const [first] = withRoles.roles;
    fixture.invites = [{ ...jonasLink, role_ids: [first!.id, "deleted"] }];
    const html = row(page(["manage_server"], withRoles));
    expect(html.match(/class="role-chip"/g)).toHaveLength(1);
    expect(html).toContain(first!.name);
    fixture.invites = [jonasLink];
    expect(row(page(["manage_server"], withRoles))).not.toContain("role-chip");
  });

  it("offers the approval to the owner, and says which links go without (GEL-153)", () => {
    const setting = "Neue Mitglieder brauchen eine Freigabe";
    const direct = "Direkter Beitritt";
    fixture.invites = [{ ...jonasLink, admits_directly: true }];
    const owner = page([], { role: "owner", join_approval: true });
    expect(owner).toContain(setting);
    expect(row(owner)).toContain(direct);
    // Off, every link lets people in: nothing to tell apart.
    const off = page([], { role: "owner", join_approval: false });
    expect(off).toContain(setting);
    expect(row(off)).not.toContain(direct);
    expect(page(["manage_server"], { join_approval: true })).not.toContain(
      setting,
    );
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    fixture.invites = [jonasLink];
    expect(row(page(["manage_server"]))).toContain(
      "Jonas · created on 1 Dec 2026 · 2/∞ used · never expires",
    );
  });
});

describe("server settings page in English", () => {
  afterEach(() => setLocale("de", { persist: false }));

  it("labels the sections, the roles and the permissions in English", () => {
    setLocale("en", { persist: false });
    const html = page(["manage_server"], withRoles);
    expect(marked(html)).toEqual(["General"]);
    expect(anchors(html)).toContain("Roles");
    expect(html).toContain("Server settings");
    expect(html).toContain("A role bundles permissions.");
    expect(html).toContain("via “All members”");
    expect(html).toContain("Roles for Jonas");
    expect(html).toContain("Go Live");
    expect(html).toContain("Danger zone");
    expect(anchors(html)).toContain("Audit log");
    expect(html).not.toContain("Servereinstellungen");
  });
});

describe("server settings Verzeichnis", () => {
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
  const kai: JoinRequest = {
    user_id: "kai",
    name: "Kai",
    avatar_url: null,
    message: "Ich bin Jonas’ Bruder.",
    created_at,
    invite: null,
  };
  const owner = (overrides: Partial<ServerDetail> = {}) =>
    page([], {
      role: "owner",
      members: MEMBERS,
      description: fixture.listing?.description ?? "",
      ...overrides,
    });
  const text = (html: string) =>
    html
      .replace(/<[^>]+>/g, " ")
      .replace(/\s+/g, " ")
      .trim();

  beforeEach(() => {
    fixture.directory = { enabled: true, languages: LANGUAGES, topics: [] };
    fixture.listing = listing();
    fixture.requests = [kai];
    fixture.requestCount = undefined;
  });
  afterEach(() => {
    fixture.directory = undefined;
    setLocale("de", { persist: false });
  });

  it("is a section after Einladungen for the owner and moderate_members, once the instance answered", () => {
    const sections = (permissions: Permission[], owner = false, on = true) =>
      serverSettingsSections(
        { role: owner ? "owner" : "member", permissions, members: [] },
        on,
      );
    expect(sections([], true)).toEqual([
      "allgemein",
      "regeln",
      "emojis",
      "rollen",
      "einladungen",
      "sicherheit",
      "vorlagen",
      "verzeichnis",
      "gemeldet",
      "mitglieder",
      "sperren",
      "protokoll",
      "gefahrenzone",
    ]);
    expect(sections(["moderate_members"])).toEqual([
      "emojis",
      "verzeichnis",
      "gemeldet",
      "mitglieder",
      "sperren",
      "protokoll",
      "gefahrenzone",
    ]);
    // manage_server alone does not answer requests.
    expect(sections(["manage_server"])).not.toContain("verzeichnis");
    expect(sections(["send_messages"])).not.toContain("verzeichnis");
    // Switched off, it stays to say so (GEL-219); unknown, it waits.
    expect(sections([], true, false)).toContain("verzeichnis");
    expect(sections(["moderate_members"], false, false)).toContain(
      "verzeichnis",
    );
    expect(sections(["send_messages"], false, false)).not.toContain(
      "verzeichnis",
    );
    expect(
      serverSettingsSections(
        { role: "owner", permissions: [], members: [] },
        undefined,
      ),
    ).not.toContain("verzeichnis");
  });

  it("shows in the anchor row once the instance answered", () => {
    expect(anchors(owner())).toEqual([
      "Allgemein",
      "Regeln",
      "Emoji",
      "Rollen",
      "Einladungen",
      "Sicherheit",
      "Vorlagen",
      "Verzeichnis",
      "Gemeldete Nachrichten",
      "Mitglieder",
      "Sperren",
      "Audit-Log",
      "Gefahrenzone",
    ]);
    expect(anchors(page(["send_messages"]))).not.toContain("Verzeichnis");
    fixture.directory = undefined;
    expect(anchors(owner())).not.toContain("Verzeichnis");
  });

  // GEL-219: the section stayed away, and nobody knew why.
  it("says so where the instance switched the directory off, and keeps the requests (GEL-146)", () => {
    fixture.directory = { enabled: false, languages: [], topics: [] };
    const html = owner();
    expect(anchors(html)).toContain("Verzeichnis");
    expect(text(html)).toContain(
      "Verzeichnis Das Verzeichnis ist auf dieser Instanz ausgeschaltet.",
    );
    expect(html).not.toContain("Im Verzeichnis zeigen");
    expect(html).toContain("Kai");
    setLocale("en", { persist: false });
    expect(text(owner())).toContain(
      "The directory is switched off on this instance.",
    );
  });

  it("gives the owner the listing form, filled from the saved listing", () => {
    const html = owner();
    expect(html).toMatch(
      /Im Verzeichnis zeigen<\/span><input type="checkbox" role="switch"[^>]*checked=""/,
    );
    expect(html).toContain(">Gemütliche Abende mit Freunden.</textarea>");
    expect(html).toContain("31 / 300 Zeichen");
    expect(html).toMatch(/<option value="de" lang="de" selected="">Deutsch/);
    expect(html).toContain(">English</option>");
    const radios = [
      ...html
        .slice(html.indexOf('id="server-settings-verzeichnis"'))
        .matchAll(/<input type="radio"[^>]*>/g),
    ].map(([input]) => [
      input.match(/value="([^"]+)"/)?.[1],
      input.includes('checked=""'),
    ]);
    expect(radios).toEqual([
      ["open", false],
      ["request", true],
    ]);
    expect(html).toContain("Jeder kann direkt beitreten.");
    expect(html).toContain(
      "Du oder wer Mitglieder moderieren darf, nimmt Anfragen an.",
    );
    expect(html).not.toContain(
      "Der Betreiber hat diesen Server aus dem Verzeichnis genommen.",
    );
  });

  it("previews the row as Entdecken shows it, without working buttons", () => {
    const html = owner();
    const preview = html.slice(html.indexOf(">Vorschau<"));
    expect(preview).toMatch(/<ul class="discover-list" inert="">/);
    expect(text(preview)).toContain(
      "Wo Wohnzimmer Gemütliche Abende mit Freunden. Deutsch · Gaming · 5 Mitglieder Beitritt anfragen",
    );
    // A preview has no "…" menu.
    expect(preview).not.toContain("Mehr zu Wohnzimmer");
  });

  it("starts an unsaved listing off, without a language or topic", () => {
    fixture.listing = listing({
      listed: false,
      description: "",
      language: null,
      topic: null,
      listed_at: null,
    });
    const html = owner();
    expect(html).toMatch(
      /<input type="checkbox" role="switch"(?![^>]*checked)/,
    );
    expect(html).toMatch(
      /<option value="" disabled="" selected="">Sprache wählen/,
    );
    expect(html).toMatch(
      /<option value="" disabled="" selected="">Thema wählen/,
    );
    expect(html).toContain("0 / 300 Zeichen");
    // The preview leaves both out until they are chosen.
    const preview = text(html.slice(html.indexOf(">Vorschau<")));
    expect(preview).toContain("Wo Wohnzimmer 5 Mitglieder Beitritt anfragen");
    expect(preview).not.toContain("· 5 Mitglieder");
  });

  it("tells the owner when the operator took the server out", () => {
    fixture.listing = listing({ delisted: true });
    expect(owner()).toContain(
      "Der Betreiber hat diesen Server aus dem Verzeichnis genommen.",
    );
  });

  it("tells the owner why, until when and whom to ask (GEL-176)", () => {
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
    expect(body).toContain(
      "Der Betreiber hat diesen Server aus dem Verzeichnis genommen. Grund: Beschreibung passt nicht Wende dich an den Betreiber: https://example.org/kontakt Um eine Überprüfung zu bitten, antworte auf die E-Mail, die du dazu bekommen hast.",
    );
    expect(body).not.toContain("Bis ");
  });

  it("lists the requests with Annehmen, Ablehnen, Rückfrage stellen and Sperren (GEL-121, GEL-146)", () => {
    const html = owner();
    expect(html).toContain(">Beitrittsanfragen</h3>");
    const queue = text(html.slice(html.indexOf(">Beitrittsanfragen<")));
    expect(queue).toMatch(
      /^>Beitrittsanfragen Offen Verlauf K Kai · \S.* Ich bin Jonas’ Bruder\. Annehmen Ablehnen Rückfrage stellen Sperren/,
    );
    expect(html).toContain(`<time dateTime="${created_at}"`);
    // Each button names whose request it answers.
    const id = html.match(/<span id="([^"]+)">Kai<\/span>/)?.[1];
    expect(id).toBeTruthy();
    expect(
      html.match(new RegExp(`aria-describedby="${id}"`, "g")),
    ).toHaveLength(4);
  });

  it("says when no request waits", () => {
    fixture.requests = [];
    expect(owner()).toContain("Keine offenen Anfragen.");
  });

  it("gives moderate_members the requests but not the listing", () => {
    const html = page(["moderate_members"], { members: MEMBERS });
    expect(html).toContain(">Beitrittsanfragen</h3>");
    expect(html).not.toContain("Im Verzeichnis zeigen");
    expect(html).not.toContain(">Vorschau<");
  });

  it("counts open requests in the anchor row", () => {
    fixture.requestCount = 3;
    const html = owner();
    expect(html).toMatch(
      /Verzeichnis<span class="ui-badge ui-badge--count"><span aria-hidden="true">3<\/span><span class="sr-only">3 offene Anfragen<\/span><\/span><\/a>/,
    );
    fixture.requestCount = 0;
    expect(owner()).not.toContain("offene Anfrage");
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    fixture.requestCount = 1;
    fixture.listing = listing({ delisted: true });
    const body = text(owner());
    expect(body).toContain(
      "Invites Safety Templates Directory 1 1 open request Flagged messages Members",
    );
    expect(body).toContain("Show in the directory");
    expect(body).toContain("31 / 300 characters");
    expect(body).toContain("Joining Open Anyone can join straight away.");
    expect(body).toContain(
      "The operator has removed this server from the directory.",
    );
    expect(body).toContain("Deutsch · Gaming · 5 members Request to join");
    expect(body).toContain("Join requests");
    expect(body).toContain("Accept Decline");
  });
});

describe("Gefahrenzone: Server übergeben", () => {
  // Gefahrenzone needs a signed-in user; Lena owns the fixture server.
  beforeEach(() => {
    fixture.user = { id: "lena" };
  });
  afterEach(() => {
    fixture.user = null;
    setLocale("de", { persist: false });
  });

  const owner = (overrides: Partial<ServerDetail> = {}) =>
    page([], { role: "owner", members: MEMBERS, ...overrides });
  /** The danger section, from its heading to the end. */
  const danger = (html: string) =>
    html.slice(html.indexOf('id="server-settings-gefahrenzone"'));
  /** The transfer row's button: its attributes and label. */
  const transferButton = (html: string) =>
    html.match(/<button([^>]*)>(Übergeben…|Transfer…)<\/button>/);

  it("is the owner's, above Server löschen", () => {
    expect(dangerRows({ role: "owner" })).toEqual(["transfer", "delete"]);
    expect(dangerRows({ role: "member" })).toEqual(["leave"]);
    const html = danger(owner());
    expect(html).toMatch(
      /<span[^>]*class="settings-action-row__title">Server übergeben<\/span>/,
    );
    expect(html).toContain(
      "Ein anderes Mitglied wird Inhaber. Du bleibst Mitglied.",
    );
    const button = transferButton(html);
    expect(button).not.toBeNull();
    expect(button![1]).not.toContain("disabled");
    expect(html.indexOf("Server übergeben")).toBeLessThan(
      html.indexOf("Server löschen"),
    );
  });

  it("makes Server löschen a row of its own, with the deletion as its hint", () => {
    const html = danger(owner());
    const heading = html.slice(0, html.indexOf("</header>"));
    expect(heading).not.toContain("Löscht Kanäle");
    expect(html).toMatch(
      /<span[^>]*class="settings-action-row__title">Server löschen<\/span><span[^>]*class="settings-hint">Löscht Kanäle, Kategorien, Nachrichten, Einladungen und Mitgliedschaften endgültig.<\/span>/,
    );
    expect(html).toMatch(/<button[^>]*danger-outline[^>]*>Server löschen</);
  });

  it("is not there for members, even with every right", () => {
    const html = danger(
      page(["manage_server", "moderate_members"], { members: MEMBERS }),
    );
    expect(html).not.toContain("Server übergeben");
    expect(transferButton(html)).toBeNull();
    expect(html).toContain("Server verlassen");
  });

  it("is disabled with no other member, and says to invite someone", () => {
    const html = danger(owner({ members: [MEMBERS[0]] }));
    expect(html).toContain(
      "Lade zuerst jemanden ein, dem du den Server übergeben kannst.",
    );
    expect(html).not.toContain("Du bleibst Mitglied.");
    expect(transferButton(html)![1]).toContain('disabled=""');
  });

  it("offers every member but the owner and deactivated accounts", () => {
    const left = { ...MEMBERS[1], user_id: "left", deactivated: true };
    expect(
      transferCandidates({
        owner_id: "lena",
        members: [...MEMBERS, left],
      }).map((member) => member.user_id),
    ).toEqual(["jonas", "mira", "tom", "ada"]);
    expect(
      transferCandidates({ owner_id: "lena", members: [MEMBERS[0]] }),
    ).toEqual([]);
  });

  it("asks for the new owner with nobody chosen yet", () => {
    const html = render(
      <TransferDialog
        server={detail([], { role: "owner", members: MEMBERS })}
        open
        onClose={() => {}}
      />,
    );
    expect(html).toContain(">Server übergeben</h2>");
    expect(html).toContain("Neuer Inhaber");
    expect(html).not.toContain("Ändern");
    expect(html).toMatch(/<button type="submit"[^>]*disabled[^>]*>Übergeben</);
    expect(html).toMatch(/<button[^>]*>Abbrechen</);
  });

  it("speaks English", () => {
    setLocale("en", { persist: false });
    const html = danger(owner());
    expect(html).toContain("Transfer server");
    expect(html).toContain(
      "Another member becomes the owner. You stay a member.",
    );
    expect(transferButton(html)).not.toBeNull();
    expect(danger(owner({ members: [MEMBERS[0]] }))).toContain(
      "Invite someone first who you can hand the server to.",
    );
  });
});
