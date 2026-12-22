// The rules of a server (GEL-160) in Chromium: the dialog after joining, the
// strip while they are not accepted, and the step that follows.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { ChannelListToggle } from "../components/SidebarEdge.tsx";
import { Toasts } from "../components/Toasts.tsx";
import { JoinStepHost } from "./JoinStepHost.tsx";
import { serverKeys, useRawServer } from "./queries.ts";
import { RulesBanner, RulesLink } from "./Rules.tsx";
import { useRulesState } from "./rulesState.ts";
import type { ServerDetail } from "./types.ts";

const created_at = "2026-12-01T00:00:00Z";
// Mira joined Jonas's server, which has rules and roles to choose.
const SERVER: ServerDetail = {
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "jonas",
  created_at,
  role: "member",
  role_choice: true,
  needs_rules: true,
  permissions: ["send_messages"],
  member_permissions: ["send_messages"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [
    {
      user_id: "mira",
      name: "Mira",
      username: "mira",
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: created_at,
      deactivated: false,
      role: "member",
      role_ids: [],
    },
  ],
  roles: [
    {
      id: "r-games",
      server_id: "s1",
      name: "Spiele",
      color: "blue",
      color2: null,
      icon: null,
      permissions: [],
      position: 0,
      hoist: false,
      mentionable: false,
      self_assignable: true,
      created_at,
    },
  ],
  emoji: [],
  rules: { text: "**Seid nett** zueinander", required: true, version: 1 },
};

/** What the server holds; accepting answers for its version. */
let served: ServerDetail;
let accepted: number[];
let client: QueryClient;

const answer = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

beforeEach(() => {
  served = SERVER;
  accepted = [];
  useRulesState.setState({ opened: null, closed: new Set() });
  useSession.setState({
    status: "authenticated",
    user: {
      id: "mira",
      email: "mira@example.test",
      name: "Mira",
      username: "mira",
      username_chosen: true,
      avatar_url: null,
      created_at,
      locale: "de",
    },
  });
  client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      if (path.endsWith("/rules/accept")) {
        const { version } = JSON.parse(String(init.body)) as {
          version: number;
        };
        accepted.push(version);
        return Promise.resolve(
          version === served.rules?.version
            ? new Response(null, { status: 204 })
            : answer(422, {
                error: "validation_failed",
                message: "",
                fields: { version: "outdated" },
              }),
        );
      }
      return Promise.resolve(
        path === "/api/servers/s1"
          ? answer(200, served)
          : answer(200, { csrf_token: "csrf" }),
      );
    }),
  );
});

afterEach(() => {
  client.clear();
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

function Workspace() {
  const { data } = useRawServer("s1");
  return (
    <>
      {data ? (
        <>
          <RulesBanner server={data} />
          <RulesLink server={data} />
        </>
      ) : null}
      <JoinStepHost serverId="s1" />
      <Toasts />
    </>
  );
}

const key = () => serverKeys.detail("mira", scopeGeneration(), "s1");

async function visit(server: ServerDetail = SERVER) {
  served = server;
  client.setQueryData(key(), server);
  return render(
    <QueryClientProvider client={client}>
      <Workspace />
    </QueryClientProvider>,
  );
}

const dialog = page.getByRole("dialog", { name: "Regeln von Wohnzimmer" });
const roles = page.getByRole("dialog", { name: "Rollen wählen" });
const banner = page.getByText("Akzeptiere die Regeln, um mitzumachen.");
const accept = dialog.getByRole("button", { name: "Akzeptieren" });

it("shows the rules after joining, and the roles once they are accepted", async () => {
  await visit();
  await expect.element(dialog.getByText("Seid nett")).toBeVisible();
  expect(dialog.element().querySelector("strong")?.textContent).toBe(
    "Seid nett",
  );
  await expect.element(roles).not.toBeInTheDocument();

  await accept.click();
  await expect.element(roles).toBeVisible();
  await expect.element(dialog).not.toBeInTheDocument();
  await expect.element(banner).not.toBeInTheDocument();
  expect(accepted).toEqual([1]);
});

it("closed, leaves the strip that leads back, and no roles", async () => {
  const visited = await visit();
  await expect.element(dialog).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(dialog).not.toBeInTheDocument();
  await expect.element(banner).toBeVisible();
  await expect.element(roles).not.toBeInTheDocument();
  expect(accepted).toEqual([]);

  // Another visit does not open it again.
  await visited.unmount();
  await visit();
  await expect.element(banner).toBeVisible();
  await expect.element(dialog).not.toBeInTheDocument();

  await page.getByRole("button", { name: "Regeln ansehen" }).click();
  await accept.click();
  await expect.element(banner).not.toBeInTheDocument();
});

it("shows the newer rules when the owner asked again meanwhile", async () => {
  await visit();
  await expect.element(accept).toBeVisible();
  served = {
    ...SERVER,
    rules: { text: "Seid leise", required: true, version: 2 },
  };
  await accept.click();
  await expect.element(dialog.getByText("Seid leise")).toBeVisible();
  await expect.element(page.getByText(/Die Regeln gelten neu\./)).toBeVisible();
  await accept.click();
  await expect.element(dialog).not.toBeInTheDocument();
  expect(accepted).toEqual([1, 2]);
});

it("opens again by itself when the owner asks everyone again", async () => {
  await visit();
  await dialog.getByRole("button", { name: "Später" }).click();
  await expect.element(dialog).not.toBeInTheDocument();
  client.setQueryData(key(), {
    ...SERVER,
    rules: { ...SERVER.rules!, version: 2 },
  });
  await expect.element(dialog).toBeVisible();
});

it("asks nothing of a member who has nothing to accept, who can read them", async () => {
  await visit({ ...SERVER, needs_rules: false, role_choice: false });
  const link = page.getByRole("button", { name: "Regeln", exact: true });
  await expect.element(link).toBeVisible();
  await expect.element(banner).not.toBeInTheDocument();
  await expect.element(dialog).not.toBeInTheDocument();
  await link.click();
  await expect.element(dialog.getByText("Seid nett")).toBeVisible();
  await expect.element(accept).not.toBeInTheDocument();
  await dialog.getByRole("button", { name: "Fertig" }).click();
  await expect.element(dialog).not.toBeInTheDocument();
});

it("offers nothing on a v0.29 server, which knows no rules", async () => {
  await visit({
    ...SERVER,
    rules: undefined,
    needs_rules: undefined,
    role_choice: false,
  });
  await expect
    .element(page.getByRole("button", { name: "Regeln", exact: true }))
    .not.toBeInTheDocument();
  await expect.element(banner).not.toBeInTheDocument();
  await expect.element(dialog).not.toBeInTheDocument();
});

it("starts the strip's sentence after the channel list's button", async () => {
  await page.viewport(1280, 800);
  await render(
    <div className="workspace-main">
      <ChannelListToggle controls="nav" />
      <RulesBanner server={SERVER} />
    </div>,
  );
  const button = page.getByRole("button", { name: "Kanalliste" });
  await expect.element(button).toBeVisible();
  const { right } = button.element().getBoundingClientRect();
  expect(banner.element().getBoundingClientRect().left).toBeGreaterThan(right);
});
