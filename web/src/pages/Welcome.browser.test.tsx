// The welcome text at the top of a server's overview (GEL-156).

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

// The block is measured as the app draws it.
import "../theme/startup.ts";
import "../index.css";
import "./overview.css";
import { useSession } from "../auth/session.ts";
import { useKeptSteps } from "../servers/firstSteps.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useCollapsedWelcome } from "../servers/welcome.ts";
import { Welcome } from "./Welcome.tsx";

const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<object>()),
  useNavigate: () => navigate,
}));

const MEMBER: ServerDetail = {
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
  owner_id: "u9",
  icon_url: null,
  created_at: "2026-01-01T00:00:00Z",
  role: "member",
  permissions: [],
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
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
  welcome: null,
};
const says = (text: string, updated_at = "2026-12-22T10:00:00Z") => ({
  ...MEMBER,
  welcome: { text, updated_at },
});

beforeEach(async () => {
  await page.viewport(1280, 800);
  navigate.mockReset();
  useCollapsedWelcome.setState({ byUser: {} });
  useKeptSteps.setState({ byUser: {} });
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
});
afterEach(() => useSession.setState({ status: "anonymous", user: null }));

const block = page.getByRole("region", { name: "Werkstatt" });
const button = (name: string) => page.getByRole("button", { name });

async function open(server: ServerDetail) {
  const wrap = (shown: ServerDetail) => (
    <QueryClientProvider client={new QueryClient()}>
      <Welcome server={shown} />
    </QueryClientProvider>
  );
  const screen = await render(wrap(server));
  return (next: ServerDetail) => screen.rerender(wrap(next));
}

it("shows the text with the formatting of messages", async () => {
  await open(says("**Schön**, dass du da bist: [Regeln](https://example.org)"));
  await expect.element(block.getByText("Schön")).toBeVisible();
  expect(block.element().querySelector("strong")?.textContent).toBe("Schön");
  await expect
    .element(block.getByRole("link", { name: "Regeln" }))
    .toHaveAttribute("href", "https://example.org/");
  await expect.element(button("Mehr anzeigen")).not.toBeInTheDocument();
});

it("stays collapsed until the text changes", async () => {
  const show = await open(says("Hallo zusammen"));
  await button("Einklappen").click();
  await expect
    .element(page.getByText("Hallo zusammen"))
    .not.toBeInTheDocument();
  await expect
    .element(button("Willkommenstext anzeigen"))
    .toHaveAttribute("aria-expanded", "false");

  await show(says("Neu hier?", "2026-12-23T10:00:00Z"));
  await expect.element(page.getByText("Neu hier?")).toBeVisible();

  await button("Einklappen").click();
  await button("Willkommenstext anzeigen").click();
  await expect.element(page.getByText("Neu hier?")).toBeVisible();
});

it("cuts a long text off until it is asked for", async () => {
  const lines = Array.from({ length: 60 }, (_, n) => `Zeile ${n + 1}`);
  await open(says(lines.join("\n")));
  const text = document.querySelector(".overview-welcome__text")!;
  await expect.element(button("Mehr anzeigen")).toBeVisible();
  expect(text.clientHeight).toBe(320);

  await button("Mehr anzeigen").click();
  await expect.poll(() => text.clientHeight).toBeGreaterThan(1000);
  await button("Weniger anzeigen").click();
  await expect.poll(() => text.clientHeight).toBe(320);
});

it("shows the rest when a link in it takes the focus", async () => {
  const lines = Array.from({ length: 40 }, (_, n) => `Zeile ${n + 1}`);
  await open(says(`${lines.join("\n")}\n[Regeln](https://example.org)`));
  await expect.element(button("Mehr anzeigen")).toBeVisible();
  document
    .querySelector<HTMLElement>(".overview-welcome a")!
    .focus({ preventScroll: true });
  await expect.element(button("Weniger anzeigen")).toBeVisible();
});

it("asks only those who may write it for a missing text", async () => {
  const show = await open(MEMBER);
  await expect
    .element(button("Willkommenstext hinzufügen"))
    .not.toBeInTheDocument();
  await show({ ...MEMBER, permissions: ["manage_server"] });
  await button("Willkommenstext hinzufügen").click();
  expect(navigate).toHaveBeenCalledWith({
    to: "/s/$serverId/settings",
    params: { serverId: "s1" },
    hash: "server-settings-allgemein",
  });
});

it("leaves the prompt to the first steps while they are shown", async () => {
  const fresh: ServerDetail = {
    ...MEMBER,
    role: "owner",
    owner_id: "u1",
    created_at: new Date().toISOString(),
    permissions: ["manage_channels", "manage_server", "create_invites"],
  };
  await open(fresh);
  await expect
    .element(button("Willkommenstext hinzufügen"))
    .not.toBeInTheDocument();
  useKeptSteps.getState().keep("u1", "s1", { hidden: true });
  await expect.element(button("Willkommenstext hinzufügen")).toBeVisible();
});
