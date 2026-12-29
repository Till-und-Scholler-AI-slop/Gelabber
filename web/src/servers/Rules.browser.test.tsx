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
import { fakeMember, fakeRole, fakeServerDetail } from "./fixtures.testing.ts";
import { signIn } from "../auth/session.testing.ts";

const created_at = "2026-12-01T00:00:00Z";
// Mira joined Jonas's server, which has rules and roles to choose.
const SERVER = fakeServerDetail({
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "jonas",
  role: "member",
  role_choice: true,
  needs_rules: true,
  permissions: ["send_messages"],
  member_permissions: ["send_messages"],
  members: [fakeMember("mira", "Mira")],
  roles: [
    fakeRole("r-games", "Spiele", { position: 0, self_assignable: true }),
  ],
  rules: { text: "**Seid nett** zueinander", required: true, version: 1 },
});

/** What the server holds; accepting answers for its version. */
let served: ServerDetail;
let accepted: number[];
let client: QueryClient;

const answer = (status: number, body: unknown) =>
  Response.json(body, { status });

beforeEach(() => {
  served = SERVER;
  accepted = [];
  useRulesState.setState({ opened: null, closed: new Set() });
  signIn("mira", "Mira", { email: "mira@example.test", created_at });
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
