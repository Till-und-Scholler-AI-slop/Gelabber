// GEL-339: after a start the lists show what the device kept, which leaves
// out message requests and blocked people. A place missing there is not gone:
// the pages that would give it up wait for the server's list.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { Conversation, DirectMessage } from "../dms/types.ts";
import type { Server } from "../servers/types.ts";

const answers = vi.hoisted(() => ({
  dms: Promise.withResolvers<unknown[]>(),
  servers: Promise.withResolvers<unknown[]>(),
}));
vi.mock("../dms/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/api.ts")>()),
  listDms: () => answers.dms.promise,
  closeDm: () => Promise.resolve(),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  listServers: () => answers.servers.promise,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ children }: { children?: React.ReactNode }) => <a>{children}</a>,
  useNavigate: () => () => Promise.resolve(),
}));
vi.mock("../components/Redirect.tsx", () => ({
  Redirect: ({ params }: { params: Record<string, string> }) => (
    <p>Weiter zu {Object.values(params).join("/")}</p>
  ),
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { useLastDm } from "../dms/lastDm.ts";
import { dmKeys, useCloseDm, useDms } from "../dms/queries.ts";
import { useLastPlace, type Place } from "../servers/lastPlace.ts";
import { serverKeys } from "../servers/queries.ts";
import { DmIndexPage } from "./DmIndexPage.tsx";
import { WorkspaceIndexPage } from "./WorkspaceIndexPage.tsx";

const server = (id: string) => ({ id, name: id }) as Server;
const dm = (id: string, more: object = {}): Conversation => ({
  id,
  kind: "dm",
  callable: true,
  created_at: "2026-01-01T00:00:00.000Z",
  peer: { id: `p-${id}`, name: id, avatar_url: null } as never,
  ...more,
});
const request = dm("d-request", { request: { incoming: false, remaining: 1 } });

/** `ui` over the lists as the device kept them. */
const show = async (ui: React.ReactNode) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const saved = { updatedAt: 0 };
  const generation = scopeGeneration();
  client.setQueryData(dmKeys.list("ada", generation), [dm("d1")], saved);
  client.setQueryData(
    serverKeys.list("ada", generation),
    [server("s1")],
    saved,
  );
  await render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
};

beforeEach(() => {
  answers.dms = Promise.withResolvers();
  answers.servers = Promise.withResolvers();
  useSession.setState({
    status: "authenticated",
    user: { id: "ada", name: "Ada", avatar_url: null } as User,
  });
});

describe("the start page", () => {
  const rightAfterStart = async (place: Place) => {
    useLastPlace.setState({ byUser: { ada: place } });
    await show(<WorkspaceIndexPage />);
    await expect.element(page.getByText(/^Weiter zu/)).not.toBeInTheDocument();
  };

  it("reopens a message request once the server listed it", async () => {
    await rightAfterStart({ kind: "dm", id: "d-request" });
    answers.dms.resolve([dm("d1"), request]);
    await expect.element(page.getByText("Weiter zu d-request")).toBeVisible();
  });

  it("reopens a server newer than the saved list", async () => {
    await rightAfterStart({ kind: "server", id: "s-new" });
    answers.servers.resolve([server("s1"), server("s-new")]);
    await expect.element(page.getByText("Weiter zu s-new")).toBeVisible();
  });

  it("goes to the first server when the server lists the place no more", async () => {
    await rightAfterStart({ kind: "dm", id: "d-request" });
    answers.dms.resolve([dm("d1")]);
    await expect.element(page.getByText("Weiter zu s1")).toBeVisible();
  });
});

describe("the overview of direct messages", () => {
  const remembered = () => useLastDm.getState().byUser["ada"];
  beforeEach(async () => {
    await page.viewport(1280, 800);
    useLastDm.setState({ byUser: { ada: "d-request" } });
    await show(<DmIndexPage />);
    await expect
      .element(page.getByText("Wähle eine Unterhaltung."))
      .toBeVisible();
  });

  it("forgets the last conversation only when the server lists it no more", async () => {
    expect(remembered()).toBe("d-request");
    answers.dms.resolve([dm("d1")]);
    await expect.poll(remembered).toBeUndefined();
  });
});

// Closing stops the read that would have replaced the saved list.
it("reads the list again after a conversation in the saved one was closed", async () => {
  function List() {
    const close = useCloseDm();
    return useDms().data?.map((row) => (
      <button key={row.id} onClick={() => void close(row as DirectMessage)}>
        {row.id}
      </button>
    ));
  }
  await show(<List />);
  await page.getByRole("button", { name: "d1" }).click();
  await expect
    .element(page.getByRole("button", { name: "d1" }))
    .not.toBeInTheDocument();
  answers.dms.resolve([request]);
  await expect
    .element(page.getByRole("button", { name: "d-request" }))
    .toBeVisible();
});
