import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => vi.fn(),
  useRouterState: () => false,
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
vi.mock("../voice/callPlace.ts", () => ({
  useCallPlace: () => callServer.data,
}));

import { useSilentMic } from "../voice/silentMic.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { VoiceSessionControls } from "./VoiceSessionControls.tsx";
import "../index.css";
import "./ui/ui.css";
import { signIn } from "../auth/session.testing.ts";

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
  signIn("lena", "Lena");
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

describe("the call bar and the user panel", () => {
  it("start on one line without a notice", async () => {
    await render(<Strip />);
    await expect.poll(() => top(bar())).toBe(top(panel()));
    expect(Math.abs(middle(profile()) - middle(mute()))).toBeLessThanOrEqual(2);
  });

  it.each([false, true])(
    "stay where they are when the silent microphone's notice comes and goes (folded: %s)",
    async (collapsed) => {
      await render(<Strip collapsed={collapsed} />);
      await expect.poll(() => top(bar())).toBeGreaterThan(0);
      const places = () =>
        [bar(), panel()].map((part) => {
          const { top, height } = part.getBoundingClientRect();
          return [top, height];
        });
      const before = places();
      const choose = page.getByRole("button", { name: "Mikrofon wählen" });
      useSilentMic.setState({ silent: true });
      await expect.element(choose).toBeVisible();
      // Over the bar, not on it.
      expect(
        choose.element().getBoundingClientRect().bottom,
      ).toBeLessThanOrEqual(top(bar()));
      expect(places()).toEqual(before);
      useSilentMic.setState({ silent: false, back: true });
      await expect.element(choose).not.toBeInTheDocument();
      expect(places()).toEqual(before);
    },
  );
});
