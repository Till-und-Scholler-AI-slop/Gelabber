// "Erste Schritte" on the owner's overview (GEL-115).

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import { useKeptSteps } from "../servers/firstSteps.ts";
import type { Channel, Member, ServerDetail } from "../servers/types.ts";
import { FirstSteps } from "./FirstSteps.tsx";

const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => navigate }));

const DAY = 24 * 60 * 60 * 1000;
const created_at = new Date(Date.now() - DAY).toISOString();
/** The API makes the first channels a moment after their server. */
const moment = (ms: number) =>
  new Date(Date.parse(created_at) + ms).toISOString();
const channel = (id: string, created: string): Channel => ({
  id,
  server_id: "s1",
  category_id: null,
  name: id,
  kind: "text",
  created_at: created,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});
const NEW: ServerDetail = {
  default_notify_level: "all",
  afk_channel_id: null,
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
  afk_timeout_s: 900,
  id: "s1",
  name: "Werkstatt",
  owner_id: "u1",
  icon_url: null,
  created_at,
  role: "owner",
  permissions: ["manage_channels", "manage_server", "create_invites"],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [channel("allgemein", moment(3)), channel("Wohnzimmer", moment(5))],
  members: [{ user_id: "u1", name: "Ada" } as Member],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};
const DONE: ServerDetail = {
  ...NEW,
  icon_url: "/api/server-icons/1",
  welcome: { text: "Hallo", updated_at: created_at },
  channels: [...NEW.channels, channel("spiele", moment(5000))],
  members: [...NEW.members, { user_id: "u2", name: "Bea" } as Member],
};

beforeEach(() => {
  navigate.mockReset();
  useKeptSteps.setState({ byUser: {} });
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
});

const list = page.getByRole("region", { name: "Erste Schritte" });
const step = (name: string | RegExp) => list.getByRole("button", { name });

async function open(server: ServerDetail) {
  const wrap = (shown: ServerDetail) => (
    <QueryClientProvider client={new QueryClient()}>
      <FirstSteps server={shown} />
    </QueryClientProvider>
  );
  const screen = await render(wrap(server));
  return (next: ServerDetail) => screen.rerender(wrap(next));
}

it("leads from each step to where it is done", async () => {
  // Room for the whole channel dialog.
  await page.viewport(1000, 1600);
  await open(NEW);
  await step("Serverbild festlegen").click();
  expect(navigate).toHaveBeenLastCalledWith({
    to: "/s/$serverId/settings",
    params: { serverId: "s1" },
    hash: "server-settings-allgemein",
  });
  navigate.mockClear();
  await step("Willkommenstext hinzufügen").click();
  expect(navigate).toHaveBeenLastCalledWith({
    to: "/s/$serverId/settings",
    params: { serverId: "s1" },
    hash: "server-settings-allgemein",
  });
  await step("Einstellungen öffnen").click();
  expect(navigate).toHaveBeenLastCalledWith({
    to: "/s/$serverId/settings",
    params: { serverId: "s1" },
    hash: undefined,
  });
  await step("Kanal erstellen").click();
  const dialog = page.getByRole("dialog", { name: "Kanal erstellen" });
  await expect.element(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Abbrechen" }).click();
  await step("Leute einladen").click();
  await expect
    .element(page.getByRole("dialog", { name: /einladen/i }))
    .toBeVisible();
});

it("ticks what is done, and goes once everything is", async () => {
  const show = await open(NEW);
  await expect.element(step("Leute einladen")).toBeVisible();
  await expect.element(step(/Erledigt/)).not.toBeInTheDocument();
  await show(DONE);
  for (const name of [
    "Leute einladen Erledigt",
    "Serverbild festlegen Erledigt",
    "Willkommenstext hinzufügen Erledigt",
    "Kanal erstellen Erledigt",
  ])
    await expect.element(step(name)).toBeVisible();
  await expect
    .element(step("Einstellungen öffnen Erledigt"))
    .not.toBeInTheDocument();

  useKeptSteps.getState().keep("u1", "s1", { openedSettings: true });
  await expect.element(list).not.toBeInTheDocument();
});

it("stays away once the owner hid it", async () => {
  const show = await open(NEW);
  await list.getByRole("button", { name: "Ausblenden" }).click();
  await expect.element(list).not.toBeInTheDocument();
  // Kept on the device for this server alone.
  expect(localStorage.getItem("gelabber.first-steps")).toContain("s1");
  await show({ ...NEW, id: "s2" });
  await expect.element(list).toBeVisible();
});

it("is for the owner of a server younger than 30 days", async () => {
  const show = await open({ ...NEW, role: "member" });
  await expect.element(list).not.toBeInTheDocument();
  await show({
    ...NEW,
    created_at: new Date(Date.now() - 31 * DAY).toISOString(),
  });
  await expect.element(list).not.toBeInTheDocument();
  await show(NEW);
  await expect.element(list).toBeVisible();
});
