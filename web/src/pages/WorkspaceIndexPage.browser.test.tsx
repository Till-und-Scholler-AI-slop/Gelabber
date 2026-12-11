import { beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

// GEL-423: creating the first server from the welcome page. The new server
// enters the server list before the create form's own success handler runs,
// which navigates and opens the invite dialog; a redirect at that moment
// unmounted the form, and the handler never ran.
const fixture = vi.hoisted(() => ({
  servers: [] as { id: string }[],
}));
vi.mock("../servers/queries.ts", () => ({
  useServers: () => ({
    data: fixture.servers,
    isPending: false,
    isError: false,
    isFetching: false,
    refetch: () => Promise.resolve(),
  }),
}));
vi.mock("../auth/scope.ts", () => ({ useUserId: () => "u1" }));
vi.mock("../auth/session.ts", () => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "u1", name: "Rafi", avatar_url: "a.png" } }),
}));
vi.mock("../dms/queries.ts", () => ({
  useDms: () => ({ data: [], isPending: false, isError: false }),
}));
vi.mock("../pwa/install.ts", () => ({
  useInstallation: () => false,
  installHintUseful: () => false,
}));
vi.mock("../components/Redirect.tsx", () => ({
  Redirect: ({ params }: { params: { serverId: string } }) => (
    <p>Weiter zu {params.serverId}</p>
  ),
}));
// The dialog as the page sees it: open or not, and closed by its form.
vi.mock("../components/ServerDialogs.tsx", () => ({
  CreateServerDialog: ({
    open,
    onClose,
  }: {
    open: boolean;
    onClose: () => void;
  }) =>
    open ? (
      <section aria-label="Server erstellen">
        <button type="button" onClick={onClose}>
          Fertig
        </button>
      </section>
    ) : null,
  JoinServerForm: () => <form aria-label="Einladung" />,
}));

import "../index.css";
import "../components/chat.css";
import { ChannelListToggle } from "../components/SidebarEdge.tsx";
import { WorkspaceIndexPage } from "./WorkspaceIndexPage.tsx";

beforeEach(() => {
  fixture.servers = [];
});

describe("the welcome page while a server is created", () => {
  it("keeps the create dialog when the new server enters the list, then goes there", async () => {
    const screen = await render(<WorkspaceIndexPage />);
    await screen.getByRole("button", { name: "Server erstellen" }).click();
    const dialog = page.getByRole("region", { name: "Server erstellen" });
    await expect.element(dialog).toBeVisible();
    // The create request answered: the list holds the new server.
    fixture.servers = [{ id: "s-new" }];
    await screen.rerender(<WorkspaceIndexPage />);
    await expect.element(dialog).toBeVisible();
    await expect
      .element(page.getByText("Weiter zu s-new"))
      .not.toBeInTheDocument();
    // Its form is done (navigates, opens the invite) and closes the dialog.
    await dialog.getByRole("button", { name: "Fertig" }).click();
    await expect.element(page.getByText("Weiter zu s-new")).toBeVisible();
  });

  it("goes to the first server at once when nothing is being created", async () => {
    fixture.servers = [{ id: "s-1" }];
    await render(<WorkspaceIndexPage />);
    await expect.element(page.getByText("Weiter zu s-1")).toBeVisible();
  });
});

// GEL-265: the welcome has the header line of the other pages, and the
// channel list's button sits on it instead of over the greeting.
describe("the welcome page's header line", () => {
  it("carries the channel list's button above the greeting", async () => {
    await page.viewport(1280, 800);
    await render(
      <div className="workspace" style={{ height: 600 }}>
        <nav id="nav" />
        <div className="workspace-main">
          <ChannelListToggle controls="nav" />
          <main className="workspace-content">
            <WorkspaceIndexPage />
          </main>
        </div>
      </div>,
    );
    const box = (element: Element) => element.getBoundingClientRect();
    const button = box(
      page.getByRole("button", { name: "Kanalliste" }).element(),
    );
    const greeting = box(
      page
        .getByRole("heading", { level: 1, name: "Willkommen, Rafi" })
        .element(),
    );
    const header = parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue(
        "--lr-header-height",
      ),
    );
    expect(header).toBeGreaterThan(0);
    // The button within the bar, the greeting under it.
    expect(button.top).toBeGreaterThanOrEqual(0);
    expect(button.bottom).toBeLessThanOrEqual(header);
    expect(greeting.top).toBeGreaterThanOrEqual(header);
  });
});
