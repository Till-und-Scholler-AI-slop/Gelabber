import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({
    children,
    className,
    role,
  }: {
    children?: ReactNode;
    className?: string;
    role?: string;
  }) => (
    <a href="#" className={className} role={role}>
      {children}
    </a>
  ),
  useNavigate: () => () => Promise.resolve(),
}));
vi.mock("../feedback/queries.ts", () => ({
  useFeedbackStatus: () => ({ data: undefined }),
}));

import { useSession } from "../auth/store.ts";
import { closeAccountMenu } from "./accountMenu.ts";
import { UserPanel } from "./UserPanel.tsx";

// The sidebar while it loads and once it has loaded, each with a panel of
// its own (SidebarPlaceholder, ChannelSidebar).
function Loading() {
  return (
    <aside className="channel-sidebar">
      <UserPanel />
    </aside>
  );
}
function Loaded() {
  return (
    <aside className="channel-sidebar">
      <nav aria-label="Kanäle" />
      <UserPanel />
    </aside>
  );
}
const client = new QueryClient();
function Sidebar({ loaded }: { loaded: boolean | null }) {
  return (
    <QueryClientProvider client={client}>
      {loaded === null ? null : loaded ? <Loaded /> : <Loading />}
    </QueryClientProvider>
  );
}

const signOut = () => page.getByRole("menuitem", { name: "Abmelden" });
const profile = () => page.getByRole("button", { name: /^Lena/ });

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
});
afterEach(() => closeAccountMenu());

// GEL-528: after a reload the placeholder's panel shows first; the
// sidebar's own takes its place once the server has loaded.
describe("the account menu", () => {
  it("stays open when the loaded sidebar's panel takes the placeholder's place", async () => {
    const screen = await render(<Sidebar loaded={false} />);
    await profile().click();
    await expect.element(signOut()).toBeVisible();
    await screen.rerender(<Sidebar loaded={true} />);
    await expect.element(page.getByRole("navigation")).toBeInTheDocument();
    await expect.element(signOut()).toBeVisible();
    await expect.element(profile()).toHaveAttribute("aria-expanded", "true");
  });

  it("is closed once no panel is left", async () => {
    const screen = await render(<Sidebar loaded={true} />);
    await profile().click();
    await expect.element(signOut()).toBeVisible();
    await screen.rerender(<Sidebar loaded={null} />);
    await expect.element(profile()).not.toBeInTheDocument();
    await screen.rerender(<Sidebar loaded={true} />);
    await expect.element(profile()).toHaveAttribute("aria-expanded", "false");
    await expect.element(signOut()).not.toBeInTheDocument();
  });
});
