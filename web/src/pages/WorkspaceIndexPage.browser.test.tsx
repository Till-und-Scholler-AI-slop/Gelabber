import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import { fakeServerDetail } from "../servers/fixtures.testing.ts";
import type { ServerDetail } from "../servers/types.ts";

const fixture = vi.hoisted(() => ({
  servers: [] as { id: string }[],
  createServer: vi.fn(),
  navigate: vi.fn(),
  joinChannel: vi.fn(),
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => fixture.navigate,
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  createServer: fixture.createServer,
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServers: () => ({
    data: fixture.servers,
    isPending: false,
    isError: false,
    isFetching: false,
    refetch: () => Promise.resolve(),
  }),
}));
vi.mock("../dms/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/queries.ts")>()),
  useDms: () => ({ data: [], isPending: false, isError: false }),
}));
vi.mock("../discover/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/queries.ts")>()),
  useDirectoryStatus: () => ({ data: undefined }),
}));
vi.mock("../voice/joinChannel.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../voice/joinChannel.ts")>()),
  joinChannel: fixture.joinChannel,
}));
vi.mock("../components/Redirect.tsx", () => ({
  Redirect: ({ params }: { params: { serverId: string } }) => (
    <p>Weiter zu {params.serverId}</p>
  ),
}));

import "../index.css";
import "../components/chat.css";
import { signIn } from "../auth/session.testing.ts";
import { ChannelListToggle } from "../components/SidebarEdge.tsx";
import { useJoinDialog } from "../servers/joinDialog.ts";
import { WorkspaceIndexPage } from "./WorkspaceIndexPage.tsx";

let client: QueryClient;
const home = () => (
  <QueryClientProvider client={client}>
    <WorkspaceIndexPage />
  </QueryClientProvider>
);
const channel = (id: string, kind: "text" | "voice") => ({
  id,
  kind,
  name: id,
  category_id: null,
  position: 0,
});
const CREATED = fakeServerDetail({
  id: "s-new",
  name: "Rafis Runde",
  owner_id: "u1",
  channels: [
    channel("allgemein", "text"),
    channel("lounge", "voice"),
  ] as unknown as ServerDetail["channels"],
});

beforeEach(() => {
  client = new QueryClient();
  fixture.servers = [];
  for (const call of [
    fixture.createServer,
    fixture.navigate,
    fixture.joinChannel,
  ])
    call.mockReset();
  signIn("u1", "Rafi");
});

const name = page.getByRole("textbox", { name: "Wie heißt dein Server?" });
const create = page.getByRole("button", { name: "Erstellen und betreten" });

describe("the first server", () => {
  // GEL-423: the new server enters the list before the form's own success
  // handler runs. A redirect at that moment unmounted the form, and the
  // handler, which opens the server and joins the call, never ran.
  it("is created under the suggested name, opened and joined in one click", async () => {
    let answer: (made: ServerDetail) => void = () => {};
    fixture.createServer.mockReturnValue(
      new Promise<ServerDetail>((resolve) => (answer = resolve)),
    );
    const screen = await render(home());
    await expect.element(name).toHaveValue("Rafis Runde");
    await create.click();
    await expect
      .poll(() => fixture.createServer.mock.calls)
      .toEqual([["Rafis Runde", "friends"]]);
    fixture.servers = [{ id: "s-new" }];
    await screen.rerender(home());
    await expect.element(name).toBeVisible();
    answer(CREATED);
    await expect
      .poll(() => fixture.navigate.mock.calls)
      .toEqual([[{ to: "/s/$serverId", params: { serverId: "s-new" } }]]);
    expect(fixture.joinChannel).toHaveBeenCalledExactlyOnceWith(
      CREATED,
      CREATED.channels[1],
    );
  });

  it("takes another name at once: the suggestion is selected", async () => {
    await render(home());
    await expect.element(name).toHaveFocus();
    await userEvent.keyboard("Werkstatt");
    await expect.element(name).toHaveValue("Werkstatt");
    await name.clear();
    await expect.element(create).toHaveAttribute("aria-disabled", "true");
    await userEvent.keyboard("{Enter}");
    await expect.element(name).toHaveAttribute("aria-invalid", "true");
    expect(fixture.createServer).not.toHaveBeenCalled();
  });

  it("stays with the name and the reason when that fails", async () => {
    fixture.createServer.mockRejectedValue(
      new ApiError("network", 0, "offline"),
    );
    await render(home());
    await create.click();
    await expect
      .element(page.getByRole("alert"))
      .toHaveTextContent("Keine Verbindung zu Gelabber.");
    await expect.element(name).toHaveValue("Rafis Runde");
    expect(fixture.joinChannel).not.toHaveBeenCalled();
  });

  it("can be somebody else's: an invitation opens its dialog", async () => {
    await render(home());
    await page.getByRole("button", { name: "Ich habe eine Einladung" }).click();
    expect(useJoinDialog.getState().open).toBe(true);
    useJoinDialog.setState({ open: false });
  });

  it("goes to the first server at once when nothing is being created", async () => {
    fixture.servers = [{ id: "s-1" }];
    await render(home());
    await expect.element(page.getByText("Weiter zu s-1")).toBeVisible();
  });
});

// GEL-265: the page has the header line of the other pages, and the
// channel list's button sits on it instead of over the question.
describe("the welcome page's header line", () => {
  it("carries the channel list's button above the question", async () => {
    await page.viewport(1280, 800);
    await render(
      <div className="workspace" style={{ height: 600 }}>
        <nav id="nav" />
        <div className="workspace-main">
          <ChannelListToggle controls="nav" />
          <main className="workspace-content">{home()}</main>
        </div>
      </div>,
    );
    const box = (element: Element) => element.getBoundingClientRect();
    const button = box(
      page.getByRole("button", { name: "Kanalliste" }).element(),
    );
    const question = box(
      page
        .getByRole("heading", { level: 1, name: "Wie heißt dein Server?" })
        .element(),
    );
    const header = parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue(
        "--lr-header-height",
      ),
    );
    expect(header).toBeGreaterThan(0);
    // The button within the bar, the question under it.
    expect(button.top).toBeGreaterThanOrEqual(0);
    expect(button.bottom).toBeLessThanOrEqual(header);
    expect(question.top).toBeGreaterThanOrEqual(header);
  });
});
