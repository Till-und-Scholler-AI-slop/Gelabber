import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import type {
  AuditEntry,
  AuditPage,
  Member,
  ServerDetail,
} from "../servers/types.ts";
import { AuditLog } from "./ServerAuditLog.tsx";

const member = (user_id: string, name: string): Member => ({
  user_id,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: "2026-01-01T00:00:00Z",
  deactivated: false,
  bot: false,
  role: user_id === "lena" ? "owner" : "member",
  role_ids: [],
});
const SERVER: ServerDetail = {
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
  created_at: "2026-01-01T00:00:00Z",
  role: "owner",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [member("lena", "Lena"), member("ada", "Ada")],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};
const ada = { id: "ada", name: "Ada", avatar_url: null };
const entry = (id: number, overrides: Partial<AuditEntry> = {}) => ({
  id,
  action: "channel.update",
  actor: ada,
  user: null,
  target: { id: "c1", name: "chat" },
  changes: { name: { old: "allgemein", new: "chat" } },
  reason: null,
  created_at: "2026-12-16T10:00:00Z",
  ...overrides,
});

/** The audit paths asked for, and what each answers. */
let asked: string[] = [];
let answer: (path: string) => AuditPage | number = () => ({
  entries: [],
  next: null,
});

beforeEach(() => {
  asked = [];
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.test" } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string) => {
      asked.push(url);
      const reply = answer(url);
      return Promise.resolve(
        typeof reply === "number"
          ? new Response(JSON.stringify({ error: "internal" }), {
              status: reply,
              headers: { "Content-Type": "application/json" },
            })
          : new Response(JSON.stringify(reply), {
              headers: { "Content-Type": "application/json" },
            }),
      );
    }),
  );
});

afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

async function show() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  await render(
    <QueryClientProvider client={client}>
      <AuditLog server={SERVER} />
    </QueryClientProvider>,
  );
}

it("lists entries newest first and loads the next page from `next`", async () => {
  answer = (path) =>
    path.includes("before=73")
      ? {
          entries: [
            entry(72, {
              action: "member.ban",
              user: null,
              target: null,
              changes: null,
              reason: "Spam",
            }),
          ],
          next: null,
        }
      : { entries: [entry(74), entry(73, { actor: null })], next: 73 };
  await show();

  await expect
    .element(page.getByText("Ada hat #allgemein in #chat umbenannt").first())
    .toBeVisible();
  await expect
    .element(
      page.getByText("Gelöschtes Konto hat #allgemein in #chat umbenannt"),
    )
    .toBeVisible();
  expect(asked).toEqual(["/api/servers/s1/audit"]);

  await page.getByRole("button", { name: "Mehr laden" }).click();
  await expect
    .element(page.getByText("Ada hat Gelöschtes Konto gesperrt"))
    .toBeVisible();
  await expect.element(page.getByText("Grund: Spam")).toBeVisible();
  expect(asked).toEqual([
    "/api/servers/s1/audit",
    "/api/servers/s1/audit?before=73",
  ]);
  // The last page: nothing more to load.
  await expect
    .element(page.getByRole("button", { name: "Mehr laden" }))
    .not.toBeInTheDocument();
});

it("asks for one person's and one kind's entries", async () => {
  answer = (path) =>
    path.includes("kind=")
      ? { entries: [], next: null }
      : { entries: [entry(74)], next: null };
  await show();
  await expect
    .element(page.getByText("Ada hat #allgemein in #chat umbenannt"))
    .toBeVisible();

  await page.getByRole("combobox", { name: "Person" }).selectOptions("Ada");
  await expect.poll(() => asked.at(-1)).toBe("/api/servers/s1/audit?actor=ada");
  await page.getByRole("combobox", { name: "Art" }).selectOptions("Rollen");
  await expect
    .poll(() => asked.at(-1))
    .toBe("/api/servers/s1/audit?actor=ada&kind=role");
  await expect
    .element(page.getByText("Keine Einträge für diese Auswahl."))
    .toBeVisible();

  await page.getByRole("combobox", { name: "Person" }).selectOptions("Alle");
  await expect.poll(() => asked.at(-1)).toBe("/api/servers/s1/audit?kind=role");
});

it("says when the log could not load, and tries again", async () => {
  let fail = true;
  answer = () => (fail ? 500 : { entries: [], next: null });
  await show();
  await expect
    .element(page.getByText("Das Audit-Log konnte nicht geladen werden."))
    .toBeVisible();

  fail = false;
  await page.getByRole("button", { name: "Erneut versuchen" }).click();
  await expect.element(page.getByText("Noch keine Einträge.")).toBeVisible();
});
