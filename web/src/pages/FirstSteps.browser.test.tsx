// A new server's overview while its owner is alone there (GEL-115, GEL-919).

import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import { useKeptSteps } from "../servers/firstSteps.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { FirstSteps } from "./FirstSteps.tsx";
import { fakeChannel, fakeServerDetail } from "../servers/fixtures.testing.ts";

const calls = vi.hoisted(() => ({ navigate: vi.fn(), join: vi.fn() }));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => calls.navigate,
  useRouterState: () => false,
}));
vi.mock("../servers/api.ts", async (original) => ({
  ...(await original<typeof import("../servers/api.ts")>()),
  listOwnInvites: () => Promise.resolve([]),
  createInvite: () => new Promise(() => {}),
}));
vi.mock("../voice/joinChannel.ts", async (original) => ({
  ...(await original<typeof import("../voice/joinChannel.ts")>()),
  joinCall: calls.join,
}));

const DAY = 24 * 60 * 60 * 1000;
const created_at = new Date(Date.now() - DAY).toISOString();
const NEW = fakeServerDetail({
  id: "s1",
  name: "Werkstatt",
  owner_id: "u1",
  created_at,
  role: "owner",
  permissions: ["manage_channels", "create_invites", "join_voice"],
  channels: [
    fakeChannel("allgemein", { created_at }),
    fakeChannel("v1", { created_at, kind: "voice", name: "Wohnzimmer" }),
  ],
  members: [{ user_id: "u1", name: "Ada" } as Member],
});

beforeEach(() => {
  vi.clearAllMocks();
  useKeptSteps.setState({ byUser: {} });
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
});

const steps = page.getByRole("region", { name: "Erste Schritte" });

async function open(server: ServerDetail) {
  const wrap = (shown: ServerDetail) => (
    <QueryClientProvider client={new QueryClient()}>
      <FirstSteps server={shown} />
    </QueryClientProvider>
  );
  const screen = await render(wrap(server));
  return (next: ServerDetail) => screen.rerender(wrap(next));
}

it("leads into the first voice channel and has the link for the others", async () => {
  await open(NEW);
  await steps.getByRole("button", { name: "Wohnzimmer betreten" }).click();
  expect(calls.join).toHaveBeenCalledExactlyOnceWith({
    serverId: "s1",
    channelId: "v1",
    channelName: "Wohnzimmer",
  });
  expect(calls.navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/s/$serverId/c/$channelId",
    params: { serverId: "s1", channelId: "v1" },
  });
  await expect
    .element(steps.getByRole("textbox", { name: "Einladungslink" }))
    .toBeVisible();
});

it("is for the owner of a new server, until someone joins", async () => {
  const show = await open({ ...NEW, role: "member" });
  await expect.element(steps).not.toBeInTheDocument();
  await show(NEW);
  await expect.element(steps).toBeVisible();
  await show({
    ...NEW,
    members: [...NEW.members, { user_id: "u2", name: "Bea" } as Member],
  });
  await expect.element(steps).not.toBeInTheDocument();
  await show({
    ...NEW,
    created_at: new Date(Date.now() - 31 * DAY).toISOString(),
  });
  await expect.element(steps).not.toBeInTheDocument();
});

it("stays away once the owner hid it", async () => {
  const show = await open(NEW);
  await steps.getByRole("button", { name: "Ausblenden" }).click();
  await expect.element(steps).not.toBeInTheDocument();
  // Kept on the device for this server alone.
  expect(localStorage.getItem("gelabber.first-steps")).toContain("s1");
  await show({ ...NEW, id: "s2" });
  await expect.element(steps).toBeVisible();
});
