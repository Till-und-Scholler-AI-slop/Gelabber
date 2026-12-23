import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => vi.fn(),
}));

import { useSession } from "../auth/store.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import type { Permission, ServerDetail } from "../servers/types.ts";
import { FlaggedMessages } from "./FlaggedMessages.tsx";
import type { Flag, FlagPage } from "./types.ts";

const flag = (id: string, overrides: Partial<Flag> = {}): Flag => ({
  id,
  message_id: `m-${id}`,
  channel_id: "c1",
  reporter: { id: "ada", name: "Ada" },
  reason: "spam",
  details: "Schon die dritte heute.",
  created_at: "2026-12-16T11:00:00Z",
  message_exists: true,
  snapshot: {
    message_id: `m-${id}`,
    author: { id: "bea", name: "Bea", avatar_url: null },
    content: "Kauft billige Uhren!",
    attachments: [],
    created_at: "2026-12-16T10:59:00Z",
    edited_at: null,
    server: { id: "s1", name: "Filmclub" },
    channel: { id: "c1", name: "allgemein" },
  },
  ...overrides,
});

const server = (permissions: Permission[]): ServerDetail => ({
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
  name: "Filmclub",
  owner_id: "lena",
  created_at: "2026-01-01T00:00:00Z",
  role: "member",
  permissions,
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
});

let open: FlagPage;

beforeEach(() => {
  open = {
    total: 2,
    flags: [flag("f1"), flag("f2", { message_exists: false, reporter: null })],
  };
  sent.api.mockReset();
  sent.api.mockImplementation(async (path: string) => {
    if (path === "/servers/s1/flags") return open;
    return null;
  });
  useSession.setState({
    status: "authenticated",
    user: {
      id: "jonas",
      email: "jonas@example.com",
      name: "Jonas",
      username: "jonas",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
});

function show(permissions: Permission[]) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <FlaggedMessages server={server(permissions)} />
      <ConfirmHost />
    </QueryClientProvider>,
  );
}

describe("Gemeldete Nachrichten (GEL-136)", () => {
  it("lists a flag with who, why, the message and the way to it", async () => {
    await show(["moderate_members"]);
    const first = page.getByRole("listitem").first();
    await expect.element(first).toMatchTextContent("Gemeldet von Ada · Spam");
    await expect.element(first).toMatchTextContent("Schon die dritte heute.");
    await expect.element(first).toMatchTextContent("Bea · #allgemein");
    await expect.element(first).toMatchTextContent("Kauft billige Uhren!");
    await expect
      .element(first.getByRole("link", { name: "Zur Nachricht" }))
      .toHaveAttribute("href", "/s/s1/c/c1?m=m-f1");
    // Without manage_messages, nothing is deleted from here.
    await expect
      .element(first.getByRole("button", { name: "Nachricht löschen" }))
      .not.toBeInTheDocument();
    const second = page.getByRole("listitem").last();
    await expect.element(second).toMatchTextContent("Gemeldet, ohne Namen");
    await expect.element(second).toMatchTextContent("Gelöscht");
    await expect
      .element(second.getByRole("link", { name: "Zur Nachricht" }))
      .not.toBeInTheDocument();
  });

  // GEL-755; a picture's post has no title (GEL-276).
  it("names the forum and the post a message is from", async () => {
    const from = (id: string, name: string, forum_name: string) =>
      flag(id, {
        snapshot: {
          ...flag(id).snapshot,
          channel: { id: "p1", name, forum_name },
        },
      });
    open = {
      total: 2,
      flags: [from("f1", "Wer kommt?", "hilfe"), from("f2", "", "fotos")],
    };
    await show(["moderate_members"]);
    const places = page.getByRole("figure").getByText(/^Bea/);
    await expect
      .poll(() => places.elements().map((place) => place.textContent))
      .toEqual(["Bea · hilfe › Wer kommt?", "Bea · fotos"]);
  });

  it("Erledigt marks the flag done and takes it off the list", async () => {
    await show(["moderate_members"]);
    await userEvent.click(
      page
        .getByRole("listitem")
        .first()
        .getByRole("button", { name: "Erledigt" }),
    );
    await expect
      .poll(() => page.getByRole("listitem").elements().length)
      .toBe(1);
    expect(sent.api).toHaveBeenCalledWith("/flags/f1/done", { method: "POST" });
    expect(sent.api).not.toHaveBeenCalledWith(
      "/messages/m-f1",
      expect.anything(),
    );
  });

  it("Nachricht löschen deletes the message, then marks the flag done", async () => {
    await show(["manage_messages"]);
    await userEvent.click(
      page
        .getByRole("listitem")
        .first()
        .getByRole("button", { name: "Nachricht löschen" }),
    );
    await userEvent.click(
      page.getByRole("alertdialog").getByRole("button", { name: "Löschen" }),
    );
    await expect
      .poll(() => sent.api.mock.calls.map((call) => call[0]))
      .toEqual(["/servers/s1/flags", "/messages/m-f1", "/flags/f1/done"]);
  });
});
