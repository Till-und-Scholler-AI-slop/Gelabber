import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type {
  Category,
  Channel,
  Member,
  ServerDetail,
  ServerRole,
} from "../servers/types.ts";

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
}));
// Static markup never opens a popover: show the checklist's content.
vi.mock("./ui/Popover.tsx", () => ({
  Popover: ({ label, children }: { label: string; children: ReactNode }) => (
    <div role="dialog" aria-label={label}>
      {children}
    </div>
  ),
}));

import {
  categoryRequest,
  channelRequest,
  channelsToAlign,
} from "../servers/channelRequest.ts";
import { CategoryDialog, ChannelDialog } from "./ServerDialogs.tsx";

const created_at = "2026-11-01T00:00:00Z";
const role = (
  id: string,
  name: string,
  position: number,
  color: ServerRole["color"],
): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color,
  color2: null,
  icon: null,
  permissions: [],
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at,
});
const channel = (limited: boolean, role_ids: string[] = []): Channel => ({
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
});
const server = (roles: ServerRole[]): ServerDetail => ({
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
  role: "owner",
  permissions: ["manage_channels"],
  member_permissions: ["view_channels"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [],
  roles,
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});
const person = (
  user_id: string,
  role_ids: string[] = [],
  role: Member["role"] = "member",
): Member => ({
  user_id,
  name: user_id,
  username: user_id.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: created_at,
  deactivated: false,
  bot: false,
  role,
  role_ids,
});
const withRoles = server([
  role("r-reg", "Stammgäste", 1, "green"),
  role("r-mod", "Moderation", 0, "blue"),
]);

function render(
  detail: ServerDetail,
  state: Parameters<typeof ChannelDialog>[0]["state"],
) {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <ChannelDialog server={detail} state={state} onClose={() => {}} />
    </QueryClientProvider>,
  );
}

/** One field's checklist: from its popover to the next field's. */
function checklist(html: string, label: string): string {
  const start = html.indexOf(`aria-label="${label}"`);
  const next = html.indexOf('role="dialog"', start);
  return html.slice(start, next < 0 ? undefined : next);
}

afterEach(() => setLocale("de"));

describe("Zugriff in the channel dialog", () => {
  it("follows Kategorie, reads the roles and keeps its hint under it", () => {
    const html = render(withRoles, {
      mode: "edit",
      channel: channel(true, ["r-reg", "r-mod"]),
    });
    expect(html.indexOf(">Kategorie</label>")).toBeLessThan(
      html.indexOf(">Zugriff</label>"),
    );
    // A button named by its label, like the select above it.
    expect(html).toMatch(
      /<label for="([^"]+)" class="ui-label">Zugriff<\/label><span class="ui-select"><button id="\1" type="button"/,
    );
    // The roles in position order.
    expect(html).toContain(">Moderation, Stammgäste</span></button>");
    expect(html).toContain(
      "Nur diese Rollen sehen den Kanal. Mit „Alle Mitglieder“ sieht ihn jeder auf dem Server.",
    );
  });

  it("lists Alle Mitglieder and then the roles, checked as the channel is", () => {
    const html = render(withRoles, {
      mode: "edit",
      channel: channel(true, ["r-reg"]),
    });
    const list = checklist(html, "Zugriff");
    const order = ["Alle Mitglieder", "Moderation", "Stammgäste"].map((name) =>
      list.indexOf(`</span>${name}</span>`),
    );
    expect(order.every((at) => at > 0)).toBe(true);
    expect([...order].sort((a, b) => a - b)).toEqual(order);
    const checked = [...list.matchAll(/<input type="checkbox"[^>]*>/g)].map(
      ([input]) => input.includes("checked"),
    );
    expect(checked).toEqual([false, false, false, true]);
  });

  it("offers Nur Inhaber after Alle Mitglieder, checked for a channel without roles or members (GEL-99)", () => {
    const list = checklist(
      render(withRoles, { mode: "edit", channel: channel(true) }),
      "Zugriff",
    );
    expect(list.indexOf("</span>Alle Mitglieder</span>")).toBeLessThan(
      list.indexOf("</span>Nur Inhaber</span>"),
    );
    expect(list.indexOf("</span>Nur Inhaber</span>")).toBeLessThan(
      list.indexOf("</span>Moderation</span>"),
    );
    const checked = [...list.matchAll(/<input type="checkbox"[^>]*>/g)].map(
      ([input]) => input.includes("checked"),
    );
    expect(checked).toEqual([false, true, false, false]);
  });

  it("links where roles come from to Server settings > Rollen, for who sees that section (GEL-99)", () => {
    const list = checklist(
      render(withRoles, { mode: "edit", channel: channel(true, ["r-reg"]) }),
      "Zugriff",
    );
    expect(list).toContain(
      '<a href="/s/s1/settings#server-settings-rollen">Rollen legst du in den Servereinstellungen an.</a>',
    );
    // Without manage_server there is no Rollen section: plain text.
    const plain = checklist(
      render(
        { ...withRoles, role: "member", permissions: ["manage_channels"] },
        { mode: "edit", channel: channel(true, ["r-reg"]) },
      ),
      "Zugriff",
    );
    expect(plain).toContain("Rollen legst du in den Servereinstellungen an.");
    expect(plain).not.toContain("<a ");
  });

  it("reads Alle Mitglieder for an open channel and Nur Inhaber without roles", () => {
    expect(
      render(withRoles, { mode: "edit", channel: channel(false) }),
    ).toContain(">Alle Mitglieder</span></button>");
    expect(
      render(withRoles, { mode: "edit", channel: channel(true) }),
    ).toContain(">Nur Inhaber</span></button>");
  });

  it("offers only Alle Mitglieder and where roles come from on a server without roles", () => {
    const html = render(server([]), { mode: "create", categoryId: null });
    const list = checklist(html, "Zugriff");
    expect(list.match(/type="checkbox"/g)).toHaveLength(2);
    expect(list).toContain("Alle Mitglieder");
    expect(list).toContain("Nur Inhaber");
    expect(list).toContain("Rollen legst du in den Servereinstellungen an.");
  });

  it("is in English too", () => {
    setLocale("en");
    const html = render(server([]), { mode: "create", categoryId: null });
    expect(html).toContain(">Access</label>");
    expect(html).toContain(">All members</span></button>");
    expect(html).toContain(
      "Only these roles see the channel. With “All members” everyone on the server sees it.",
    );
    expect(html).toContain("You create roles in the server settings.");
  });
});

describe("Schreiben and Sprechen in the channel dialog (GEL-92)", () => {
  const limitedSend = (send_role_ids: string[]): Channel => ({
    ...channel(false),
    send_limited: true,
    send_role_ids,
  });

  it("follows Zugriff with Schreiben for a text channel, everyone who sees it by default", () => {
    const html = render(withRoles, { mode: "create", categoryId: null });
    expect(html.indexOf(">Zugriff</label>")).toBeLessThan(
      html.indexOf(">Schreiben</label>"),
    );
    expect(html).not.toContain(">Sprechen</label>");
    expect(html).toMatch(
      /<label for="([^"]+)" class="ui-label">Schreiben<\/label><span class="ui-select"><button id="\1" type="button"/,
    );
    expect(html).toContain(">Alle, die den Kanal sehen</span></button>");
    const list = checklist(html, "Schreiben");
    const order = ["Alle, die den Kanal sehen", "Moderation", "Stammgäste"].map(
      (name) => list.indexOf(`</span>${name}</span>`),
    );
    expect(order.every((at) => at > 0)).toBe(true);
    expect([...order].sort((a, b) => a - b)).toEqual(order);
  });

  it("reads Sprechen for a voice channel", () => {
    const html = render(withRoles, {
      mode: "edit",
      channel: { ...limitedSend(["r-reg"]), kind: "voice" },
    });
    expect(html).toContain(">Sprechen</label>");
    expect(html).not.toContain(">Schreiben</label>");
    const list = checklist(html, "Sprechen");
    const checked = [...list.matchAll(/<input type="checkbox"[^>]*>/g)].map(
      ([input]) => input.includes("checked"),
    );
    // Alle, die den Kanal sehen; Nur Administratoren; the roles.
    expect(checked).toEqual([false, false, false, true]);
  });

  it("reads the limited roles, or Nur Administratoren when none is left", () => {
    expect(
      render(withRoles, {
        mode: "edit",
        channel: limitedSend(["r-reg", "r-mod"]),
      }),
    ).toContain(">Moderation, Stammgäste</span></button>");
    expect(
      render(withRoles, { mode: "edit", channel: limitedSend([]) }),
    ).toContain(">Nur Administratoren</span></button>");
  });

  it("is in English too", () => {
    setLocale("en");
    const html = render(server([]), { mode: "create", categoryId: null });
    expect(html).toContain(">Write</label>");
    expect(html).toContain(">Everyone who sees the channel</span></button>");
  });
});

describe("the category dialog (GEL-95)", () => {
  const planung: Category = {
    id: "cat",
    server_id: "s1",
    name: "Planung",
    created_at,
    limited: true,
    role_ids: ["r-mod"],
    send_limited: false,
    send_role_ids: [],
  };
  const inPlanung = (id: string, limited: boolean): Channel => ({
    ...channel(limited, limited ? ["r-mod"] : []),
    id,
    name: id,
    category_id: "cat",
  });
  const renderCategory = (
    channels: Channel[],
    state: Parameters<typeof CategoryDialog>[0]["state"],
  ) =>
    renderToStaticMarkup(
      <QueryClientProvider client={new QueryClient()}>
        <CategoryDialog
          server={{ ...withRoles, categories: [planung], channels }}
          state={state}
          onClose={() => {}}
        />
      </QueryClientProvider>,
    );

  it("offers Zugriff and Schreiben und Sprechen, saying they are for new channels", () => {
    const html = renderCategory([], { mode: "create" });
    expect(html.indexOf(">Zugriff</label>")).toBeLessThan(
      html.indexOf(">Schreiben und Sprechen</label>"),
    );
    expect(html).toContain(
      "Neue Kanäle in dieser Kategorie übernehmen diese Auswahl.",
    );
    expect(html).toContain(
      "Für neue Kanäle: wer in Textkanälen schreibt und in Sprachkanälen spricht.",
    );
    expect(html).toContain(">Alle, die den Kanal sehen</span></button>");
  });

  it("starts from the category's lists when editing it", () => {
    const html = renderCategory([], { mode: "edit", category: planung });
    expect(html).toContain(">Moderation</span></button>");
  });

  it("offers to apply to the channels that differ, unchecked and named", () => {
    const html = renderCategory(
      [
        inPlanung("termine", true),
        inPlanung("lager", false),
        inPlanung("kiste", false),
      ],
      { mode: "edit", category: planung },
    );
    expect(html).toContain("Auch auf 2 Kanäle übertragen");
    const box = html.match(/<input type="checkbox"[^>]*aria-describedby[^>]*>/);
    expect(box?.[0]).not.toContain("checked");
    expect(html).toMatch(/<li>.*lager<\/li><li>.*kiste<\/li><\/ul>/);
    expect(html).not.toMatch(/<li>.*termine<\/li>/);
    expect(
      renderCategory([inPlanung("lager", false)], {
        mode: "edit",
        category: planung,
      }),
    ).toContain("Auch auf 1 Kanal übertragen");
  });

  it("offers nothing to apply when every channel matches, or on create", () => {
    expect(
      renderCategory([inPlanung("termine", true)], {
        mode: "edit",
        category: planung,
      }),
    ).not.toContain("übertragen");
    expect(
      renderCategory([inPlanung("lager", false)], { mode: "create" }),
    ).not.toContain("übertragen");
  });

  it("is in English too", () => {
    setLocale("en");
    const html = renderCategory(
      [inPlanung("lager", false), inPlanung("kiste", false)],
      { mode: "edit", category: planung },
    );
    expect(html).toContain(">Write and speak</label>");
    expect(html).toContain(
      "New channels in this category start with this selection.",
    );
    expect(html).toContain(
      "For new channels: who writes in text channels and speaks in voice channels.",
    );
    expect(html).toContain("Also apply to 2 channels");
    expect(
      renderCategory([inPlanung("lager", false)], {
        mode: "edit",
        category: planung,
      }),
    ).toContain("Also apply to 1 channel<");
  });
});

describe("Einzelne Mitglieder and Sehen den Kanal (GEL-99)", () => {
  const admins: ServerRole = {
    ...role("r-adm", "Admins", 2, "amber"),
    permissions: ["administrator"],
  };
  const team: ServerDetail = {
    ...withRoles,
    roles: [...withRoles.roles, admins],
    members: [
      person("lena", [], "owner"),
      person("ida", ["r-adm"]),
      person("jonas", ["r-mod"]),
      person("mira", ["r-reg"]),
      person("ada"),
    ],
  };
  const limited = { ...channel(true, ["r-mod"]), member_ids: ["ada"] };

  it("lists the single members of a limited channel with a remove button", () => {
    const html = render(team, { mode: "edit", channel: limited });
    expect(html).toContain(">Einzelne Mitglieder</span>");
    expect(html).toContain('aria-label="ada entfernen"');
    expect(html).toContain(">Mitglied hinzufügen</button>");
    // Not in an open channel.
    expect(
      render(team, { mode: "edit", channel: channel(false) }),
    ).not.toContain("Einzelne Mitglieder");
  });

  it("lists who sees the channel, the owner and administrators first and marked", () => {
    const html = render(team, { mode: "edit", channel: limited });
    const start = html.indexOf(">Sehen den Kanal (4)</span>");
    expect(start).toBeGreaterThan(0);
    const list = html.slice(start, html.indexOf("</ul>", start));
    const names = [
      ...list.matchAll(/class="channel-seen-by__name">([^<]+)</g),
    ].map(([, name]) => name);
    expect(names).toEqual(["lena", "ida", "jonas", "ada"]);
    expect(list).toContain('role="img" aria-label="Inhaber"');
    expect(list).toContain('class="channel-seen-by__mark">Administrator<');
  });

  it("says Alle {n} Mitglieder while it is open to everyone", () => {
    const html = render(team, { mode: "edit", channel: channel(false) });
    expect(html).toContain(">Sehen den Kanal</span>");
    expect(html).toContain(">Alle 5 Mitglieder</p>");
    expect(html).not.toContain("channel-seen-by__list");
  });

  it("is in English too", () => {
    setLocale("en");
    const html = render(team, { mode: "edit", channel: limited });
    expect(html).toContain(">Individual members</span>");
    expect(html).toContain(">Who sees the channel (4)</span>");
  });
});

describe("channelRequest", () => {
  const only = (roles: string[], members: string[] = []) => ({
    roles,
    members,
  });
  const spiele = { id: "spiele", name: "spiele", kind: "text" as const };
  const form = {
    name: "spiele",
    kind: "text" as const,
    categoryId: "cat",
    initialAccess: null,
    access: null,
    initialSend: null,
    send: null,
    roles: [{ id: "r-mod" }, { id: "r-reg" }],
    members: [{ user_id: "lena" }, { user_id: "ada" }],
  };

  it("sends who sees it with every field of the list, in one call with the others", () => {
    expect(
      channelRequest(spiele, {
        ...form,
        access: only(["r-mod", "r-reg"], ["ada"]),
      }),
    ).toEqual({
      mode: "edit",
      id: "spiele",
      patch: {
        name: "spiele",
        category_id: "cat",
        limited: true,
        role_ids: ["r-mod", "r-reg"],
        member_ids: ["ada"],
      },
    });
    expect(
      channelRequest(null, {
        ...form,
        categoryId: "",
        access: only(["r-mod"]),
      }),
    ).toEqual({
      mode: "create",
      input: {
        name: "spiele",
        kind: "text",
        category_id: null,
        limited: true,
        role_ids: ["r-mod"],
        member_ids: [],
        send_limited: false,
        send_role_ids: [],
      },
    });
  });

  it("sends limited false when a limited channel opens to Alle Mitglieder", () => {
    const request = channelRequest(spiele, {
      ...form,
      initialAccess: only(["r-mod"], ["ada"]),
      access: null,
    });
    expect(request.mode === "edit" && request.patch).toMatchObject({
      limited: false,
      role_ids: [],
      member_ids: [],
    });
  });

  it("sends Nur Inhaber as limited with no roles and no members (GEL-99)", () => {
    const request = channelRequest(spiele, {
      ...form,
      initialAccess: only(["r-mod"]),
      access: only([]),
    });
    expect(request.mode === "edit" && request.patch).toMatchObject({
      limited: true,
      role_ids: [],
      member_ids: [],
    });
  });

  it("drops roles deleted and members gone while the dialog was open, and stays limited", () => {
    const edit = channelRequest(spiele, {
      ...form,
      initialAccess: only(["r-old"]),
      access: only(["r-old", "r-mod"], ["ada", "gone"]),
    });
    expect(edit.mode === "edit" && edit.patch).toMatchObject({
      limited: true,
      role_ids: ["r-mod"],
      member_ids: ["ada"],
    });
    // Only gone ones chosen: the list stays limited instead of opening.
    const create = channelRequest(null, {
      ...form,
      access: only(["r-old"], ["gone"]),
    });
    expect(create.mode === "create" && create.input).toMatchObject({
      limited: true,
      role_ids: [],
      member_ids: [],
    });
    // A channel whose roles are all gone, left alone, stays as it is.
    const kept = channelRequest(spiele, {
      ...form,
      initialAccess: only(["r-old"]),
      access: only(["r-old"]),
    });
    expect(kept.mode === "edit" && "limited" in kept.patch).toBe(false);
  });

  it("sends who writes or speaks with its flag and roles (GEL-92)", () => {
    const edit = channelRequest(spiele, { ...form, send: only(["r-mod"]) });
    expect(edit.mode === "edit" && edit.patch).toEqual({
      name: "spiele",
      category_id: "cat",
      send_limited: true,
      send_role_ids: ["r-mod"],
    });
    const opened = channelRequest(spiele, {
      ...form,
      initialSend: only(["r-mod"]),
      send: null,
    });
    expect(opened.mode === "edit" && opened.patch).toMatchObject({
      send_limited: false,
      send_role_ids: [],
    });
    const create = channelRequest(null, {
      ...form,
      kind: "voice",
      send: only(["r-reg"]),
    });
    expect(create.mode === "create" && create.input).toMatchObject({
      send_limited: true,
      send_role_ids: ["r-reg"],
    });
    // Nur Administratoren, chosen or left by deleted roles.
    const admins = channelRequest(spiele, {
      ...form,
      initialSend: only(["r-mod"]),
      send: only(["r-old"]),
    });
    expect(admins.mode === "edit" && admins.patch).toMatchObject({
      send_limited: true,
      send_role_ids: [],
    });
  });

  it("leaves a list out of an edit while it is unchanged", () => {
    const edit = channelRequest(spiele, {
      ...form,
      initialAccess: only([], ["ada"]),
      access: only([], ["ada"]),
      initialSend: only([]),
      send: only([]),
    });
    expect(edit.mode === "edit" && edit.patch).toEqual({
      name: "spiele",
      category_id: "cat",
    });
  });

  it("sends a starter channel's name only when it is a new one, and it then stops being one (GEL-115)", () => {
    const patch = (row: { name: string; starter_key?: string }, name: string) =>
      channelRequest({ ...spiele, ...row }, { ...form, name });
    const general = { name: "allgemein", starter_key: "general" };
    const kept = patch(general, "allgemein");
    expect(kept.mode === "edit" && kept.patch).toEqual({ category_id: "cat" });
    // "general" may be what the server stored, in its creator's language.
    const renamed = patch(general, "general");
    expect(renamed.mode === "edit" && renamed.patch).toEqual({
      name: "general",
      starter_key: "",
      category_id: "cat",
    });
  });

  it("sends both lists of a new channel as the dialog shows them, its category's unless edited (GEL-95)", () => {
    const open = channelRequest(null, form);
    expect(open.mode === "create" && open.input).toEqual({
      name: "spiele",
      kind: "text",
      category_id: "cat",
      limited: false,
      role_ids: [],
      member_ids: [],
      send_limited: false,
      send_role_ids: [],
    });
    // A category list whose roles are all gone: still limited, now to the
    // owner and administrators, never open.
    const ownerOnly = channelRequest(null, {
      ...form,
      access: only([]),
      send: only([]),
    });
    expect(ownerOnly.mode === "create" && ownerOnly.input).toMatchObject({
      limited: true,
      role_ids: [],
      member_ids: [],
      send_limited: true,
      send_role_ids: [],
    });
  });
});

describe("categoryRequest (GEL-95)", () => {
  const only = (roles: string[]) => ({ roles, members: [] });
  const form = {
    name: "Planung",
    initialAccess: null,
    access: null,
    initialSend: null,
    send: null,
    roles: [{ id: "r-mod" }, { id: "r-reg" }],
    channelIds: [],
  };
  const planung = { id: "cat", name: "Planung" };

  it("creates a category with its role lists and flags, an open one left out", () => {
    expect(
      categoryRequest(null, { ...form, access: only(["r-mod"]), send: null }),
    ).toEqual({
      mode: "create",
      input: { name: "Planung", limited: true, role_ids: ["r-mod"] },
    });
  });

  it("sends Nur Inhaber as limited without roles, and drops deleted roles without opening (GEL-99)", () => {
    expect(categoryRequest(null, { ...form, access: only([]) })).toEqual({
      mode: "create",
      input: { name: "Planung", limited: true, role_ids: [] },
    });
    expect(
      categoryRequest(planung, {
        ...form,
        initialAccess: only(["r-mod"]),
        access: only(["r-old"]),
      }),
    ).toEqual({
      mode: "edit",
      id: "cat",
      patch: { limited: true, role_ids: [] },
      channelIds: [],
    });
  });

  it("patches only what changed, and sends nothing when nothing did", () => {
    expect(
      categoryRequest(planung, {
        ...form,
        name: "Termine",
        initialSend: only(["r-reg"]),
        send: null,
      }),
    ).toEqual({
      mode: "edit",
      id: "cat",
      patch: { name: "Termine", send_limited: false, send_role_ids: [] },
      channelIds: [],
    });
    expect(categoryRequest(planung, { ...form, name: " Planung " })).toBe(null);
    const starter = { ...planung, starter_key: "text_channels" };
    expect(categoryRequest(starter, form)).toBe(null);
    expect(
      categoryRequest(starter, { ...form, name: "Termine" }),
    ).toMatchObject({ patch: { name: "Termine", starter_key: "" } });
  });

  it("applies to the checked channels even when the category is unchanged", () => {
    expect(
      categoryRequest(planung, { ...form, channelIds: ["termine", "lager"] }),
    ).toEqual({
      mode: "edit",
      id: "cat",
      patch: {},
      channelIds: ["termine", "lager"],
    });
  });
});

describe("channelsToAlign (GEL-95)", () => {
  const only = (roles: string[]) => ({ roles, members: [] });
  const roles = [{ id: "r-mod" }, { id: "r-reg" }];
  const of = (
    id: string,
    category_id: string | null,
    access: string[] | null,
    send: string[] | null,
  ): Channel => ({
    ...channel(access !== null, access ?? []),
    id,
    name: id,
    category_id,
    send_limited: send !== null,
    send_role_ids: send ?? [],
  });
  const channels = [
    of("gleich", "cat", ["r-mod"], null),
    of("offen", "cat", null, null),
    of("laut", "cat", ["r-mod"], ["r-reg"]),
    of("anderswo", "other", null, null),
    of("ohne", null, null, null),
  ];

  it("lists the category's channels that differ in who sees or who talks", () => {
    const ids = channelsToAlign(channels, "cat", {
      access: only(["r-mod"]),
      send: null,
      roles,
    }).map((ch) => ch.id);
    expect(ids).toEqual(["offen", "laut"]);
  });

  it("counts a channel with single members as differing (GEL-99)", () => {
    const ids = channelsToAlign(
      [{ ...of("mit-ada", "cat", ["r-mod"], null), member_ids: ["ada"] }],
      "cat",
      { access: only(["r-mod"]), send: null, roles },
    ).map((ch) => ch.id);
    expect(ids).toEqual(["mit-ada"]);
  });

  it("compares role sets, not order, and ignores roles deleted since", () => {
    const ids = channelsToAlign(
      [of("beide", "cat", ["r-reg", "r-mod"], null)],
      "cat",
      { access: only(["r-mod", "r-old", "r-reg"]), send: null, roles },
    ).map((ch) => ch.id);
    expect(ids).toEqual([]);
  });
});
