// "Rollen wählen" (GEL-163) in Chromium: the step after joining shows once
// per membership with the roles held already switched on, and its switches
// save at once.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { serverKeys, useRawServer } from "./queries.ts";
import { JoinStepHost } from "./JoinStepHost.tsx";
import { RoleChoiceDialog } from "./RoleChoice.tsx";
import type { ServerDetail, ServerRole } from "./types.ts";
import { fakeMember, fakeRole, fakeServerDetail } from "./fixtures.testing.ts";
import { signIn } from "../auth/session.testing.ts";

const created_at = "2026-12-01T00:00:00Z";
const role = (
  id: string,
  name: string,
  position: number,
  extra: Partial<ServerRole> = {},
): ServerRole => fakeRole(id, name, { position, ...extra });
// Mira joined Jonas's server through a link that gave them "Neuigkeiten".
const SERVER = fakeServerDetail({
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "jonas",
  role: "member",
  role_choice: true,
  permissions: ["send_messages"],
  member_permissions: ["send_messages"],
  members: [fakeMember("mira", "Mira", { role_ids: ["r-news"] })],
  roles: [
    role("r-mod", "Moderation", 0),
    role("r-games", "Spiele", 1, {
      self_assignable: true,
      description: "Für Spieleabende",
    }),
    role("r-news", "Neuigkeiten", 2, { self_assignable: true }),
  ],
});

let writes: string[] = [];
let held: string[] = [];
let client: QueryClient;

const signInMira = (username_chosen = true) =>
  signIn("mira", "Mira", {
    email: "mira@example.test",
    username_chosen,
    created_at,
  });

beforeEach(() => {
  writes = [];
  held = ["r-news"];
  signInMira();
  client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      const method = init.method ?? "GET";
      if (method !== "GET") writes.push(`${method} ${path}`);
      if (path.endsWith("/role-choice"))
        return Promise.resolve(new Response(null, { status: 204 }));
      const chosen = /\/members\/me\/roles\/(.+)$/.exec(path)?.[1];
      if (chosen)
        held =
          method === "PUT"
            ? [...held, chosen]
            : held.filter((id) => id !== chosen);
      return Promise.resolve(
        Response.json({ user_id: "mira", role_ids: held }),
      );
    }),
  );
});

afterEach(() => {
  client.clear();
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

const key = () => serverKeys.detail("mira", scopeGeneration(), "s1");

async function showStep(server: ServerDetail = SERVER) {
  client.setQueryData(key(), server);
  await render(
    <QueryClientProvider client={client}>
      <JoinStepHost serverId="s1" />
    </QueryClientProvider>,
  );
}

const step = page.getByRole("dialog", { name: "Rollen wählen" });
const choice = (name: RegExp) => step.getByRole("switch", { name });

it("offers the roles once after joining and saves each switch at once", async () => {
  await showStep();
  await expect.element(step).toBeVisible();
  // Moderation is not for members to choose.
  expect(step.getByRole("switch").elements()).toHaveLength(2);
  await expect.element(choice(/^Neuigkeiten/)).toBeChecked();
  await expect.element(step.getByText("Für Spieleabende")).toBeVisible();

  await choice(/^Spiele/).click();
  await expect.element(choice(/^Spiele/)).toBeChecked();
  await choice(/^Neuigkeiten/).click();
  await expect.element(choice(/^Neuigkeiten/)).not.toBeChecked();

  await step.getByRole("button", { name: "Fertig" }).click();
  await expect.element(step).not.toBeInTheDocument();
  await expect
    .poll(() => writes)
    .toEqual([
      "PUT /api/servers/s1/members/me/roles/r-games",
      "DELETE /api/servers/s1/members/me/roles/r-news",
      "DELETE /api/servers/s1/members/me/role-choice",
    ]);

  // A read that crossed the close does not bring it back; joining again does.
  client.setQueryData(key(), SERVER);
  await expect.element(step).not.toBeInTheDocument();
  client.setQueryData(key(), {
    ...SERVER,
    members: [{ ...SERVER.members[0]!, joined_at: "2026-12-05T00:00:00Z" }],
  });
  await expect.element(step).toBeVisible();
});

it("can be skipped, by its button or Escape", async () => {
  await showStep({
    ...SERVER,
    members: [{ ...SERVER.members[0]!, role_ids: [] }],
  });
  await expect
    .element(step.getByRole("button", { name: "Überspringen" }))
    .toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(step).not.toBeInTheDocument();
  await expect
    .poll(() => writes)
    .toEqual(["DELETE /api/servers/s1/members/me/role-choice"]);
});

/** The host offers the step a frame after the server is there, and hears of
 * a changed server in a task of its own: by the second frame it is open. */
const settled = async () => {
  await new Promise((done) => setTimeout(done));
  for (let frame = 0; frame < 2; frame++)
    await new Promise((done) => requestAnimationFrame(done));
};

it("stays away without an open step or roles to choose, and waits for the username", async () => {
  signInMira(false);
  await showStep();
  await settled();
  await expect.element(step).not.toBeInTheDocument();
  client.setQueryData(key(), { ...SERVER, role_choice: false });
  signInMira();
  await settled();
  await expect.element(step).not.toBeInTheDocument();
  client.setQueryData(key(), { ...SERVER, roles: [SERVER.roles[0]!] });
  await settled();
  await expect.element(step).not.toBeInTheDocument();
  client.setQueryData(key(), SERVER);
  await expect.element(step).toBeVisible();
});

function Picker() {
  const { data } = useRawServer("s1");
  return data ? (
    <RoleChoiceDialog server={data} open onClose={() => {}} />
  ) : null;
}

it("fixes the switches during a timeout and says until when it lasts", async () => {
  client.setQueryData(key(), {
    ...SERVER,
    timeout_until: new Date(Date.now() + 3_600_000).toISOString(),
  });
  await render(
    <QueryClientProvider client={client}>
      <Picker />
    </QueryClientProvider>,
  );
  await expect.element(choice(/^Spiele/)).toBeDisabled();
  await expect
    .element(step.getByText(/^Du hast eine Auszeit bis/))
    .toBeVisible();
});
