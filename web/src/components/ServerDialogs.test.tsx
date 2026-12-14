import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { Channel, ServerDetail, ServerRole } from "../servers/types.ts";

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

import { channelRequest } from "../servers/channelRequest.ts";
import { ChannelDialog } from "./ServerDialogs.tsx";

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
  permissions: [],
  position,
  hoist: false,
  mentionable: false,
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
});
const server = (roles: ServerRole[]): ServerDetail => ({
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "lena",
  created_at,
  role: "owner",
  permissions: ["manage_channels"],
  member_permissions: [],
  blocked: false,
  categories: [],
  channels: [],
  members: [],
  roles,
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
    expect(checked).toEqual([false, false, true]);
    expect(list).not.toContain("Servereinstellungen");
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
    expect(list.match(/type="checkbox"/g)).toHaveLength(1);
    expect(list).toContain("Alle Mitglieder");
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
    expect(checked).toEqual([false, false, true]);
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

describe("channelRequest", () => {
  const form = {
    name: "spiele",
    kind: "text" as const,
    categoryId: "cat",
    initialAccess: null,
    access: null,
    initialSend: null,
    send: null,
    roles: [{ id: "r-mod" }, { id: "r-reg" }],
  };

  it("sends the chosen roles with the other fields in one call", () => {
    expect(
      channelRequest({ id: "spiele" }, { ...form, access: ["r-mod", "r-reg"] }),
    ).toEqual({
      mode: "edit",
      id: "spiele",
      patch: {
        name: "spiele",
        category_id: "cat",
        role_ids: ["r-mod", "r-reg"],
      },
    });
    expect(
      channelRequest(null, { ...form, categoryId: "", access: ["r-mod"] }),
    ).toEqual({
      mode: "create",
      input: {
        name: "spiele",
        kind: "text",
        category_id: null,
        role_ids: ["r-mod"],
      },
    });
  });

  it("sends [] when a limited channel opens to Alle Mitglieder", () => {
    const request = channelRequest(
      { id: "spiele" },
      { ...form, initialAccess: ["r-mod"], access: null },
    );
    expect(request.mode === "edit" && request.patch.role_ids).toEqual([]);
  });

  it("drops roles deleted while the dialog was open", () => {
    const edit = channelRequest(
      { id: "spiele" },
      { ...form, initialAccess: ["r-old"], access: ["r-old", "r-mod"] },
    );
    expect(edit.mode === "edit" && edit.patch.role_ids).toEqual(["r-mod"]);
    // Only deleted roles chosen: the server refuses instead of `[]` opening it.
    const create = channelRequest(null, { ...form, access: ["r-old"] });
    expect(create.mode === "create" && create.input.role_ids).toEqual([
      "r-old",
    ]);
    // A channel whose roles are all gone, left alone, stays as it is.
    const kept = channelRequest(
      { id: "spiele" },
      { ...form, initialAccess: ["r-old"], access: ["r-old"] },
    );
    expect(kept.mode === "edit" && kept.patch.role_ids).toBeUndefined();
  });

  it("sends who writes or speaks with the same rules as access (GEL-92)", () => {
    const edit = channelRequest({ id: "spiele" }, { ...form, send: ["r-mod"] });
    expect(edit.mode === "edit" && edit.patch).toEqual({
      name: "spiele",
      category_id: "cat",
      send_role_ids: ["r-mod"],
    });
    const opened = channelRequest(
      { id: "spiele" },
      { ...form, initialSend: ["r-mod"], send: null },
    );
    expect(opened.mode === "edit" && opened.patch.send_role_ids).toEqual([]);
    const create = channelRequest(null, {
      ...form,
      kind: "voice",
      send: ["r-reg"],
    });
    expect(create.mode === "create" && create.input.send_role_ids).toEqual([
      "r-reg",
    ]);
    // A list whose roles are all gone, left alone, stays as it is.
    const kept = channelRequest(
      { id: "spiele" },
      { ...form, initialSend: [], send: [] },
    );
    expect(kept.mode === "edit" && kept.patch.send_role_ids).toBeUndefined();
    // Only deleted roles chosen: the server refuses rather than it opening.
    const gone = channelRequest(
      { id: "spiele" },
      { ...form, initialSend: ["r-mod"], send: ["r-old"] },
    );
    expect(gone.mode === "edit" && gone.patch.send_role_ids).toEqual(["r-old"]);
  });

  it("leaves access out while it is unchanged", () => {
    const edit = channelRequest(
      { id: "spiele" },
      { ...form, initialAccess: [], access: [] },
    );
    expect(edit.mode === "edit" && edit.patch.role_ids).toBeUndefined();
    const create = channelRequest(null, form);
    expect(create.mode === "create" && create.input.role_ids).toBeUndefined();
  });
});
