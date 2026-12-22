import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import type { ReactNode } from "react";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const navigate = vi.hoisted(() => vi.fn());
/** The channel whose page is on screen, for the header's Live pill. */
const shown = vi.hoisted(() => {
  let channelId: string | undefined;
  return {
    get: () => channelId,
    /** The page the test shows, for the hooks that read it. */
    set: (channel: string | null) => {
      channelId = channel ?? undefined;
    },
  };
});
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => navigate,
  useParams: () => ({ channelId: shown.get() }),
  Link: ({ children }: { children: ReactNode }) => <a href="#">{children}</a>,
}));
const MEMBERS = [
  { user_id: "lena", name: "Lena" },
  { user_id: "jonas", name: "Jonas" },
  { user_id: "mira", name: "Mira" },
];
/** The server's channels as its query has them now (a rename changes
 * them). */
const channels = vi.hoisted(() => ({
  list: [] as { id: string; name: string }[],
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServer: () => ({ data: { members: MEMBERS, channels: channels.list } }),
}));

import { useSession } from "../auth/store.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { NotificationOfferView } from "../components/NotificationOffer.tsx";
import "../components/topNotices.css";
import "../components/ui/ui.css";
// The shell's lengths, the page column's anchor (`--lr-main`) and the
// composer's (`--lr-composer`) are the app's own rules.
import "../index.css";
import "../components/chat.css";
import "../pages/settings.css";
import type { ServerDetail } from "../servers/types.ts";
import { FloatingLiveHost } from "./FloatingLiveHost.tsx";
import { useFloatingLive } from "./floatingLive.ts";
import { FloatingLivePart } from "./floatingLivePart.ts";
import { LiveHint } from "./LiveHint.tsx";
import { CallSoundButton } from "./QuickCallSettings.tsx";
import { useVoiceRoster } from "./roster.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { IDLE_VOICE, useVoice, type VoiceState } from "./voiceStore.ts";

/** The call bar's height, as VoiceSessionControls measures it into
 * `--lr-media-space`. */
function dockHeight(px: number): void {
  document.documentElement.style.setProperty("--lr-media-space", `${px}px`);
}

/** The toasts' height, as Toasts.tsx measures it into `--lr-toast-space`. */
function toastHeight(px: number): void {
  document.documentElement.style.setProperty("--lr-toast-space", `${px}px`);
}

const CALL = { serverId: "s1", channelId: "sofa" };
const SERVER = {
  id: "s1",
  role: "member",
  permissions: ["join_voice"],
  members: MEMBERS,
  channels: [
    { id: "sofa", name: "Sofa", kind: "voice" },
    { id: "plaudern", name: "plaudern", kind: "text" },
  ],
} as unknown as ServerDetail;

/** The workspace around the view, in the app's markup: sidebar, header
 * with the Live pill, the narrow layout's Live banner, messages (with the
 * unread bar and "Zu den neuesten Nachrichten" when asked), the typing
 * line, the toasts' room, a composer `composer` pixels tall (none on a page
 * without one) and the call bar. */
function Shell({
  shownChannel,
  composer = 60,
  unread = false,
  jump = false,
  toasts = 0,
  messageToast = false,
  attachMenu = false,
  notices = null,
  belowToasts = null,
  chatPreview = false,
  saveBar,
}: {
  shownChannel: string | null;
  composer?: number | null;
  unread?: boolean;
  jump?: boolean;
  /** Toasts of this height above the composer. */
  toasts?: number;
  /** A new message's toast at the top. */
  messageToast?: boolean;
  /** The paperclip's menu open above the composer, as on a touch screen. */
  attachMenu?: boolean;
  /** The notices under the top bar (AppShell.tsx), before the page. */
  notices?: ReactNode;
  /** What sits under the toasts over the composer: on a phone the offer
   * to turn notifications on (AppShell.tsx, GEL-514). */
  belowToasts?: ReactNode;
  /** A voice channel's stage with a new message of its closed chat in its
   * top right corner (VoiceChat.tsx). */
  chatPreview?: boolean;
  /** A settings page with its "unsaved changes" bar (pages/settings.css):
   * stuck to the bottom of a long form, or under a short one. */
  saveBar?: "long" | "short";
}) {
  shown.set(shownChannel);
  return (
    <div className="app-shell app-shell-workspace has-active-media">
      {notices ? <div className="gel-top-notices">{notices}</div> : null}
      <div id="app-content">
        <div className="workspace">
          <nav className="workspace-navigation" />
          <div className="workspace-main" data-testid="main">
            <main
              id="workspace-content"
              tabIndex={-1}
              className="workspace-content"
            >
              <header className="lr-channel-header" data-testid="header">
                <LiveHint server={SERVER} variant="pill" />
              </header>
              <LiveHint server={SERVER} />
              <div
                data-testid="list"
                style={{ position: "relative", flex: 1, minHeight: 0 }}
              >
                {chatPreview ? (
                  <div className="voice-chat-preview" data-testid="preview">
                    <div style={{ height: 90 }} />
                  </div>
                ) : null}
                {unread ? (
                  <div className="lr-unread-bar" data-testid="unread">
                    <p>3 neue Nachrichten</p>
                  </div>
                ) : null}
                {jump ? (
                  // As MessagePane.tsx: the pills in their row.
                  <div className="lr-jump-pills">
                    <button
                      type="button"
                      className="lr-jump-pill lr-jump-latest"
                      data-testid="jump"
                    >
                      Zur neuesten Nachricht
                    </button>
                  </div>
                ) : null}
              </div>
              {saveBar ? (
                // The settings page scrolls; its bar sticks 12px over the
                // page's bottom edge, or stands under a short form.
                <div
                  data-testid="settings"
                  style={{ flex: "none", height: 360, overflowY: "auto" }}
                >
                  <div style={{ height: saveBar === "long" ? 2000 : 80 }} />
                  <div
                    className="settings-save-bar is-dirty"
                    data-testid="save-bar"
                  >
                    <div style={{ height: 36 }} />
                  </div>
                </div>
              ) : null}
              {composer === null ? null : (
                <>
                  <div
                    className="lr-typing-bar"
                    data-testid="typing"
                    style={{ height: 28 }}
                  />
                  <div className="lr-toast-space" />
                  <form
                    className="lr-composer"
                    data-testid="composer"
                    style={{ height: composer }}
                  >
                    {attachMenu ? (
                      <span className="lr-composer-attach">
                        <div
                          role="menu"
                          aria-label="Anhängen"
                          className="lr-composer-attach-menu"
                        >
                          {["Fotos & Videos", "Kamera", "Datei"].map((name) => (
                            <button key={name} type="button" role="menuitem">
                              {name}
                            </button>
                          ))}
                        </div>
                      </span>
                    ) : null}
                  </form>
                </>
              )}
            </main>
          </div>
        </div>
      </div>
      {toasts > 0 || belowToasts ? (
        <div className="gel-toasts">
          {toasts > 0 ? (
            <div
              className="ui-toast"
              data-testid="toast"
              style={{ height: toasts }}
            />
          ) : null}
          {belowToasts}
        </div>
      ) : null}
      <div className="gel-message-toasts" data-testid="message-toasts">
        {messageToast ? (
          <div
            className="ui-message-toast"
            data-testid="message-toast"
            style={{ height: 80 }}
          />
        ) : null}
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
      >
        <CallSoundButton />
      </section>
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

/** In the call, watching the Lives of `owners`, in the order they went
 * live; returns their streams. */
function watching(...owners: string[]): MediaStream[] {
  const streams = owners.map(() => pictureStream());
  inCall({
    sourceWatchSupported: true,
    sourceSubscriptions: Object.fromEntries(
      owners.map((owner) => [owner, { s: true }]),
    ),
    remote: Object.fromEntries(
      owners.map((owner, at) => [owner, { s: streams[at]! }]),
    ),
    participants: Object.fromEntries(
      owners.map((owner) => [owner, { pubs: ["a", "s"] }]),
    ),
  });
  useVoiceRoster.setState({
    live: {
      s1: { sofa: Object.fromEntries(owners.map((o) => [o, { s: true }])) },
    },
  });
  return streams;
}

/** In the call, watching Jonas's Live; returns its stream. */
function watchingJonas(): MediaStream {
  return watching("jonas")[0]!;
}

const view = () =>
  page.getByRole("region", { name: /in der schwebenden Ansicht$/ });
/** Where the view went; the picture's hint is a status of its own. */
const said = () => view().getByRole("status").last();
/** The view's way back, named after the call's channel. */
const BACK = "Zurück zu Sofa";

/** Less motion, from Gelabber's own switch: the view is where it goes at
 * once, so a test can measure it. */
function lessMotion(on: boolean): void {
  useInterfacePreferences.setState({ motion: on ? "reduce" : "system" });
  document.documentElement.dataset.reducedMotion = String(on);
}
const box = (testId: string) =>
  page.getByTestId(testId).element().getBoundingClientRect();
const viewBox = () => view().element().getBoundingClientRect();
const video = () => view().element().querySelector("video")!;

// The view's chunk is there before any test: a view that is not on screen
// right after a render is one the host did not show, not one still loading.
beforeAll(() => FloatingLivePart.preload());

beforeEach(async () => {
  channels.list = [
    { id: "sofa", name: "Sofa" },
    { id: "plaudern", name: "plaudern" },
  ];
  await page.viewport(1280, 800);
  lessMotion(true);
  dockHeight(56);
  localStorage.clear();
  navigate.mockReset();
  resetMediaSettingsForTests();
  useFloatingLive.setState({
    corner: "top-right",
    size: "small",
    hidden: null,
    chosen: null,
  });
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
});

afterEach(() => {
  lessMotion(false);
  clearToasts();
  document.documentElement.style.removeProperty("--lr-media-space");
  document.documentElement.style.removeProperty("--lr-toast-space");
  useVoiceRoster.setState({ live: {} });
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

  it("leads back to the call from its button and from a press on the picture", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await userEvent.click(view().getByRole("button", { name: BACK }));
    expect(navigate).toHaveBeenCalledExactlyOnceWith({
      to: "/s/$serverId/c/$channelId",
      params: CALL,
    });
    navigate.mockClear();
    // The picture is the largest target; a double click there would start
    // a fullscreen in a view that the first press left.
    await userEvent.dblClick(video());
    expect(navigate).toHaveBeenCalledWith({
      to: "/s/$serverId/c/$channelId",
      params: CALL,
    });
    expect(document.fullscreenElement).toBeNull();
  });

  it("hides the picture for that Live and keeps the watch and its sound", async () => {
    watchingJonas();
    const watches = useVoice.getState().sourceSubscriptions;
    const screen = await render(<Shell shownChannel="plaudern" />);
    const hide = view().getByRole("button", { name: "Ausblenden" });
    await expect
      .element(hide)
      .toHaveAttribute("title", "Bild ausblenden, der Ton läuft weiter");
    await userEvent.click(hide);
    await expect.element(view()).not.toBeInTheDocument();
    // The button went with the view: the page has the focus.
    await expect
      .poll(() => document.activeElement)
      .toBe(document.getElementById("workspace-content"));
    // The Live still plays here: only its picture is gone.
    expect(useVoice.getState().sourceSubscriptions).toBe(watches);
    expect(watches).toEqual({ jonas: { s: true } });

    // Another page, and the call's own page and back, do not bring it back.
    await screen.rerender(<Shell shownChannel="links" />);
    await screen.rerender(<Shell shownChannel="sofa" />);
    await screen.rerender(<Shell shownChannel="plaudern" />);
    expect(view().query()).toBeNull();

    // The Live ends, and Jonas's next one shows.
    inCall({ participants: { jonas: { pubs: ["a"] } } });
    await expect.poll(() => useFloatingLive.getState().hidden).toBeNull();
    watchingJonas();
    await expect.element(view()).toBeVisible();
  });

  it("comes back from the header's Live pill", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    const pill = page.getByTestId("header");
    // Nothing to bring back while the view shows.
    expect(
      pill.getByRole("button", { name: "Bild einblenden" }).query(),
    ).toBeNull();
    await userEvent.click(view().getByRole("button", { name: "Ausblenden" }));
    await userEvent.click(
      pill.getByRole("button", { name: "Bild einblenden" }),
    );
    await expect.element(view()).toBeVisible();
    expect(
      pill.getByRole("button", { name: "Bild einblenden" }).query(),
    ).toBeNull();
  });

  it("comes back from the call bar's stream sound", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await userEvent.click(view().getByRole("button", { name: "Ausblenden" }));
    await userEvent.click(
      page.getByTestId("dock").getByRole("button", { name: "Live-Ton" }),
    );
    await userEvent.click(
      page.getByRole("dialog").getByRole("button", { name: "Bild einblenden" }),
    );
    await expect.element(view()).toBeVisible();
    // The sound's popover closed with it.
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  });

  // GEL-515 (F20): the volumes are the headset arrow's; the stream sound
  // keeps the Live's mute.
  it("holds the Live's mute and no volume in the call bar's stream sound", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await userEvent.click(
      page.getByTestId("dock").getByRole("button", { name: "Live-Ton" }),
    );
    const dialog = page.getByRole("dialog", { name: "Live-Ton" });
    await expect.element(dialog).toBeVisible();
    expect(dialog.getByRole("slider").query()).toBeNull();
    const mute = dialog.getByRole("switch", { name: "Live-Ton stummschalten" });
    await expect.element(mute).not.toBeChecked();
    await userEvent.click(mute);
    expect(useMediaSettings.getState().sourceAudioMuted).toBe(true);
    await expect.element(mute).toBeChecked();
  });

  it("is off for good when the voice settings say so", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    useMediaSettings.getState().patch({ liveFloat: false });
    await expect.element(view()).not.toBeInTheDocument();
    // And nothing offers to bring it back.
    await userEvent.click(
      page.getByTestId("dock").getByRole("button", { name: "Live-Ton" }),
    );
    await expect.element(page.getByRole("dialog")).toBeVisible();
    expect(
      page.getByRole("button", { name: "Bild einblenden" }).query(),
    ).toBeNull();
  });

  it("hands the focus to the page when the Live ends under it", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    view().getByRole("button", { name: "Ausblenden" }).element().focus();
    inCall({ participants: { jonas: { pubs: ["a"] } } });
    await expect.element(view()).not.toBeInTheDocument();
    await expect
      .poll(() => document.activeElement)
      .toBe(document.getElementById("workspace-content"));
  });

  it("does not float the own Live", async () => {
    inCall({ sharing: true, localScreen: pictureStream() });
    useVoiceRoster.setState({ live: { s1: { sofa: { lena: { s: true } } } } });
    const screen = await render(<Shell shownChannel="plaudern" />);
    // The proof that the page would have shown one by now.
    watching("lena", "jonas");
    useVoice.setState({ sharing: true, localScreen: pictureStream() });
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await expect.element(view().getByText("Jonas")).toBeVisible();
    // Only Jonas's: no step to the own one.
    expect(view().getByRole("group").query()).toBeNull();
  });

  it("says which of several Lives it shows and steps through them", async () => {
    const [mira, jonas] = watching("mira", "jonas");
    await render(<Shell shownChannel="plaudern" />);
    const steps = view().getByRole("group", { name: "Live 1 von 2" });
    await expect.element(steps).toBeVisible();
    await expect.element(steps.getByText("1/2")).toBeVisible();
    expect(video().srcObject).toBe(mira);

    await userEvent.click(
      view().getByRole("button", { name: "Nächstes Live" }),
    );
    await expect
      .element(view().getByRole("group", { name: "Live 2 von 2" }))
      .toBeVisible();
    await expect.element(view().getByText("Jonas")).toBeVisible();
    expect(video().srcObject).toBe(jonas);

    // Round the end, both ways.
    await userEvent.click(
      view().getByRole("button", { name: "Nächstes Live" }),
    );
    expect(video().srcObject).toBe(mira);
    await userEvent.click(
      view().getByRole("button", { name: "Vorheriges Live" }),
    );
    expect(video().srcObject).toBe(jonas);
    // The one the viewer chose ends: the first one shows.
    watching("mira");
    await expect
      .poll(() => video().srcObject)
      .toBe(useVoice.getState().remote.mira!.s);
    expect(view().getByRole("group").query()).toBeNull();
  });
});

describe("the floating view's place", () => {
  /** The view lies in its room: under the header, above the typing line
   * and the composer and inside the page's column. */
  const expectInRoom = () => {
    const at = viewBox();
    const main = box("main");
    expect(at.top).toBeGreaterThanOrEqual(box("header").bottom);
    expect(at.bottom).toBeLessThanOrEqual(box("typing").top);
    expect(at.left).toBeGreaterThanOrEqual(main.left);
    expect(at.right).toBeLessThanOrEqual(main.right);
  };
  const apart = (a: DOMRect, b: DOMRect) =>
    a.right <= b.left ||
    b.right <= a.left ||
    a.bottom <= b.top ||
    b.bottom <= a.top;

  it("starts top right, beside the header's Live pill", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    expect(viewBox().top).toBe(box("header").bottom + 12);
    expect(viewBox().right).toBe(box("main").right - 16);
  });

  it("goes to the corner and size picked in its menu, without moving the button away", async () => {
    watchingJonas();
    // A draft of several lines: the composer takes a third of the page.
    await render(<Shell shownChannel="plaudern" composer={260} />);
    await expect.element(view()).toBeVisible();
    const place = view().getByRole("button", { name: "Position und Größe" });
    const main = box("main");
    const middle = {
      x: main.left + main.width / 2,
      y: (box("header").bottom + box("typing").top) / 2,
    };
    for (const [name, corner] of [
      ["Unten links", "bottom-left"],
      ["Oben links", "top-left"],
      ["Unten rechts", "bottom-right"],
      ["Oben rechts", "top-right"],
    ] as const) {
      await userEvent.click(place);
      const item = page.getByRole("menuitemradio", { name });
      await expect.element(item).toHaveAttribute("aria-checked", "false");
      await userEvent.click(item);
      await expect.element(page.getByRole("menu")).not.toBeInTheDocument();
      expectInRoom();
      const at = viewBox();
      expect(
        `${at.top + at.height / 2 < middle.y ? "top" : "bottom"}-${
          at.left + at.width / 2 < middle.x ? "left" : "right"
        }`,
      ).toBe(corner);
    }
    expect(localStorage.getItem("gelabber.liveFloat.corner")).toBe("top-right");

    // Large: half the window, the room's width at most.
    const small = viewBox().width;
    await userEvent.click(place);
    await userEvent.click(page.getByRole("menuitemradio", { name: "Groß" }));
    await expect.poll(() => viewBox().width).toBeGreaterThan(small);
    expect(viewBox().width).toBe(Math.min(640, main.width - 32));
    expectInRoom();
    expect(localStorage.getItem("gelabber.liveFloat.size")).toBe("large");
  });

  it("gives way to a composer that leaves it little room", async () => {
    watchingJonas();
    // 800 high: 52 header, 56 call bar, and a composer of 530.
    await render(<Shell shownChannel="plaudern" composer={530} />);
    await expect.element(view()).toBeVisible();
    for (const corner of ["top-right", "bottom-left"] as const) {
      for (const size of ["small", "large"] as const) {
        useFloatingLive.setState({ corner, size });
        await expect
          .element(page.getByRole("button", { name: BACK }))
          .toBeVisible();
        expectInRoom();
      }
    }
  });

  it("ends above the typing line and the toasts", async () => {
    watchingJonas();
    useFloatingLive.setState({ corner: "bottom-right" });
    toastHeight(120);
    const screen = await render(<Shell shownChannel="plaudern" toasts={120} />);
    await expect.element(view()).toBeVisible();
    expect(viewBox().bottom).toBe(box("typing").top - 12);
    expect(apart(viewBox(), box("toast"))).toBe(true);

    // A page without a composer: above the toasts over the call bar.
    await screen.rerender(
      <Shell shownChannel={null} composer={null} toasts={120} />,
    );
    await expect.element(view()).toBeVisible();
    expect(apart(viewBox(), box("toast"))).toBe(true);
    expect(viewBox().bottom).toBeLessThanOrEqual(box("toast").top - 12);
  });

  it("starts under the unread bar and a new message's toast", async () => {
    watchingJonas();
    const screen = await render(<Shell shownChannel="plaudern" unread />);
    await expect.element(view()).toBeVisible();
    expect(viewBox().top).toBe(box("unread").bottom + 12);

    await screen.rerender(
      <Shell shownChannel="plaudern" unread messageToast />,
    );
    await expect
      .poll(() => viewBox().top)
      .toBe(box("message-toasts").bottom + 12);
    expect(apart(viewBox(), box("message-toast"))).toBe(true);
    expectInRoom();
  });

  it("lets the paperclip's menu open over it", async () => {
    watchingJonas();
    useFloatingLive.setState({ corner: "bottom-left" });
    await render(<Shell shownChannel="plaudern" attachMenu />);
    await expect.element(view()).toBeVisible();
    const items = page.getByRole("menuitem").elements();
    expect(items).toHaveLength(3);
    // The view's corner is where the menu opens: each item it would cover
    // is pressed, not the view.
    expect(
      items.some((item) => !apart(item.getBoundingClientRect(), viewBox())),
    ).toBe(true);
    for (const item of items) {
      const at = item.getBoundingClientRect();
      expect(
        document.elementFromPoint(at.left + 12, at.top + at.height / 2),
      ).toBe(item);
    }
  });

  it("leaves the jump to the newest message the width beside it", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" jump />);
    await expect.element(view()).toBeVisible();
    for (const corner of ["bottom-left", "bottom-right"] as const) {
      useFloatingLive.setState({ corner });
      await expect.poll(() => apart(viewBox(), box("jump"))).toBe(true);
      // Centred in what is left of the list's width.
      const list = box("list");
      const rest =
        corner === "bottom-left"
          ? { left: viewBox().right, right: list.right }
          : { left: list.left, right: viewBox().left };
      await expect
        .poll(() => {
          const jump = box("jump");
          return Math.round(jump.left + jump.width / 2);
        })
        .toBe(Math.round((rest.left + rest.right) / 2));
    }
    // In a top corner it is the list's middle again.
    useFloatingLive.setState({ corner: "top-left" });
    await expect
      .poll(() => {
        const jump = box("jump");
        return Math.round(jump.left + jump.width / 2);
      })
      .toBe(Math.round(box("list").left + box("list").width / 2));
  });

  it("is dragged into another corner from its name or its picture, and keeps it", async () => {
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
        <div
          data-testid="drop-bottom-right"
          style={{
            position: "fixed",
            top: 600,
            left: 1100,
            width: 8,
            height: 8,
          }}
        />
      </>,
    );
    await expect.element(view()).toBeVisible();
    const before = viewBox();
    // A press on whose Live it is that moves is a drag.
    await userEvent.dragAndDrop(
      view().getByText("Jonas"),
      page.getByTestId("drop"),
    );
    await expect.poll(() => useFloatingLive.getState().corner).toBe("top-left");
    const main = box("main");
    expect(viewBox().left).toBe(main.left + 16);
    expect(viewBox().top).toBe(box("header").bottom + 12);
    expect(viewBox().width).toBe(before.width);
    expect(navigate).not.toHaveBeenCalled();
    // The picture moves it too.
    await userEvent.dragAndDrop(video(), page.getByTestId("drop-bottom-right"));
    await expect
      .poll(() => useFloatingLive.getState().corner)
      .toBe("bottom-right");
    expect(navigate).not.toHaveBeenCalled();
    // A screen reader hears where the drop took it.
    await expect.element(said()).toHaveTextContent("Verschoben: Unten rechts");
    // The next time the view shows, it is there again.
    expect(localStorage.getItem("gelabber.liveFloat.corner")).toBe(
      "bottom-right",
    );
    await screen.rerender(<Shell shownChannel="sofa" />);
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    expect(viewBox().right).toBe(main.right - 16);
  });

  it("docks under the header on a phone, in the Live banner's place", async () => {
    await page.viewport(390, 844);
    // The call bar in two rows, as a phone has it.
    dockHeight(118);
    watchingJonas();
    const screen = await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    const header = box("header");
    expect(viewBox().top).toBe(header.bottom);
    expect(viewBox().left).toBe(0);
    expect(viewBox().right).toBe(390);
    // Its strip replaces the banner, and the page keeps room for it.
    await expect
      .element(page.getByText("ist live in", { exact: false }))
      .not.toBeVisible();
    expect(box("list").top).toBeGreaterThanOrEqual(viewBox().bottom);
    // The newest messages stay clear: the strip is a header's height.
    expect(viewBox().height).toBeLessThan(80);
    await expect.element(view().getByText("Jonas")).toBeVisible();
    await userEvent.click(video());
    expect(navigate).toHaveBeenCalledOnce();

    // Hidden: the banner is back, with the way to the picture.
    await userEvent.click(view().getByRole("button", { name: "Ausblenden" }));
    await expect
      .element(page.getByText("ist live in", { exact: false }))
      .toBeVisible();
    expect(box("list").top).toBeLessThan(header.bottom + 60);
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await userEvent.click(
      page.getByRole("button", { name: "Bild einblenden" }),
    );
    await expect.element(view()).toBeVisible();
  });
});

// GEL-513: the smaller points of GEL-147's design review.
describe("the floating view's bar, motion and reports", () => {
  const bar = () => view().element().querySelector(".live-float-bar")!;

  it("names whose Live it is and the call it leads back to", async () => {
    watchingJonas();
    const screen = await render(<Shell shownChannel="plaudern" />);
    await expect
      .element(
        page.getByRole("region", {
          name: "Live von Jonas in der schwebenden Ansicht",
        }),
      )
      .toBeVisible();
    const back = view().getByRole("button", { name: "Zurück zu Sofa" });
    await expect.element(back).toHaveAttribute("title", "Zurück zu Sofa");
    // The Live tag and the name are the bar's words, not the picture's.
    expect(bar().textContent).toContain("Live");
    expect(bar().textContent).toContain("Jonas");
    expect(view().element().querySelector("figcaption")).toBeNull();

    // A call whose channel is not known yet: neither at the join nor in
    // the server's list.
    channels.list = [];
    useVoice.setState({ channelName: null });
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await expect
      .element(view().getByRole("button", { name: "Zurück zum Anruf" }))
      .toBeVisible();
  });

  it("offers the picture's actions the desktop app offers, without pin and large view", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect
      .element(view().getByRole("button", { name: "Nicht mehr zuschauen" }))
      .toBeInTheDocument();
    await expect
      .element(view().getByRole("button", { name: "Ton und Bild" }))
      .toBeInTheDocument();
    expect(view().getByRole("button", { name: "Vollbild" }).query()).toBeNull();
    expect(view().getByRole("button", { name: "Anheften" }).query()).toBeNull();
  });

  it("marks the bar's free space as the handle", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    const grip = bar().querySelector(".live-float-grip")!;
    const mark = getComputedStyle(grip, "::before");
    expect(mark.width).toBe("12px");
    expect(mark.backgroundImage).toContain("radial-gradient");
    expect(grip.getBoundingClientRect().width).toBeGreaterThanOrEqual(16);
  });

  it("says where it went after a move or a new size", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    const status = said();
    await expect.element(status).toHaveTextContent("");
    const place = view().getByRole("button", { name: "Position und Größe" });
    await userEvent.click(place);
    await userEvent.click(
      page.getByRole("menuitemradio", { name: "Unten links" }),
    );
    await expect.element(status).toHaveTextContent("Verschoben: Unten links");
    await userEvent.click(place);
    await userEvent.click(page.getByRole("menuitemradio", { name: "Groß" }));
    await expect.element(status).toHaveTextContent("Größe: Groß");
  });

  it("keeps its buttons' focus rings whole", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    const hide = view().getByRole("button", { name: "Ausblenden" }).element();
    // From the keyboard, as `:focus-visible` shows the ring.
    view()
      .getByRole("button", { name: "Position und Größe" })
      .element()
      .focus();
    await userEvent.tab();
    expect(document.activeElement).toBe(hide);
    const style = getComputedStyle(hide);
    const reach =
      parseFloat(style.outlineWidth) + parseFloat(style.outlineOffset);
    expect(reach).toBeGreaterThan(0);
    const ring = hide.getBoundingClientRect();
    for (
      let parent = hide.parentElement;
      parent && !parent.classList.contains("live-float-area");
      parent = parent.parentElement
    ) {
      if (getComputedStyle(parent).overflow === "visible") continue;
      const clip = parent.getBoundingClientRect();
      expect(clip.top).toBeLessThanOrEqual(ring.top - reach);
      expect(clip.right).toBeGreaterThanOrEqual(ring.right + reach);
    }
  });

  it("says in a toast that the Live in it ended", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    inCall({ participants: { jonas: { pubs: ["a"] } } });
    await expect.element(view()).not.toBeInTheDocument();
    await expect
      .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
      .toEqual(["Live von Jonas ist beendet"]);
  });

  it("says so also when the Live stops playing first and ends within a second", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    // The call says first that it no longer plays here, while Jonas still
    // shares; then that the share ended.
    useVoice.setState({ sourceSubscriptions: {}, remote: {} });
    await expect.element(view()).not.toBeInTheDocument();
    expect(useToasts.getState().toasts).toEqual([]);
    useVoice.setState({ participants: { jonas: { pubs: ["a"] } } });
    await expect
      .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
      .toEqual(["Live von Jonas ist beendet"]);
  });

  it("says nothing for a Live that ends more than a second after it left", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    useVoice.setState({ sourceSubscriptions: {}, remote: {} });
    await expect.element(view()).not.toBeInTheDocument();
    const later = Date.now() + 1500;
    vi.spyOn(Date, "now").mockReturnValue(later);
    useVoice.setState({ participants: { jonas: { pubs: ["a"] } } });
    await new Promise(requestAnimationFrame);
    expect(useToasts.getState().toasts).toEqual([]);
    vi.mocked(Date.now).mockRestore();
  });

  it("says nothing when the viewer went back to the call or left it", async () => {
    watchingJonas();
    const screen = await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    // Back on the call's page, the stage shows the Live; its end is the
    // stage's to show.
    await screen.rerender(<Shell shownChannel="sofa" />);
    await expect.element(view()).not.toBeInTheDocument();
    inCall({ participants: { jonas: { pubs: ["a"] } } });
    await screen.rerender(<Shell shownChannel="sofa" />);
    await new Promise(requestAnimationFrame);
    expect(useToasts.getState().toasts).toEqual([]);

    // Leaving the call ends what the view showed without a word.
    watchingJonas();
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    useVoice.setState({ ...IDLE_VOICE });
    await expect.element(view()).not.toBeInTheDocument();
    await new Promise(requestAnimationFrame);
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("names the call's channel as the server now calls it", async () => {
    watchingJonas();
    const screen = await render(<Shell shownChannel="plaudern" />);
    await expect
      .element(view().getByRole("button", { name: BACK }))
      .toBeVisible();
    channels.list = [{ id: "sofa", name: "Couch" }];
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await expect
      .element(view().getByRole("button", { name: "Zurück zu Couch" }))
      .toBeVisible();
  });

  it("says nothing when the viewer stopped watching or hid it", async () => {
    watchingJonas();
    const screen = await render(<Shell shownChannel="plaudern" />);
    await userEvent.click(
      view().getByRole("button", { name: "Nicht mehr zuschauen" }),
    );
    await expect.element(view()).not.toBeInTheDocument();
    // Jonas still shares: it was the viewer who stopped.
    expect(useVoice.getState().participants.jonas?.pubs).toContain("s");

    watchingJonas();
    await screen.rerender(<Shell shownChannel="plaudern" />);
    await userEvent.click(view().getByRole("button", { name: "Ausblenden" }));
    await expect.element(view()).not.toBeInTheDocument();
    inCall({ participants: { jonas: { pubs: ["a"] } } });
    await screen.rerender(<Shell shownChannel="plaudern" />);
    expect(useToasts.getState().toasts).toEqual([]);
  });

  it("comes in, glides to a new corner and leaves, unless less motion is asked for", async () => {
    lessMotion(false);
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeInTheDocument();
    const element = view().element();
    expect(getComputedStyle(element).animationName).toBe("live-float-in");
    expect(getComputedStyle(element).animationDuration).toBe("0.18s");
    // What the view plays, however quickly the machine gets there.
    const animate = vi.spyOn(element, "animate");
    const played = () =>
      animate.mock.calls.map(([keyframes, options]) => ({
        keyframes,
        duration: (options as KeyframeAnimationOptions).duration,
      }));

    const place = view().getByRole("button", { name: "Position und Größe" });
    await userEvent.click(place);
    await userEvent.click(
      page.getByRole("menuitemradio", { name: "Unten links" }),
    );
    const [glide] = played();
    expect(glide?.duration).toBe(180);
    // From where it was, top right, to the bottom left corner.
    const [start] = glide!.keyframes as Keyframe[];
    expect(String(start!.translate)).toMatch(
      /^-?\d+(\.\d+)?px -\d+(\.\d+)?px$/,
    );
    expect(parseFloat(String(start!.translate).split(" ")[0]!)).toBeGreaterThan(
      0,
    );

    // "Ausblenden" plays it backwards before the view goes.
    await userEvent.click(view().getByRole("button", { name: "Ausblenden" }));
    expect(played()[1]?.duration).toBe(130);
    await expect.element(view()).not.toBeInTheDocument();
    expect(useFloatingLive.getState().hidden).toBe("jonas");

    // With less motion: there at once, and gone at once.
    lessMotion(true);
    useFloatingLive.setState({ hidden: null });
    await expect.element(view()).toBeVisible();
    const still = vi.spyOn(view().element(), "animate");
    expect(getComputedStyle(view().element()).animationName).toBe("none");
    await userEvent.click(place);
    await userEvent.click(
      page.getByRole("menuitemradio", { name: "Oben rechts" }),
    );
    await userEvent.click(view().getByRole("button", { name: "Ausblenden" }));
    expect(view().query()).toBeNull();
    expect(still).not.toHaveBeenCalled();
  });

  it("starts under a voice channel's chat preview in the top right corner", async () => {
    watchingJonas();
    useFloatingLive.setState({ corner: "top-right" });
    const screen = await render(<Shell shownChannel="plaudern" chatPreview />);
    await expect.element(view()).toBeVisible();
    expect(viewBox().top).toBe(box("preview").bottom + 12);
    // The top left corner is clear of it.
    useFloatingLive.setState({ corner: "top-left" });
    await screen.rerender(<Shell shownChannel="plaudern" chatPreview />);
    await expect.poll(() => viewBox().top).toBe(box("header").bottom + 12);
  });

  it("ends above a settings page's unsaved changes", async () => {
    watchingJonas();
    useFloatingLive.setState({ corner: "bottom-right" });
    const screen = await render(
      <Shell shownChannel={null} composer={null} saveBar="long" />,
    );
    await expect.element(view()).toBeVisible();
    // Stuck to the bottom of a long form.
    expect(box("save-bar").bottom).toBe(box("settings").bottom - 12);
    await expect.poll(() => viewBox().bottom).toBe(box("save-bar").top - 12);
    // Under a short form the bar stands higher up: the view keeps clear of
    // it there too, so it never covers "Speichern".
    await screen.rerender(
      <Shell shownChannel={null} composer={null} saveBar="short" />,
    );
    await expect
      .poll(() => box("save-bar").bottom)
      .toBeLessThan(box("settings").bottom - 100);
    await expect.poll(() => viewBox().bottom).toBe(box("save-bar").top - 12);
  });
});

// GEL-152: a received picture keeps the screen on while it plays; the
// floating view shows one the viewer watches, on a page or as the phone's
// strip, and keeps nothing on once hidden.
describe("the floating view and the screen", () => {
  const released = vi.fn();
  const request = vi.fn(async (type: string) => {
    void type;
    const sentinel = new EventTarget() as EventTarget & {
      release: () => Promise<void>;
    };
    sentinel.release = async () => {
      released();
      sentinel.dispatchEvent(new Event("release"));
    };
    return sentinel;
  });
  beforeEach(() => {
    Object.defineProperty(navigator, "wakeLock", {
      configurable: true,
      value: { request },
    });
  });
  afterEach(() => {
    delete (navigator as { wakeLock?: unknown }).wakeLock;
    request.mockClear();
    released.mockClear();
  });

  it("keeps the screen on while its picture plays, until it is hidden", async () => {
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    await expect.poll(() => request.mock.calls).toEqual([["screen"]]);
    expect(released).not.toHaveBeenCalled();

    await userEvent.click(view().getByRole("button", { name: "Ausblenden" }));
    await expect.element(view()).not.toBeInTheDocument();
    await expect.poll(() => released.mock.calls.length).toBe(1);
  });

  it("keeps the screen on from the phone's strip too", async () => {
    await page.viewport(390, 844);
    dockHeight(118);
    watchingJonas();
    await render(<Shell shownChannel="plaudern" />);
    await expect.element(view()).toBeVisible();
    await expect.poll(() => request.mock.calls).toEqual([["screen"]]);
  });
});

// GEL-201 with GEL-147: the offer to turn notifications on hangs under the
// top bar, a new message's pop-up comes in at the top right, and the view
// floats there too. None covers another.
describe("the floating view and the notices under the top bar", () => {
  const apart = (a: DOMRect, b: DOMRect) =>
    a.right <= b.left ||
    b.right <= a.left ||
    a.bottom <= b.top ||
    b.bottom <= a.top;
  const nothing = () => {};
  const offer = (
    <NotificationOfferView show onAccept={nothing} onDismiss={nothing} />
  );
  const card = () =>
    page
      .getByRole("region", { name: "Benachrichtigungen" })
      .element()
      .getBoundingClientRect();

  it("starts under the offer where it would reach under it", async () => {
    watchingJonas();
    useFloatingLive.setState({ size: "large" });
    await render(
      <Shell shownChannel="plaudern" messageToast notices={offer} />,
    );
    await expect.element(view()).toBeVisible();
    // Large, it reaches from the right edge past the window's middle.
    expect(viewBox().left).toBeLessThan(card().right);
    await expect.poll(() => apart(viewBox(), card())).toBe(true);
    expect(apart(viewBox(), box("message-toast"))).toBe(true);
    expect(apart(card(), box("message-toast"))).toBe(true);
  });

  // GEL-514 (F22): on a phone the offer sits at the bottom, over the
  // composer, away from the strip docked under the header.
  it("leaves the offer to the bottom on a phone, clear of the docked strip", async () => {
    await page.viewport(390, 844);
    dockHeight(118);
    watchingJonas();
    await render(<Shell shownChannel="plaudern" belowToasts={offer} />);
    await expect.element(view()).toBeVisible();
    expect(viewBox().top).toBe(box("header").bottom);
    await expect.poll(() => card().bottom).toBe(box("composer").top - 12);
    expect(apart(card(), viewBox())).toBe(true);
  });

  // The offer stays until it is answered: while the paperclip's menu is
  // open over the composer, the card steps out of its way.
  it("lets the paperclip's menu open over the offer on a phone", async () => {
    await page.viewport(390, 844);
    const shell = await render(
      <Shell shownChannel={null} belowToasts={offer} />,
    );
    await expect.poll(() => card().bottom).toBe(box("composer").top - 12);
    const under = card();
    await shell.rerender(
      <Shell shownChannel={null} attachMenu belowToasts={offer} />,
    );
    const items = page.getByRole("menuitem").elements();
    expect(items).toHaveLength(3);
    // Where the card was, the menu is.
    expect(
      items.some((item) => !apart(item.getBoundingClientRect(), under)),
    ).toBe(true);
    for (const item of items) {
      const at = item.getBoundingClientRect();
      expect(
        document.elementFromPoint(at.left + 12, at.top + at.height / 2),
      ).toBe(item);
    }
    await expect
      .element(page.getByRole("region", { name: "Benachrichtigungen" }))
      .not.toBeInTheDocument();
    // Closed, the card is back.
    await shell.rerender(<Shell shownChannel={null} belowToasts={offer} />);
    await expect
      .element(page.getByRole("region", { name: "Benachrichtigungen" }))
      .toBeVisible();
  });

  // GEL-513: on a phone a new message's pop-up runs the full width; it
  // comes in under the header and the docked strip, and the offer at the
  // bottom stays clear of it (GEL-514).
  it("lets a new message's pop-up come in under the strip, away from the offer on a phone", async () => {
    await page.viewport(390, 844);
    dockHeight(118);
    watchingJonas();
    await render(
      <Shell shownChannel="plaudern" messageToast belowToasts={offer} />,
    );
    await expect.element(view()).toBeVisible();
    const toast = () => box("message-toast");
    await expect.poll(() => toast().top).toBe(viewBox().bottom + 8);
    await expect.poll(() => card().bottom).toBe(box("composer").top - 12);
    expect(apart(toast(), box("header"))).toBe(true);
    expect(apart(toast(), viewBox())).toBe(true);
    expect(apart(toast(), card())).toBe(true);
  });

  it("lets a new message's pop-up come in under the page's Live banner on a phone", async () => {
    await page.viewport(390, 844);
    dockHeight(118);
    watchingJonas();
    useFloatingLive.setState({ hidden: "jonas" });
    await render(<Shell shownChannel="plaudern" messageToast />);
    const banner = () =>
      page
        .getByText("ist live in", { exact: false })
        .element()
        .closest(".lr-live-hint")!
        .getBoundingClientRect();
    await expect
      .element(page.getByText("ist live in", { exact: false }))
      .toBeVisible();
    expect(banner().top).toBe(box("header").bottom);
    await expect.poll(() => box("message-toast").top).toBe(banner().bottom + 8);
  });

  it("lets a new message's pop-up come in under the strip on a phone without notices", async () => {
    await page.viewport(390, 844);
    dockHeight(118);
    watchingJonas();
    await render(<Shell shownChannel="plaudern" messageToast />);
    await expect.element(view()).toBeVisible();
    await expect
      .poll(() => box("message-toast").top)
      .toBe(viewBox().bottom + 8);
    expect(apart(box("message-toast"), box("header"))).toBe(true);
  });
});
