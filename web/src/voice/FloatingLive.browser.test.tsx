import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const navigate = vi.hoisted(() => vi.fn());
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => navigate,
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServer: () => ({
    data: {
      members: [
        { user_id: "lena", name: "Lena" },
        { user_id: "jonas", name: "Jonas" },
      ],
    },
  }),
}));

import { useSession } from "../auth/store.ts";
// The shell's lengths, the page column's anchor (`--lr-main`) and the
// composer's (`--lr-composer`) are the app's own rules.
import "../index.css";
import "../components/chat.css";
import { FloatingLiveHost } from "./FloatingLiveHost.tsx";
import { useFloatingLive } from "./floatingLive.ts";
import { FloatingLivePart } from "./floatingLivePart.ts";
import { IDLE_VOICE, useVoice, type VoiceState } from "./voiceStore.ts";

/** The call bar's height, as VoiceSessionControls measures it into
 * `--lr-media-space`. */
function dockHeight(px: number): void {
  document.documentElement.style.setProperty("--lr-media-space", `${px}px`);
}

const CALL = { serverId: "s1", channelId: "sofa" };

/** The workspace around the view, in the app's markup: sidebar, header,
 * messages, a composer `composer` pixels tall (none on a page without one)
 * and the call bar. */
function Shell({
  shownChannel,
  composer = 60,
}: {
  shownChannel: string | null;
  composer?: number | null;
}) {
  return (
    <div className="app-shell app-shell-workspace has-active-media">
      <div id="app-content">
        <div className="workspace">
          <nav className="workspace-navigation" />
          <div className="workspace-main" data-testid="main">
            <main
              id="workspace-content"
              tabIndex={-1}
              className="workspace-content"
            >
              <header className="lr-channel-header" data-testid="header" />
              <div style={{ flex: 1, minHeight: 0 }} />
              {composer === null ? null : (
                <form
                  className="lr-composer"
                  data-testid="composer"
                  style={{ height: composer }}
                />
              )}
            </main>
          </div>
        </div>
      </div>
      <FloatingLiveHost shownChannel={shownChannel} />
      <section
        data-testid="dock"
        style={{
          position: "fixed",
          right: 0,
          bottom: 0,
          left: 0,
          height: "var(--lr-media-space)",
        }}
      />
    </div>
  );
}

const stops: (() => void)[] = [];

/** A stream with a moving picture, as a Live sends one. */
function pictureStream(): MediaStream {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 36;
  const context = canvas.getContext("2d")!;
  let frame = 0;
  let next = 0;
  const draw = () => {
    frame += 1;
    context.fillStyle = frame % 2 ? "#246" : "#642";
    context.fillRect(0, 0, canvas.width, canvas.height);
    next = requestAnimationFrame(draw);
  };
  draw();
  const stream = canvas.captureStream();
  stops.push(() => {
    cancelAnimationFrame(next);
    stream.getTracks().forEach((track) => track.stop());
  });
  return stream;
}

function inCall(patch: Partial<VoiceState>): void {
  useVoice.setState({
    ...IDLE_VOICE,
    status: "joined",
    connection: "connected",
    ...CALL,
    channelName: "Sofa",
    ...patch,
  });
}

/** In the call, watching Jonas's Live; returns its stream. */
function watchingJonas(): MediaStream {
  const stream = pictureStream();
  inCall({
    sourceWatchSupported: true,
    sourceSubscriptions: { jonas: { s: true } },
    remote: { jonas: { s: stream } },
    participants: { jonas: { pubs: ["a", "s"] } },
  });
  return stream;
}

const view = () =>
  page.getByRole("region", { name: "Live in der schwebenden Ansicht" });
const box = (testId: string) =>
  page.getByTestId(testId).element().getBoundingClientRect();
const viewBox = () => view().element().getBoundingClientRect();
const video = () => view().element().querySelector("video")!;

// The view's chunk is there before any test: a view that is not on screen
// right after a render is one the host did not show, not one still loading.
beforeAll(() => FloatingLivePart.preload());

beforeEach(async () => {
  await page.viewport(1280, 800);
  dockHeight(56);
  localStorage.clear();
  navigate.mockReset();
  useFloatingLive.setState({ corner: "bottom-right", closed: null });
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

afterEach(() => {
  document.documentElement.style.removeProperty("--lr-media-space");
  for (const stop of stops.splice(0)) stop();
  useVoice.setState({ ...IDLE_VOICE });
});

// GEL-147: outside the voice channel's page a watched Live was sound only.
describe("the floating view of a watched Live", () => {
  it("shows the Live on other pages and not on the call's own", async () => {
    const stream = watchingJonas();
    const screen = await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    await expect.element(view().getByText("Jonas")).toBeVisible();
    // The call's stream itself, playing: no second copy of the Live.
    expect(video().srcObject).toBe(stream);
    await expect.poll(() => video().videoWidth).toBe(64);

    // The stage shows it there.
    await screen.rerender(<Shell shownChannel="sofa" />);
    await expect.element(view()).not.toBeInTheDocument();

    // A page without a channel (settings, friends).
    await screen.rerender(<Shell shownChannel={null} composer={null} />);
    await expect.element(view()).toBeVisible();
  });

  it("shows nothing for a call without a Live that plays here", async () => {
    // Jonas is live, but nobody pressed "Zuschauen".
    inCall({
      sourceSubscriptions: { jonas: { s: false } },
      participants: { jonas: { pubs: ["a", "s"] } },
    });
    const screen = await render(<Shell shownChannel="plaudern" />);
    expect(view().query()).toBeNull();

    // The proof that the page would have shown one by now.
    watchingJonas();
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
  });

  it("leads back to the call", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await userEvent.click(
      view().getByRole("button", { name: "Zurück zum Anruf" }),
    );
    expect(navigate).toHaveBeenCalledExactlyOnceWith({
      to: "/s/$serverId/c/$channelId",
      params: CALL,
    });
  });

  it("closes without ending the watch, until the next Live or the call's page", async () => {
    watchingJonas();
    const watches = useVoice.getState().sourceSubscriptions;
    const screen = await render(<Shell shownChannel="plaudern" />);
    await userEvent.click(view().getByRole("button", { name: "Schließen" }));
    await expect.element(view()).not.toBeInTheDocument();
    // The button went with the view: the page has the focus.
    await expect
      .poll(() => document.activeElement)
      .toBe(document.getElementById("workspace-content"));
    // The Live still plays here: only its picture is gone.
    expect(useVoice.getState().sourceSubscriptions).toBe(watches);
    expect(watches).toEqual({ jonas: { s: true } });

    // Another channel does not bring it back.
    await screen.rerender(<Shell shownChannel="links" />);
    expect(view().query()).toBeNull();

    // Having been on the call's page does.
    await screen.rerender(<Shell shownChannel="sofa" />);
    await screen.rerender(<Shell shownChannel="links" />);
    await expect.element(view()).toBeVisible();

    // Closed again; the Live ends, and Jonas's next one shows.
    await userEvent.click(view().getByRole("button", { name: "Schließen" }));
    await expect.element(view()).not.toBeInTheDocument();
    inCall({ participants: { jonas: { pubs: ["a"] } } });
    await expect.poll(() => useFloatingLive.getState().closed).toBeNull();
    watchingJonas();
    await expect.element(view()).toBeVisible();
  });

  it("shows the own Live as a preview", async () => {
    const screenShare = pictureStream();
    inCall({ sharing: true, localScreen: screenShare });
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view().getByText("Lena (du)")).toBeVisible();
    expect(video().srcObject).toBe(screenShare);
    await expect.poll(() => video().videoWidth).toBe(64);
    // Nothing to stop watching on a preview; a Live of someone else has it.
    expect(
      view().getByRole("button", { name: "Nicht mehr zuschauen" }).query(),
    ).toBeNull();
    watchingJonas();
    await expect
      .element(view().getByRole("button", { name: "Nicht mehr zuschauen" }))
      .toBeInTheDocument();
  });
});

describe("the floating view's place", () => {
  /** The view lies in its room: under the header, above the composer and
   * inside the page's column. */
  const expectInRoom = () => {
    const at = viewBox();
    const main = box("main");
    expect(at.top).toBeGreaterThanOrEqual(box("header").bottom);
    expect(at.bottom).toBeLessThanOrEqual(box("composer").top);
    expect(at.left).toBeGreaterThanOrEqual(main.left);
    expect(at.right).toBeLessThanOrEqual(main.right);
  };

  it("moves from corner to corner and never covers the composer", async () => {
    watchingJonas();
    // A draft of several lines: the composer takes a third of the page.
    await render(<Shell shownChannel="plaudern" composer={260} />);
    await expect.element(view()).toBeVisible();
    const move = view().getByRole("button", {
      name: "In die nächste Ecke verschieben",
    });
    const main = box("main");
    const middle = {
      x: main.left + main.width / 2,
      y: (box("header").bottom + box("composer").top) / 2,
    };
    const corners = [];
    for (let step = 0; step < 4; step += 1) {
      expectInRoom();
      const at = viewBox();
      corners.push(
        `${at.top + at.height / 2 < middle.y ? "top" : "bottom"}-${
          at.left + at.width / 2 < middle.x ? "left" : "right"
        }`,
      );
      await userEvent.click(move);
    }
    expect(corners).toEqual([
      "bottom-right",
      "bottom-left",
      "top-left",
      "top-right",
    ]);
    // Bottom right again, right above the composer.
    expect(viewBox().bottom).toBe(box("composer").top - 12);
    expect(viewBox().right).toBe(main.right - 16);
  });

  it("gives way to a composer that leaves it little room", async () => {
    watchingJonas();
    // 800 high: 52 header, 56 call bar, and a composer of 560.
    await render(<Shell shownChannel="plaudern" composer={560} />);
    await expect.element(view()).toBeVisible();
    for (const corner of ["top-right", "bottom-left"] as const) {
      useFloatingLive.setState({ corner });
      await expect
        .element(page.getByRole("button", { name: "Zurück zum Anruf" }))
        .toBeVisible();
      expectInRoom();
    }
  });

  it("is dragged into another corner, which it keeps", async () => {
    watchingJonas();
    const screen = await render(
      <>
        <Shell shownChannel="plaudern" />
        <div
          data-testid="drop"
          style={{
            position: "fixed",
            top: 120,
            left: 340,
            width: 8,
            height: 8,
          }}
        />
      </>,
    );
    await expect.element(view()).toBeVisible();
    const before = viewBox();
    // The bar between its buttons is the handle.
    await userEvent.dragAndDrop(
      view().element().querySelector(".live-float-grip")!,
      page.getByTestId("drop"),
    );
    await expect.poll(() => useFloatingLive.getState().corner).toBe("top-left");
    const main = box("main");
    expect(viewBox().left).toBe(main.left + 16);
    expect(viewBox().top).toBe(box("header").bottom + 12);
    expect(viewBox().width).toBe(before.width);
    expect(navigate).not.toHaveBeenCalled();
    // The next time the view shows, it is there again.
    expect(localStorage.getItem("gelabber.liveFloat.corner")).toBe("top-left");
    await screen.rerender(<Shell shownChannel="sofa" />);
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    expect(viewBox().left).toBe(main.left + 16);
  });

  it("sits above the bottom bar on a phone", async () => {
    await page.viewport(390, 844);
    // The call bar in two rows, as a phone has it.
    dockHeight(118);
    watchingJonas();
    const screen = await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    expectInRoom();
    expect(viewBox().right).toBe(390 - 16);
    expect(viewBox().width).toBe(240);
    await expect.poll(() => video().videoWidth).toBe(64);

    // A page without a composer: right above the bar.
    await screen.rerender(<Shell shownChannel={null} composer={null} />);
    await expect.element(view()).toBeVisible();
    expect(viewBox().bottom).toBe(box("dock").top - 12);
  });
});
