import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it } from "vitest";

import { LockIcon } from "../components/Icons.tsx";

import { setLocale } from "../i18n/locale.ts";
import { translateIn } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { ALL_PERMISSIONS, PERMISSIONS } from "./permissions.ts";
import {
  BASE_ROLE,
  PALETTE_COLORS,
  ROLE_COLORS,
  NONE_LEFT,
  accessCandidates,
  accessOf,
  seesAll,
  toggleAccessMember,
  actorIn,
  canGrant,
  canMove,
  defaultRoleSelection,
  deleteLock,
  duplicateRoleName,
  keepsManageServer,
  mayModerate,
  moveRole,
  outranksMember,
  outranksRole,
  pickerRoles,
  addLock,
  duplicateLock,
  linkRoles,
  removeLock,
  roleHolders,
  roleCandidates,
  matchesQuery,
  rankOf,
  selfAssignableRoles,
  switchLock,
  effectivePermissions,
  inheritedFromBase,
  membersWhoSee,
  newRoleInput,
  onlyRolesNote,
  nextColor,
  ownManageOff,
  paletteColor,
  voiceLosses,
  nextRoleName,
  roleColorVar,
  roleCounts,
  roleRename,
  syncRoleName,
  roleListSummary,
  rolesInOrder,
  roleDescriptionEdit,
  rolesOf,
  sameAccess,
  seesChannel,
  sendAccessOf,
  sightLosses,
  talksIn,
  toggleAccess,
  toggleId,
  togglePermission,
} from "./roles.ts";
import type {
  Channel,
  Member,
  RoleColor,
  ServerDetail,
  ServerRole,
} from "./types.ts";

const created_at = "2026-11-01T00:00:00Z";

function role(
  id: string,
  name: string,
  position: number,
  color: RoleColor = "blue",
  permissions: ServerRole["permissions"] = [],
): ServerRole {
  return {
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
  };
}

function member(
  user_id: string,
  role_ids: string[] = [],
  memberRole: Member["role"] = "member",
): Member {
  return {
    user_id,
    name: user_id,
    username: user_id.toLowerCase(),
    avatar_url: null,
    nickname: null,
    server_avatar_url: null,
    joined_at: created_at,
    deactivated: false,
    bot: false,
    role: memberRole,
    role_ids,
  };
}

/** A limited selection: its roles, and single members. */
const only = (roles: string[], members: string[] = []) => ({ roles, members });

function channel(limited: boolean, role_ids: string[] = []): Channel {
  return {
    id: "spiele",
    server_id: "s1",
    category_id: null,
    name: "spiele",
    kind: "text",
    created_at,
    limited,
    role_ids,
    user_limit: null,
    audio_quality: "standard",
    topic: null,
    content_warning: null,
  };
}

// As roles-editor.png: Moderation 1, Stammgäste 3, everyone 5.
const moderation = role("r-mod", "Moderation", 0, "blue", [
  "moderate_members",
  "manage_messages",
  "mention_everyone",
]);
const regulars = role("r-reg", "Stammgäste", 1, "green");
const server: ServerDetail = {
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
  name: "Spieleabend",
  owner_id: "lena",
  created_at,
  role: "owner",
  permissions: ALL_PERMISSIONS,
  member_permissions: [
    "view_channels",
    "send_messages",
    "send_files",
    "join_voice",
    "go_live",
  ],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  // Out of position order on purpose: helpers sort by position.
  roles: [regulars, moderation],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
  members: [
    member("lena", [], "owner"),
    member("jonas", ["r-reg", "r-mod"]),
    member("mira", ["r-reg"]),
    member("tom", ["r-reg"]),
    member("ada"),
  ],
};

afterEach(() => setLocale("de"));

describe("roleCounts", () => {
  it("counts the owner once, everyone for the base role and holders per role", () => {
    expect(roleCounts(server)).toEqual({
      owner: 1,
      base: 5,
      roles: { "r-mod": 1, "r-reg": 3 },
    });
  });

  it("gives a role nobody holds a zero and ignores unknown ids", () => {
    const counts = roleCounts({
      roles: [role("r-new", "Neu", 2)],
      members: [member("ada", ["r-gone", "r-gone"])],
    });
    expect(counts.roles).toEqual({ "r-new": 0 });
  });
});

describe("rolesOf", () => {
  it("lists a member's roles in position order", () => {
    expect(rolesOf(member("jonas", ["r-reg", "r-mod"]), server)).toEqual([
      moderation,
      regulars,
    ]);
    expect(rolesOf(member("ada"), server)).toEqual([]);
    expect(rolesOf(member("x", ["r-gone"]), server)).toEqual([]);
  });
});

describe("seesChannel", () => {
  const limited = channel(true, ["r-mod"]);

  it("lets everyone see a channel that is not limited", () => {
    expect(seesChannel(member("ada"), channel(false), server)).toBe(true);
  });

  it("needs one of the channel's roles when it is limited", () => {
    expect(seesChannel(member("jonas", ["r-mod"]), limited, server)).toBe(true);
    expect(seesChannel(member("mira", ["r-reg"]), limited, server)).toBe(false);
    expect(seesChannel(member("ada"), limited, server)).toBe(false);
  });

  it("always lets the owner see it, even without roles", () => {
    expect(seesChannel(member("lena", [], "owner"), limited, server)).toBe(
      true,
    );
    expect(seesChannel(member("lena"), channel(true), server)).toBe(true);
    expect(seesChannel(member("jonas", ["r-mod"]), channel(true), server)).toBe(
      false,
    );
  });

  it("lets a single member see a limited channel (GEL-99)", () => {
    const opened = { ...channel(true, ["r-mod"]), member_ids: ["ada"] };
    expect(seesChannel(member("ada"), opened, server)).toBe(true);
    expect(seesChannel(member("tom", ["r-reg"]), opened, server)).toBe(false);
    // From a server before v0.19: no single members.
    expect(seesChannel(member("ada"), limited, server)).toBe(false);
  });

  it("lets an administrator see every limited channel (GEL-319)", () => {
    const admins = role("r-adm", "Admins", 2, "amber", ["administrator"]);
    const withAdmins = { ...server, roles: [...server.roles, admins] };
    const ida = member("ida", ["r-adm"]);
    expect(seesChannel(ida, limited, withAdmins)).toBe(true);
    expect(seesChannel(ida, channel(true), withAdmins)).toBe(true);
    expect(
      membersWhoSee({ ...withAdmins, members: [ida] }, channel(true)),
    ).toEqual([ida]);
  });
});

describe("Kanäle sehen (GEL-103)", () => {
  // "Alle Mitglieder" without the flag; only Moderation carries it.
  const viewers = role("r-mod", "Moderation", 0, "blue", ["view_channels"]);
  const admins = role("r-adm", "Admins", 2, "amber", ["administrator"]);
  const closed: ServerDetail = {
    ...server,
    member_permissions: ["send_messages"],
    roles: [viewers, regulars, admins],
    members: [
      member("lena", [], "owner"),
      member("jonas", ["r-mod"]),
      member("mira", ["r-reg"]),
      member("ida", ["r-adm"]),
    ],
  };
  const sees = (who: Member, c: Channel) => seesChannel(who, c, closed);

  it("hides every channel from a member without it, single access included", () => {
    const mira = member("mira", ["r-reg"]);
    expect(sees(mira, channel(false))).toBe(false);
    expect(sees(mira, channel(true, ["r-reg"]))).toBe(false);
    expect(sees(mira, { ...channel(true), member_ids: ["mira"] })).toBe(false);
  });

  it("applies each channel's access to who holds it through a role", () => {
    const jonas = member("jonas", ["r-mod"]);
    expect(sees(jonas, channel(false))).toBe(true);
    expect(sees(jonas, channel(true, ["r-mod"]))).toBe(true);
    expect(sees(jonas, channel(true, ["r-reg"]))).toBe(false);
  });

  it("still shows the owner and administrators every channel", () => {
    expect(sees(member("lena", [], "owner"), channel(true))).toBe(true);
    expect(sees(member("ida", ["r-adm"]), channel(false))).toBe(true);
    expect(sees(member("ida", ["r-adm"]), channel(true))).toBe(true);
  });

  it("leaves them out of who sees an open channel and of the single members to add", () => {
    expect(membersWhoSee(closed, channel(false)).map((m) => m.user_id)).toEqual(
      ["lena", "jonas", "ida"],
    );
    expect(
      accessCandidates(only([]), closed, "").map((m) => m.user_id),
    ).toEqual(["jonas"]);
  });

  it("counts whom switching it off leaves without any channel", () => {
    const open: ServerDetail = {
      ...closed,
      member_permissions: ["view_channels", "send_messages"],
    };
    // Mira holds it only through "Alle Mitglieder"; Jonas keeps it by
    // Moderation; the owner and Ida never lose it.
    expect(sightLosses(open, BASE_ROLE, "view_channels")).toBe(1);
    expect(sightLosses(closed, "r-mod", "view_channels")).toBe(1);
    expect(sightLosses(open, "r-mod", "view_channels")).toBe(0);
    // Not on, or another flag: nothing to ask.
    expect(sightLosses(closed, BASE_ROLE, "view_channels")).toBe(0);
    expect(sightLosses(open, BASE_ROLE, "send_messages")).toBe(0);
  });
});

describe("roleListSummary", () => {
  it("reads Alle Mitglieder, the role names in position order, or Nur Inhaber", () => {
    expect(roleListSummary("see", null, server)).toBe("Alle Mitglieder");
    expect(roleListSummary("see", only(["r-reg", "r-mod"]), server)).toBe(
      "Moderation, Stammgäste",
    );
    expect(roleListSummary("see", only([]), server)).toBe("Nur Inhaber");
    expect(roleListSummary("see", only(["r-gone"]), server)).toBe(
      "Nur Inhaber",
    );
  });

  it("names the single members after the roles, skipping who left (GEL-99)", () => {
    expect(
      roleListSummary("see", only(["r-reg"], ["tom", "ada", "gone"]), server),
    ).toBe("Stammgäste, tom, ada");
    expect(roleListSummary("see", only([], ["ada"]), server)).toBe("ada");
    expect(roleListSummary("see", only([], ["gone"]), server)).toBe(
      "Nur Inhaber",
    );
  });

  it("reads who writes or speaks: everyone who sees it, or the administrators when no role is left (GEL-92)", () => {
    for (const list of ["write", "speak"] as const) {
      expect(roleListSummary(list, null, server)).toBe(
        "Alle, die den Kanal sehen",
      );
      expect(roleListSummary(list, only(["r-reg", "r-mod"]), server)).toBe(
        "Moderation, Stammgäste",
      );
      expect(roleListSummary(list, only(["r-gone"]), server)).toBe(
        "Nur Administratoren",
      );
    }
  });

  it("follows the language", () => {
    setLocale("en");
    expect(roleListSummary("see", null, server)).toBe("All members");
    expect(roleListSummary("see", only([]), server)).toBe("Owner only");
    expect(roleListSummary("write", null, server)).toBe(
      "Everyone who sees the channel",
    );
    expect(roleListSummary("speak", only([]), server)).toBe(
      "Administrators only",
    );
  });
});

describe("talksIn (GEL-92)", () => {
  const team = role("r-team", "Team", 2);
  // As a member sees the server: the union of their roles' flags.
  const asMember = {
    ...server,
    role: "member" as const,
    permissions: ["send_messages" as const],
    roles: [...server.roles, team],
  };
  const sendLimited = (send_role_ids: string[]): Channel => ({
    ...channel(false),
    send_limited: true,
    send_role_ids,
  });

  it("lets everyone talk where the channel has no list, from an older server too", () => {
    expect(talksIn(asMember, "ada", channel(false))).toEqual({ talks: true });
    expect(
      talksIn(asMember, "ada", {
        ...channel(false),
        send_limited: false,
        send_role_ids: [],
      }),
    ).toEqual({ talks: true });
  });

  it("needs one of the list's roles, and names the roles that talk in position order", () => {
    const limited = sendLimited(["r-team", "r-reg", "r-mod"]);
    expect(talksIn(asMember, "mira", limited)).toEqual({ talks: true });
    expect(talksIn(asMember, "ada", limited)).toEqual({
      talks: false,
      roles: ["Moderation", "Stammgäste", "Team"],
    });
    expect(talksIn(asMember, "ada", sendLimited(["r-gone"]))).toEqual({
      talks: false,
      roles: [],
    });
    // Not among the members the cache knows: no roles held.
    expect(talksIn(asMember, null, sendLimited(["r-reg"])).talks).toBe(false);
  });

  it("always lets the owner and administrators talk", () => {
    const limited = sendLimited([]);
    expect(talksIn({ ...asMember, role: "owner" }, "lena", limited)).toEqual({
      talks: true,
    });
    expect(
      talksIn({ ...asMember, permissions: ["administrator"] }, "ada", limited),
    ).toEqual({ talks: true });
  });

  it("reads a channel's list for its field", () => {
    expect(sendAccessOf(channel(false))).toBeNull();
    expect(sendAccessOf(sendLimited(["r-reg"]))).toEqual(only(["r-reg"]));
    expect(sendAccessOf(sendLimited([]))).toEqual(only([]));
  });
});

describe("onlyRolesNote (GEL-92)", () => {
  it("joins the roles the German way, or names the administrators", () => {
    expect(onlyRolesNote("write", ["Moderation"])).toBe(
      "Nur Moderation können hier schreiben.",
    );
    expect(onlyRolesNote("write", ["Moderation", "Stammgäste", "Team"])).toBe(
      "Nur Moderation, Stammgäste und Team können hier schreiben.",
    );
    expect(onlyRolesNote("speak", ["Moderation", "Team"])).toBe(
      "Nur Moderation und Team können hier sprechen.",
    );
    expect(onlyRolesNote("write", [])).toBe(
      "Nur Administratoren können hier schreiben.",
    );
    expect(onlyRolesNote("speak", [])).toBe(
      "Nur Administratoren können hier sprechen.",
    );
  });

  it("follows the language", () => {
    setLocale("en");
    expect(onlyRolesNote("speak", ["Moderation", "Stammgäste", "Team"])).toBe(
      "Only Moderation, Stammgäste and Team can speak here.",
    );
  });
});

describe("toggleAccess", () => {
  it("reads a channel's selection, single members included (GEL-99)", () => {
    expect(accessOf(channel(false))).toBeNull();
    expect(accessOf(channel(true, ["r-mod"]))).toEqual(only(["r-mod"]));
    expect(accessOf(channel(true))).toEqual(only([]));
    expect(
      accessOf({ ...channel(true, ["r-mod"]), member_ids: ["ada"] }),
    ).toEqual(only(["r-mod"], ["ada"]));
  });

  it("clears Alle Mitglieder when a role is chosen", () => {
    expect(toggleAccess(null, "r-mod")).toEqual(only(["r-mod"]));
    expect(toggleAccess(only(["r-mod"], ["ada"]), "r-reg")).toEqual(
      only(["r-mod", "r-reg"], ["ada"]),
    );
  });

  it("clears the roles and members when Alle Mitglieder is chosen", () => {
    expect(
      toggleAccess(only(["r-mod", "r-reg"], ["ada"]), BASE_ROLE),
    ).toBeNull();
    expect(toggleAccess(only([]), BASE_ROLE)).toBeNull();
    expect(toggleAccess(null, BASE_ROLE)).toBeNull();
  });

  it("keeps the list limited when the last role is unchecked (GEL-99)", () => {
    expect(toggleAccess(only(["r-mod", "r-reg"]), "r-mod")).toEqual(
      only(["r-reg"]),
    );
    expect(toggleAccess(only(["r-reg"]), "r-reg")).toEqual(only([]));
    expect(toggleAccess(only(["r-reg"], ["ada"]), "r-reg")).toEqual(
      only([], ["ada"]),
    );
  });

  it("leaves only the owner and administrators with Nur Inhaber (GEL-99)", () => {
    expect(toggleAccess(null, NONE_LEFT)).toEqual(only([]));
    expect(toggleAccess(only(["r-mod"], ["ada"]), NONE_LEFT)).toEqual(only([]));
  });

  it("adds a role to an owner-only selection", () => {
    expect(toggleAccess(only([]), "r-mod")).toEqual(only(["r-mod"]));
  });

  it("adds and removes single members, keeping the list limited (GEL-99)", () => {
    expect(toggleAccessMember(only(["r-mod"]), "ada")).toEqual(
      only(["r-mod"], ["ada"]),
    );
    expect(toggleAccessMember(only([], ["ada", "tom"]), "tom")).toEqual(
      only([], ["ada"]),
    );
    expect(toggleAccessMember(only([], ["ada"]), "ada")).toEqual(only([]));
  });
});

describe("accessCandidates (GEL-99)", () => {
  const admins = role("r-adm", "Admins", 2, "amber", ["administrator"]);
  const withAdmin = {
    ...server,
    roles: [...server.roles, admins],
    members: [...server.members, member("ida", ["r-adm"])],
  };
  const ids = (selection: ReturnType<typeof only>, query = "") =>
    accessCandidates(selection, withAdmin, query).map((m) => m.user_id);

  it("offers who would not see the channel otherwise", () => {
    // Not the owner, the administrator, holders of a chosen role or who
    // is added already.
    expect(ids(only([]))).toEqual(["jonas", "mira", "tom", "ada"]);
    expect(ids(only(["r-reg"], ["ada"]))).toEqual([]);
    expect(ids(only(["r-mod"], ["tom"]))).toEqual(["mira", "ada"]);
  });

  it("finds them by name", () => {
    expect(ids(only([]), " MI ")).toEqual(["mira"]);
  });
});

describe("seesAll (GEL-99)", () => {
  it("marks the owner and administrators", () => {
    const admins = role("r-adm", "Admins", 2, "amber", ["administrator"]);
    const withAdmin = { ...server, roles: [...server.roles, admins] };
    expect(seesAll(member("lena", [], "owner"), withAdmin)).toBe("owner");
    expect(seesAll(member("ida", ["r-adm"]), withAdmin)).toBe("admin");
    expect(seesAll(member("jonas", ["r-mod"]), withAdmin)).toBeNull();
  });
});

describe("inheritedFromBase", () => {
  it("is true for the flags Alle Mitglieder holds", () => {
    expect(inheritedFromBase(server, "send_messages")).toBe(true);
    expect(inheritedFromBase(server, "moderate_members")).toBe(false);
  });
});

describe("nextColor", () => {
  it("takes the first colour no role uses", () => {
    expect(nextColor({ roles: [] })).toBe("amber");
    expect(nextColor(server)).toBe("amber");
    expect(
      nextColor({
        roles: [role("a", "A", 0, "amber"), role("b", "B", 1, "blue")],
      }),
    ).toBe("green");
  });

  it("falls back to amber when all twelve are in use", () => {
    expect(
      nextColor({
        roles: PALETTE_COLORS.map((color, i) => role(color, color, i, color)),
      }),
    ).toBe("amber");
  });

  it("never hands out Keine Farbe", () => {
    const eleven = PALETTE_COLORS.slice(0, 11).map((color, i) =>
      role(color, color, i, color),
    );
    expect(
      nextColor({ roles: [...eleven, role("n", "Ohne", 11, "none")] }),
    ).toBe("fuchsia");
    expect(
      nextColor({
        roles: [
          ...eleven,
          role("f", "F", 11, "fuchsia"),
          role("n", "Ohne", 12, "none"),
        ],
      }),
    ).toBe("amber");
  });
});

describe("duplicateRoleName (GEL-323)", () => {
  const copyDe = (name: string) => `${name} (Kopie)`;

  it("adds the copy suffix in the interface's language", () => {
    expect(duplicateRoleName(server, "Moderation", copyDe)).toBe(
      "Moderation (Kopie)",
    );
    expect(
      duplicateRoleName(server, "Moderation", (name) => `${name} (copy)`),
    ).toBe("Moderation (copy)");
  });

  it("cuts a long name so the whole fits 32 characters, keeping the suffix", () => {
    // 29 characters: 24 fit beside " (Kopie)", the 24th a space.
    const long = "Sehr lange Rolle mit ab Namen";
    expect(duplicateRoleName({ roles: [] }, long, copyDe)).toBe(
      "Sehr lange Rolle mit ab (Kopie)",
    );
  });

  it("numbers a copy whose name is taken, ignoring case, still within 32", () => {
    const taken = {
      roles: [role("a", "moderation (kopie)", 0), role("b", "Moderation", 1)],
    };
    expect(duplicateRoleName(taken, "Moderation", copyDe)).toBe(
      "Moderation (Kopie) 2",
    );
    const name = "Einunddreißig Zeichen langer Na";
    expect(duplicateRoleName({ roles: [] }, name, copyDe)).toBe(
      "Einunddreißig Zeichen la (Kopie)",
    );
    const full = { roles: [role("a", "einunddreißig zeichen la (kopie)", 0)] };
    expect(duplicateRoleName(full, name, copyDe)).toBe(
      "Einunddreißig Zeichen (Kopie) 2",
    );
  });
});

describe("nextRoleName", () => {
  it("numbers the name when a role has it, ignoring case", () => {
    expect(nextRoleName(server, "Neue Rolle")).toBe("Neue Rolle");
    const taken = {
      roles: [role("a", "neue rolle", 0), role("b", "Neue Rolle 2", 1)],
    };
    expect(nextRoleName(taken, "Neue Rolle")).toBe("Neue Rolle 3");
  });
});

describe("effectivePermissions", () => {
  it("is the union of the base role and the member's roles, in canonical order", () => {
    expect(effectivePermissions(member("jonas", ["r-mod"]), server)).toEqual([
      "view_channels",
      "moderate_members",
      "manage_messages",
      "mention_everyone",
      "send_messages",
      "send_files",
      "join_voice",
      "go_live",
    ]);
    expect(effectivePermissions(member("ada"), server)).toEqual(
      server.member_permissions,
    );
  });

  it("is everything for the owner", () => {
    expect(effectivePermissions(member("lena", [], "owner"), server)).toEqual(
      ALL_PERMISSIONS,
    );
  });

  it("is everything for a member with an administrator role (GEL-319)", () => {
    const admins = role("r-adm", "Admins", 2, "amber", ["administrator"]);
    expect(
      effectivePermissions(member("ida", ["r-adm"]), {
        ...server,
        roles: [...server.roles, admins],
      }),
    ).toEqual(ALL_PERMISSIONS);
  });
});

describe("role colours", () => {
  it("names each of the twelve colours' token", () => {
    expect(PALETTE_COLORS.map(roleColorVar)).toEqual([
      "var(--lr-role-amber)",
      "var(--lr-role-blue)",
      "var(--lr-role-green)",
      "var(--lr-role-pink)",
      "var(--lr-role-violet)",
      "var(--lr-role-coral)",
      "var(--lr-role-red)",
      "var(--lr-role-yellow)",
      "var(--lr-role-lime)",
      "var(--lr-role-teal)",
      "var(--lr-role-indigo)",
      "var(--lr-role-fuchsia)",
    ]);
  });

  it("offers the twelve colours, then Keine Farbe, which shows none", () => {
    expect(ROLE_COLORS).toEqual([...PALETTE_COLORS, "none"]);
    expect(ROLE_COLORS.map(paletteColor)).toEqual([...PALETTE_COLORS, null]);
  });
});

describe("LockIcon", () => {
  it("draws a 14 px padlock hidden from screen readers", () => {
    const html = renderToStaticMarkup(<LockIcon size={14} />);
    expect(html).toContain('width="14"');
    expect(html).toContain('aria-hidden="true"');
    expect(html).toContain("<rect");
  });
});

describe("roles editor helpers", () => {
  it("opens on the first custom role, else on Alle Mitglieder", () => {
    expect(defaultRoleSelection(server)).toBe("r-mod");
    expect(defaultRoleSelection({ roles: [] })).toBe(BASE_ROLE);
    expect(rolesInOrder(server).map((r) => r.name)).toEqual([
      "Moderation",
      "Stammgäste",
    ]);
  });

  it("creates Neue Rolle, numbered when taken, in the next free colour", () => {
    expect(newRoleInput(server, "Neue Rolle")).toEqual({
      name: "Neue Rolle",
      color: "amber",
      permissions: [],
    });
    const again = {
      roles: [...server.roles, role("n", "Neue Rolle", 2, "amber")],
    };
    expect(newRoleInput(again, "Neue Rolle")).toEqual({
      name: "Neue Rolle 2",
      color: "pink",
      permissions: [],
    });
  });

  it("saves a changed, allowed name and reports why another is not", () => {
    expect(roleRename(server, moderation, " Moderation ")).toBeNull();
    expect(roleRename(server, moderation, "Mods ")).toEqual({ name: "Mods" });
    // Another role's name and the fixed ones are taken, ignoring case.
    expect(roleRename(server, moderation, "stammgäste")).toEqual({
      code: "taken",
    });
    expect(roleRename(server, moderation, "Alle Mitglieder")).toEqual({
      code: "taken",
    });
    expect(roleRename(server, moderation, "  ")).toEqual({ code: "required" });
    expect(roleRename(server, moderation, "x".repeat(33))).toEqual({
      code: "too_long",
    });
  });

  it("lets an untouched name field follow a rename made elsewhere", () => {
    // Untouched: the field takes the new name, so a blur sends nothing.
    const field = syncRoleName({ text: "Mod", synced: "Mod" }, "Moderation");
    expect(field).toEqual({ text: "Moderation", synced: "Moderation" });
    expect(
      roleRename(server, { id: "r-mod", name: "Moderation" }, field.text),
    ).toBeNull();
    // One's own rename coming back, trimmed.
    expect(syncRoleName({ text: "Mods ", synced: "Mod" }, "Mods")).toEqual({
      text: "Mods",
      synced: "Mods",
    });
    // Typed text that differs from both keeps its place.
    expect(
      syncRoleName({ text: "Gäste", synced: "Mod" }, "Moderation"),
    ).toEqual({ text: "Gäste", synced: "Moderation" });
  });

  it("flips one flag and keeps the canonical order", () => {
    expect(
      togglePermission(["manage_messages", "go_live"], "manage_server"),
    ).toEqual(["manage_server", "manage_messages", "go_live"]);
    expect(togglePermission(["manage_messages", "go_live"], "go_live")).toEqual(
      ["manage_messages"],
    );
    // Administrator covers the stored flags without replacing them.
    expect(
      togglePermission(["administrator", "go_live"], "send_files"),
    ).toEqual(["administrator", "send_files", "go_live"]);
    expect(togglePermission(["go_live"], "administrator")).toEqual([
      "administrator",
      "go_live",
    ]);
  });

  it("adds or takes away one role of a member", () => {
    expect(toggleId(["r-reg"], "r-mod")).toEqual(["r-reg", "r-mod"]);
    expect(toggleId(["r-reg", "r-mod"], "r-reg")).toEqual(["r-mod"]);
  });
});

describe("sameAccess", () => {
  it("compares selections as sets, single members included", () => {
    expect(sameAccess(null, null)).toBe(true);
    expect(sameAccess(null, only([]))).toBe(false);
    expect(sameAccess(only([]), only([]))).toBe(true);
    expect(sameAccess(only(["r-mod", "r-reg"]), only(["r-reg", "r-mod"]))).toBe(
      true,
    );
    expect(sameAccess(only(["r-mod"]), only(["r-mod", "r-reg"]))).toBe(false);
    expect(sameAccess(only([], ["ada", "tom"]), only([], ["tom", "ada"]))).toBe(
      true,
    );
    expect(sameAccess(only([], ["ada"]), only([]))).toBe(false);
  });
});

describe("membersWhoSee", () => {
  const ids = (c: Channel) => membersWhoSee(server, c).map((m) => m.user_id);

  it("is every member for a channel that is not limited", () => {
    expect(ids(channel(false))).toEqual([
      "lena",
      "jonas",
      "mira",
      "tom",
      "ada",
    ]);
  });

  it("is the owner and the holders of the channel's roles", () => {
    expect(ids(channel(true, ["r-mod"]))).toEqual(["lena", "jonas"]);
    expect(ids(channel(true, ["r-mod", "r-reg"]))).toEqual([
      "lena",
      "jonas",
      "mira",
      "tom",
    ]);
    expect(ids(channel(true))).toEqual(["lena"]);
  });

  it("takes in the single members (GEL-99)", () => {
    expect(ids({ ...channel(true, ["r-mod"]), member_ids: ["ada"] })).toEqual([
      "lena",
      "jonas",
      "ada",
    ]);
  });
});

describe("rank (GEL-317)", () => {
  // Highest first: Admins, Moderation, Stammgäste, Gäste, Helfer.
  const admins = role("r-admin", "Admins", 0, "amber", [
    "manage_server",
    "moderate_members",
  ]);
  const mods = role("r-mod", "Moderation", 1, "blue", [
    "manage_server",
    "manage_messages",
  ]);
  const regs = role("r-reg", "Stammgäste", 2, "green");
  const guests = role("r-guest", "Gäste", 3, "pink", ["send_files"]);
  const helpers = role("r-help", "Helfer", 4, "violet", ["manage_server"]);
  const ranked: ServerDetail = {
    ...server,
    role: "member",
    member_permissions: ["send_messages"],
    // Out of position order on purpose.
    roles: [regs, helpers, admins, guests, mods],
    members: [
      member("lena", [], "owner"),
      member("ari", ["r-admin"]),
      member("max", ["r-reg", "r-mod"]),
      member("mo", ["r-mod"]),
      member("mira", ["r-reg"]),
      member("kai", ["r-reg", "r-help"]),
      member("ada"),
      member("bo"),
    ],
  };
  const who = (id: string) => actorIn(ranked, id);

  it("ranks the owner first, then by the highest role, then who has none", () => {
    expect(rankOf(who("lena"), ranked)).toEqual({ kind: "owner" });
    expect(rankOf(who("ari"), ranked)).toEqual({ kind: "role", position: 0 });
    expect(rankOf(who("max"), ranked)).toEqual({ kind: "role", position: 1 });
    expect(rankOf(who("ada"), ranked)).toEqual({ kind: "base" });
  });

  it("finds the signed-in member, else stands in with the list's role", () => {
    expect(who("max").role_ids).toEqual(["r-reg", "r-mod"]);
    expect(actorIn(ranked, "stranger")).toEqual({
      user_id: "stranger",
      role: "member",
      role_ids: [],
    });
  });

  it("lets a member change only roles below their highest one", () => {
    const max = who("max");
    expect(outranksRole(max, regs, ranked)).toBe(true);
    expect(outranksRole(max, mods, ranked)).toBe(false);
    expect(outranksRole(max, admins, ranked)).toBe(false);
    expect(outranksRole(who("lena"), admins, ranked)).toBe(true);
    expect(outranksRole(who("ada"), helpers, ranked)).toBe(false);
  });

  it("puts a member above another only when strictly higher", () => {
    const max = who("max");
    expect(outranksMember(max, who("mira"), ranked)).toBe(true);
    expect(outranksMember(max, who("ada"), ranked)).toBe(true);
    expect(outranksMember(max, who("mo"), ranked)).toBe(false);
    expect(outranksMember(max, who("ari"), ranked)).toBe(false);
    expect(outranksMember(max, max, ranked)).toBe(false);
    expect(outranksMember(who("ada"), who("bo"), ranked)).toBe(false);
    expect(outranksMember(who("lena"), who("ari"), ranked)).toBe(true);
    expect(outranksMember(who("lena"), who("lena"), ranked)).toBe(false);
  });

  it("lets moderation reach only members ranked below", () => {
    const as = (id: string, permissions: ServerDetail["permissions"]) => ({
      ...ranked,
      role: id === "lena" ? ("owner" as const) : ("member" as const),
      permissions,
    });
    const mod = as("max", ["moderate_members"]);
    expect(mayModerate(mod, "max", who("mira"))).toBe(true);
    expect(mayModerate(mod, "max", who("mo"))).toBe(false);
    expect(mayModerate(mod, "max", who("lena"))).toBe(false);
    expect(mayModerate(as("max", []), "max", who("mira"))).toBe(false);
    expect(mayModerate(as("lena", []), "lena", who("ari"))).toBe(true);
  });

  it("grants only flags the actor holds; the owner grants all", () => {
    const max = who("max");
    expect(canGrant(max, "manage_messages", ranked)).toBe(true);
    expect(canGrant(max, "send_messages", ranked)).toBe(true);
    expect(canGrant(max, "moderate_members", ranked)).toBe(false);
    expect(canGrant(who("lena"), "moderate_members", ranked)).toBe(true);
  });

  it("tells whether the actor would still manage the server", () => {
    const withoutHelpers = {
      ...ranked,
      roles: ranked.roles.filter((r) => r.id !== "r-help"),
    };
    expect(keepsManageServer(who("kai"), ranked)).toBe(true);
    expect(keepsManageServer(who("kai"), withoutHelpers)).toBe(false);
    expect(keepsManageServer(who("lena"), { ...ranked, roles: [] })).toBe(true);
  });

  it("moves a role only past roles the actor outranks", () => {
    const max = who("max");
    expect(canMove(max, regs, "up", ranked)).toBe(false);
    expect(canMove(max, regs, "down", ranked)).toBe(true);
    expect(canMove(max, guests, "up", ranked)).toBe(true);
    expect(canMove(max, helpers, "down", ranked)).toBe(false);
    expect(canMove(max, mods, "down", ranked)).toBe(false);
    const lena = who("lena");
    expect(canMove(lena, admins, "up", ranked)).toBe(false);
    expect(canMove(lena, admins, "down", ranked)).toBe(true);
    expect(canMove(lena, mods, "up", ranked)).toBe(true);
    expect(canMove(who("ada"), helpers, "up", ranked)).toBe(false);
  });

  it("sends every role id, highest first, with one moved a place", () => {
    expect(moveRole(ranked, "r-guest", "up")).toEqual([
      "r-admin",
      "r-mod",
      "r-guest",
      "r-reg",
      "r-help",
    ]);
    expect(moveRole(ranked, "r-admin", "down")).toEqual([
      "r-mod",
      "r-admin",
      "r-reg",
      "r-guest",
      "r-help",
    ]);
    expect(moveRole(ranked, "r-help", "down")).toEqual([
      "r-admin",
      "r-mod",
      "r-reg",
      "r-guest",
      "r-help",
    ]);
  });

  it("locks a switch the actor may not flip, and says why", () => {
    const max = who("max");
    expect(switchLock(max, ranked, "r-reg", "manage_messages")).toBeNull();
    expect(switchLock(max, ranked, "r-reg", "moderate_members")).toBe(
      "notHeld",
    );
    expect(switchLock(max, ranked, BASE_ROLE, "moderate_members")).toBe(
      "notHeld",
    );
    // Switching a flag off one lacks is fine.
    expect(switchLock(max, ranked, "r-guest", "send_files")).toBeNull();
    // Kai manages the server only through Helfer.
    expect(switchLock(who("kai"), ranked, "r-help", "manage_server")).toBe(
      "ownManageServer",
    );
    expect(
      switchLock(who("ari"), ranked, "r-help", "manage_server"),
    ).toBeNull();
    const base = { ...ranked, member_permissions: ["manage_server" as const] };
    expect(switchLock(who("ada"), base, BASE_ROLE, "manage_server")).toBe(
      "ownManageServer",
    );
    expect(switchLock(max, base, BASE_ROLE, "manage_server")).toBeNull();
    expect(
      switchLock(who("lena"), ranked, "r-reg", "moderate_members"),
    ).toBeNull();
  });

  it("gives no rank for a role members choose themselves (GEL-163)", () => {
    const open: ServerDetail = {
      ...ranked,
      roles: ranked.roles.map((r) =>
        r.id === "r-reg" ? { ...r, self_assignable: true } : r,
      ),
    };
    const as = (id: string) => actorIn(open, id);
    expect(rankOf(as("mira"), open)).toEqual({ kind: "base" });
    expect(rankOf(as("kai"), open)).toEqual({ kind: "role", position: 4 });
    expect(outranksMember(as("mira"), as("ada"), open)).toBe(false);
  });

  it("locks every flag of a role members choose themselves, for the owner too (GEL-163)", () => {
    const open: ServerDetail = {
      ...ranked,
      roles: ranked.roles.map((r) =>
        r.id === "r-reg" ? { ...r, self_assignable: true } : r,
      ),
    };
    for (const flag of ["send_files", "administrator"] as const)
      expect(switchLock(actorIn(open, "lena"), open, "r-reg", flag)).toBe(
        "selfAssignableLock",
      );
    expect(selfAssignableRoles(open).map((r) => r.id)).toEqual(["r-reg"]);
  });

  it("saves a changed description of at most 100 characters (GEL-163)", () => {
    const games = { description: "Für Spieleabende" };
    expect(roleDescriptionEdit(games, " Für Spieleabende ")).toBeNull();
    expect(roleDescriptionEdit({ description: null }, "")).toBeNull();
    expect(roleDescriptionEdit(games, " ")).toEqual({ description: "" });
    expect(roleDescriptionEdit(games, "ä".repeat(100))).toEqual({
      description: "ä".repeat(100),
    });
    expect(roleDescriptionEdit(games, "ä".repeat(101))).toEqual({
      code: "too_long",
    });
  });

  it("lets only the owner switch administrator, on or off (GEL-319)", () => {
    const top = role("r-top", "Leitung", 0, "coral", ["administrator"]);
    const withAdmin: ServerDetail = {
      ...ranked,
      roles: [
        top,
        ...ranked.roles.map((r) => ({ ...r, position: r.position + 1 })),
      ],
      members: [...ranked.members, member("ida", ["r-top"])],
    };
    const ida = actorIn(withAdmin, "ida");
    // Ida acts with every flag, administrator included, yet may not switch it.
    expect(canGrant(ida, "moderate_members", withAdmin)).toBe(true);
    expect(switchLock(ida, withAdmin, "r-reg", "moderate_members")).toBeNull();
    expect(switchLock(ida, withAdmin, "r-reg", "administrator")).toBe(
      "ownerOnly",
    );
    expect(switchLock(who("ari"), ranked, "r-guest", "administrator")).toBe(
      "ownerOnly",
    );
    expect(
      switchLock(who("lena"), withAdmin, "r-reg", "administrator"),
    ).toBeNull();
    expect(
      switchLock(who("lena"), withAdmin, "r-top", "administrator"),
    ).toBeNull();
  });

  it("lets only the owner duplicate an administrator role (GEL-319)", () => {
    const top = role("r-top", "Leitung", 0, "coral", ["administrator"]);
    const below = role("r-low", "Admins", 1, "amber", ["administrator"]);
    const withAdmin: ServerDetail = {
      ...ranked,
      roles: [
        top,
        below,
        ...ranked.roles.map((r) => ({ ...r, position: r.position + 2 })),
      ],
      members: [...ranked.members, member("ida", ["r-top"])],
    };
    const ida = actorIn(withAdmin, "ida");
    // Ida holds every flag and outranks Admins, yet its copy is the owner's.
    expect(addLock(ida, below, withAdmin)).toBeNull();
    expect(duplicateLock(ida, below, withAdmin)).toBe("ownerOnly");
    expect(duplicateLock(ida, regs, withAdmin)).toBeNull();
    expect(duplicateLock(who("lena"), below, withAdmin)).toBeNull();
  });

  it("locks a delete above the actor or of their last manage_server", () => {
    expect(deleteLock(who("max"), regs, ranked)).toBeNull();
    expect(deleteLock(who("max"), mods, ranked)).toBe("lockedRank");
    expect(deleteLock(who("kai"), helpers, ranked)).toBe("ownManageServer");
    expect(deleteLock(who("lena"), admins, ranked)).toBeNull();
  });

  it("offers for an invite link only roles the actor may give, never an administrator role (GEL-127)", () => {
    const names = (actor: string, on = ranked) =>
      linkRoles(actorIn(on, actor), on).map((r) => r.name);
    // Max lacks send_files (Gäste) and is not above Admins or Moderation.
    expect(names("max")).toEqual(["Stammgäste", "Helfer"]);
    // Mira ranks above Helfer, but may not manage roles.
    expect(names("mira")).toEqual([]);
    const crowned = {
      ...ranked,
      roles: ranked.roles.map((r) =>
        r.id === "r-reg"
          ? { ...r, permissions: ["administrator" as const] }
          : r,
      ),
    };
    expect(names("lena", crowned)).toEqual([
      "Admins",
      "Moderation",
      "Gäste",
      "Helfer",
    ]);
  });

  it("offers in the picker only roles the actor may assign, plus held ones", () => {
    const rows = (actor: string, target: string) =>
      pickerRoles(who(actor), who(target), ranked).map(
        ({ role, held, locked }) => [role.name, held, locked],
      );
    // Max lacks send_files (Gäste) and is not above Admins or Moderation.
    expect(rows("max", "mira")).toEqual([
      ["Stammgäste", true, false],
      ["Helfer", false, false],
    ]);
    expect(rows("max", "ari")).toEqual([
      ["Admins", true, true],
      ["Stammgäste", false, false],
      ["Helfer", false, false],
    ]);
    // Kai's own Stammgäste is not below Kai, and Helfer is their manage_server.
    expect(rows("kai", "kai")).toEqual([
      ["Stammgäste", true, true],
      ["Helfer", true, true],
    ]);
    expect(rows("lena", "max").map(([name]) => name)).toEqual([
      "Admins",
      "Moderation",
      "Stammgäste",
      "Gäste",
      "Helfer",
    ]);
  });

  it("locks adding a role above the actor or with a flag they lack", () => {
    expect(addLock(who("max"), regs, ranked)).toBeNull();
    expect(addLock(who("max"), mods, ranked)).toBe("lockedRank");
    expect(addLock(who("max"), admins, ranked)).toBe("lockedRank");
    // Max may edit Gäste but does not hold its send_files.
    expect(addLock(who("max"), guests, ranked)).toBe("notHeld");
    expect(addLock(who("lena"), admins, ranked)).toBeNull();
  });

  it("locks a remove above the actor or of their own last manage_server", () => {
    expect(removeLock(who("max"), regs, who("mira"), ranked)).toBeNull();
    expect(removeLock(who("max"), mods, who("mo"), ranked)).toBe("lockedRank");
    // Kai manages the server only through Helfer: not from himself.
    expect(removeLock(who("kai"), helpers, who("kai"), ranked)).toBe(
      "ownManageServer",
    );
    expect(removeLock(who("ari"), helpers, who("kai"), ranked)).toBeNull();
    // Max keeps manage_server through Moderation.
    const max = { ...ranked, roles: [...ranked.roles, role("r-x", "X", 5)] };
    const withX = {
      ...max,
      members: max.members.map((m) =>
        m.user_id === "max" ? { ...m, role_ids: [...m.role_ids, "r-x"] } : m,
      ),
    };
    expect(
      removeLock(actorIn(withX, "max"), role("r-x", "X", 5), who("max"), withX),
    ).toBeNull();
  });
});

describe("a role's members (GEL-88)", () => {
  const regs = role("r-reg", "Stammgäste", 0, "green");
  const people: ServerDetail = {
    ...server,
    roles: [regs],
    members: [
      // The owner holds no custom role, even with a stale id.
      member("lena", ["r-reg"], "owner"),
      { ...member("mira", ["r-reg"]), name: "Mira" },
      { ...member("max"), name: "Max Mustermann" },
      { ...member("ada"), name: "Ada" },
      { ...member("tom", ["r-reg"]), name: "Tom" },
    ],
  };
  const ids = (members: Member[]) => members.map((m) => m.user_id);

  it("lists the holders in member list order, never the owner", () => {
    expect(ids(roleHolders(regs, people))).toEqual(["mira", "tom"]);
    expect(roleHolders(role("r-none", "Leer", 1), people)).toEqual([]);
  });

  it("offers who does not hold it yet, never the owner", () => {
    expect(ids(roleCandidates(regs, people, ""))).toEqual(["max", "ada"]);
  });

  it("finds candidates by a part of the name, ignoring case and spaces", () => {
    expect(ids(roleCandidates(regs, people, "  muster "))).toEqual(["max"]);
    expect(ids(roleCandidates(regs, people, "A"))).toEqual(["max", "ada"]);
    expect(roleCandidates(regs, people, "lena")).toEqual([]);
    expect(roleCandidates(regs, people, "mira")).toEqual([]);
  });

  it("matches a search anywhere in a name", () => {
    expect(matchesQuery("Stammgäste", "GÄST")).toBe(true);
    expect(matchesQuery("Stammgäste", "gaste")).toBe(true);
    expect(matchesQuery("Café", "CAFE")).toBe(true);
    expect(matchesQuery("Stammgäste", "")).toBe(true);
    expect(matchesQuery("Stammgäste", "Admin")).toBe(false);
  });
});

describe("asking before a switch (GEL-325)", () => {
  // Everyone may talk; Gäste may go live too, and so may Lena (owner).
  const guests = role("r-guest", "Gäste", 1, "pink", ["go_live"]);
  const crew = role("r-crew", "Crew", 0, "amber", ["go_live", "join_voice"]);
  const voice: ServerDetail = {
    ...server,
    member_permissions: ["send_messages", "join_voice"],
    roles: [guests, crew],
    members: [
      member("lena", [], "owner"),
      member("mira", ["r-guest"]),
      member("tom", ["r-guest"]),
      member("kai", ["r-guest", "r-crew"]),
      member("ada"),
    ],
  };
  const seat = { channelId: "v1" };

  it("counts who sits in voice and loses the flag by the switch", () => {
    const inVoice = { mira: seat, tom: seat, ada: seat };
    expect(voiceLosses(voice, inVoice, "r-guest", "go_live")).toBe(2);
    expect(voiceLosses(voice, inVoice, BASE_ROLE, "join_voice")).toBe(3);
    expect(voiceLosses(voice, { mira: seat }, "r-guest", "go_live")).toBe(1);
  });

  it("asks before taking speak or camera, not voice activity (GEL-84)", () => {
    const talking: ServerDetail = {
      ...voice,
      member_permissions: ["join_voice", "speak", "camera", "voice_activity"],
    };
    const inVoice = { mira: seat, ada: seat };
    expect(voiceLosses(talking, inVoice, BASE_ROLE, "speak")).toBe(2);
    expect(voiceLosses(talking, inVoice, BASE_ROLE, "camera")).toBe(2);
    expect(voiceLosses(talking, inVoice, BASE_ROLE, "voice_activity")).toBe(0);
  });

  it("skips the owner and who keeps the flag through another role", () => {
    const inVoice = { lena: seat, kai: seat };
    expect(voiceLosses(voice, inVoice, "r-guest", "go_live")).toBe(0);
    expect(voiceLosses(voice, inVoice, BASE_ROLE, "join_voice")).toBe(0);
  });

  it("asks nothing when nobody is in voice, for a flag switched on, or another flag", () => {
    expect(voiceLosses(voice, {}, "r-guest", "go_live")).toBe(0);
    const inVoice = { mira: seat, ada: seat };
    expect(voiceLosses(voice, inVoice, BASE_ROLE, "go_live")).toBe(0);
    expect(voiceLosses(voice, inVoice, BASE_ROLE, "send_messages")).toBe(0);
  });

  it("asks before turning off manage_server on a role the actor holds", () => {
    const admins = role("r-admin", "Admins", 0, "amber", ["manage_server"]);
    const helpers = role("r-help", "Helfer", 1, "violet", ["manage_server"]);
    const managed: ServerDetail = {
      ...server,
      member_permissions: ["manage_server"],
      roles: [admins, helpers],
      members: [member("lena", [], "owner"), member("kai", ["r-help"])],
    };
    const kai = actorIn(managed, "kai");
    expect(ownManageOff(kai, managed, "r-help", "manage_server")).toBe(true);
    expect(ownManageOff(kai, managed, BASE_ROLE, "manage_server")).toBe(true);
    expect(ownManageOff(kai, managed, "r-admin", "manage_server")).toBe(false);
    expect(ownManageOff(kai, managed, "r-help", "send_files")).toBe(false);
    const lena = actorIn(managed, "lena");
    expect(ownManageOff(lena, managed, BASE_ROLE, "manage_server")).toBe(false);
    const off = { ...managed, member_permissions: [] };
    expect(ownManageOff(kai, off, BASE_ROLE, "manage_server")).toBe(false);
  });
});

describe("permission hints", () => {
  // The catalog types require each key in both languages, not that it says
  // something.
  it("explain every permission in both languages", () => {
    for (const locale of ["de", "en"] as const) {
      for (const { key } of PERMISSIONS)
        expect(
          translateIn(locale, serverSettings, `permission.${key}.hint`),
        ).not.toBe("");
    }
  });
});
