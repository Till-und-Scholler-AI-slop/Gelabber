import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import type { Member, ServerDetail, ServerRole } from "../servers/types.ts";
import { MemberRolePicker } from "./MemberRoles.tsx";

const created_at = "2026-12-01T00:00:00Z";
const role = (id: string, name: string, position: number): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color: "blue",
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
const member = (user_id: string, role_ids: string[]): Member => ({
  user_id,
  name: user_id,
  username: user_id.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: created_at,
  deactivated: false,
  bot: false,
  role: user_id === "lena" ? "owner" : "member",
  role_ids,
});
const NAMES = [
  "Admins",
  "Moderation",
  "Stammgäste",
  "Gäste",
  "Helfer",
  "Streamer",
  "Musik",
  "Spieleabend",
];

function server(count: number): ServerDetail {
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
    role: "owner",
    permissions: ["manage_server"],
    member_permissions: [],
    blocked: false,
    timeout_until: null,
    waiting_until: null,
    joins_pause: null,
    categories: [],
    channels: [],
    members: [member("lena", []), member("mira", [])],
    roles: NAMES.slice(0, count).map((name, at) => role(`r-${at}`, name, at)),
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    channel_notices: [],
    forums: true,
    rules: null,
  };
}

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.test" } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(() =>
      Promise.resolve(
        new Response(JSON.stringify({ csrf_token: "csrf" }), {
          headers: { "Content-Type": "application/json" },
        }),
      ),
    ),
  );
});

afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

async function openPicker(count: number) {
  const detail = server(count);
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <MemberRolePicker
        server={detail}
        member={detail.members[1]!}
        onManage={() => {}}
        trigger="button"
      />
    </QueryClientProvider>,
  );
  await page.getByRole("button", { name: "Rollen bearbeiten" }).click();
}

const rows = () =>
  [...document.querySelectorAll(".role-picker__role")].map(
    (row) => row.textContent,
  );

it("searches the roles from eight on, by any part of the name", async () => {
  await openPicker(8);
  const search = page.getByRole("searchbox", { name: "Rollen suchen" });
  await expect.element(search).toHaveFocus();
  expect(rows()).toEqual(NAMES);

  await search.fill("GÄ");
  expect(rows()).toEqual(["Stammgäste", "Gäste"]);

  await search.fill("Chor");
  expect(rows()).toEqual([]);
  await expect
    .element(page.getByText("Keine Rolle gefunden."))
    .toBeInTheDocument();
});

it("lists fewer roles without a search field", async () => {
  await openPicker(7);
  await expect
    .element(page.getByRole("checkbox", { name: "Admins" }))
    .toBeInTheDocument();
  await expect
    .element(page.getByRole("searchbox", { name: "Rollen suchen" }))
    .not.toBeInTheDocument();
});
