import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => vi.fn(),
  Link: ({
    children,
    className,
  }: {
    children: ReactNode;
    className?: string;
  }) => (
    <a href="#" className={className}>
      {children}
    </a>
  ),
}));
const callServer = vi.hoisted(() => ({
  data: {
    id: "s1",
    role: "member",
    permissions: ["join_voice", "speak", "video", "stream"],
    members: [{ user_id: "lena", name: "Lena" }],
    channels: [{ id: "sofa", name: "Sofa" }],
  },
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServer: () => callServer,
  useRawServer: () => callServer,
}));

import { useSession } from "../auth/store.ts";
import { useSilentMic } from "../voice/silentMic.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { VoiceSessionControls } from "./VoiceSessionControls.tsx";
import "../index.css";
import "./ui/ui.css";

/** The workspace's sidebar column with the user panel at its foot, and
 * the call bar beside it, as AppShell and WorkspaceLayout lay them out. */
function Strip({ collapsed = false }: { collapsed?: boolean }) {
  return (
    <div
      className="app-shell app-shell-workspace has-active-media"
      style={{ position: "fixed", inset: 0 }}
    >
      <div className={`workspace ${collapsed ? "is-nav-collapsed" : ""}`}>
        <aside className="channel-sidebar">
          <div className="user-dock">
            <footer className="user-panel" data-testid="user-panel">
              <button type="button" className="user-panel-profile">
                <span>Lena</span>
              </button>
            </footer>
          </div>
        </aside>
      </div>
      <VoiceSessionControls />
    </div>
  );
}

const top = (element: Element) => element.getBoundingClientRect().top;
const panel = () => page.getByTestId("user-panel").element();
const bar = () => document.querySelector(".voice-session-dock")!;
const profile = () => page.getByRole("button", { name: "Lena" }).element();
const mute = () =>
  page.getByRole("button", { name: /^Stummschalten/ }).element();
const middle = (element: Element) => {
  const box = element.getBoundingClientRect();
  return box.top + box.height / 2;
};

beforeEach(async () => {
  await page.viewport(1280, 800);
  // At once: the bar's rise would move it while it is measured.
  document.documentElement.dataset.reducedMotion = "true";
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  useVoice.setState({
    ...IDLE_VOICE,
    status: "joined",
    connection: "connected",
    serverId: "s1",
    channelId: "sofa",
    channelName: "Sofa",
  });
});

afterEach(() => {
  delete document.documentElement.dataset.reducedMotion;
  useSilentMic.setState({ silent: false, dismissed: false, back: false });
  useVoice.setState(IDLE_VOICE);
});

// GEL-515 (F9): the silent microphone's notice takes a row of its own in
// the call bar; the user panel beside it grows along, so the two still
// read as one strip.
describe("the call bar and the user panel", () => {
  it("start on one line without a notice", async () => {
    await render(<Strip />);
    await expect.poll(() => top(bar())).toBe(top(panel()));
  });

  it("still start on one line with the silent microphone's notice", async () => {
    await render(<Strip />);
    const before = top(bar());
    useSilentMic.setState({ silent: true });
    await expect
      .element(page.getByRole("button", { name: "Mikrofon wählen" }))
      .toBeVisible();
    // The bar grew with the notice's row.
    await expect.poll(() => top(bar())).toBeLessThan(before - 20);
    await expect.poll(() => top(panel())).toBe(top(bar()));
    // The panel's own row stays beside the bar's controls (which move up
    // 1.5px, as the bar no longer centres them in spare room).
    expect(Math.abs(middle(profile()) - middle(mute()))).toBeLessThanOrEqual(2);
  });

  // GEL-515 (F4): "Mikrofon sendet wieder" takes the notice's place at its
  // height, so the bar does not jump twice.
  it("keep the notice's height while it says the microphone sends again", async () => {
    await render(<Strip />);
    const before = top(bar());
    useSilentMic.setState({ silent: true });
    await expect
      .element(page.getByRole("button", { name: "Mikrofon wählen" }))
      .toBeVisible();
    await expect.poll(() => top(bar())).toBeLessThan(before - 20);
    const withNotice = top(bar());
    useSilentMic.setState({ silent: false, back: true });
    await expect
      .element(
        page
          .getByRole("region", { name: "Aktive Medien" })
          .getByText("Mikrofon sendet wieder"),
      )
      .toBeVisible();
    expect(
      page.getByRole("button", { name: "Hinweis schließen" }).query(),
    ).toBeNull();
    await expect.poll(() => top(bar())).toBe(withNotice);
    useSilentMic.setState({ back: false });
    await expect.poll(() => top(bar())).toBe(before);
  });

  it("leave the folded panel at the rail's foot as it was", async () => {
    await render(<Strip collapsed />);
    await expect.poll(() => top(bar())).toBeGreaterThan(0);
    const before = top(bar());
    const height = panel().getBoundingClientRect().height;
    useSilentMic.setState({ silent: true });
    // Once the bar grew and its height was measured.
    await expect.poll(() => top(bar())).toBeLessThan(before - 20);
    await expect
      .poll(() =>
        getComputedStyle(document.documentElement).getPropertyValue(
          "--lr-media-space",
        ),
      )
      .toBe(`${Math.round(800 - top(bar()))}px`);
    expect(panel().getBoundingClientRect().height).toBe(height);
  });
});
