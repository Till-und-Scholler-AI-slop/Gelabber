import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => () => undefined,
}));
vi.mock("../servers/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/queries.ts")>()),
  useServer: () => ({
    data: {
      members: [
        { user_id: "jonas", name: "Jonas" },
        { user_id: "mira", name: "Mira" },
      ],
      channels: [{ id: "sofa", name: "Sofa" }],
    },
  }),
}));

import { useSession } from "../auth/store.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import "../index.css";
import { FloatingLiveHost } from "./FloatingLiveHost.tsx";
import { FloatingLivePart } from "./floatingLivePart.ts";
import { popIn } from "./popout.ts";
import { PopoutHost } from "./PopoutHost.tsx";
import { toggleSourceWatch } from "./session.ts";
import { VoiceTile } from "./VoiceTile.tsx";
import { IDLE_VOICE, useVoice } from "./voiceStore.ts";

const stops: (() => void)[] = [];

/** A stream with a moving picture. */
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

/** The stage of a call with Jonas's watched Live, Mira's camera and the own
 * one, under the hosts the app shell keeps on every page. */
function App({ stage = true }: { stage?: boolean }) {
  const voice = useVoice();
  const watching = voice.sourceSubscriptions.jonas?.s === true;
  return (
    <>
      {stage ? (
        <div style={{ width: 480 }}>
          <VoiceTile
            stream={voice.remote.jonas?.s ?? null}
            label="Jonas — Live"
            picture={{ userId: "jonas", kind: "s" }}
            caption={false}
            screen
            sourceWatch={{
              watching,
              toggle: () => toggleSourceWatch("jonas", "s"),
              owner: "jonas",
            }}
          />
          <VoiceTile
            stream={voice.remote.mira?.v ?? null}
            label="Mira"
            picture={{ userId: "mira", kind: "v" }}
            caption={false}
          />
          <VoiceTile
            stream={voice.localCamera}
            label="Lena"
            caption={false}
            own
          />
        </div>
      ) : null}
      <FloatingLiveHost shownChannel={stage ? "sofa" : "plaudern"} />
      <PopoutHost />
    </>
  );
}

const tile = (name: string) => page.getByRole("figure", { name });
const openMenu = (name: string) =>
  tile(name)
    .getByRole("button", { name: /^(Ton und Bild|Bildoptionen)$/ })
    .click();
const entry = () => page.getByRole("button", { name: "Eigenes Fenster" });
const popOutFrom = async (name: string) => {
  await openMenu(name);
  await entry().click();
};
const back = (name: string) =>
  tile(name).getByRole("button", { name: "Zurückholen" });
const playsIn = (name: string) =>
  tile(name).element().querySelector("video")!.srcObject;

let live: MediaStream;
let camera: MediaStream;

beforeAll(() => FloatingLivePart.preload());

beforeEach(() => {
  live = pictureStream();
  camera = pictureStream();
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena" } as never,
  });
  useVoice.setState({
    ...IDLE_VOICE,
    status: "joined",
    connection: "connected",
    serverId: "s1",
    channelId: "sofa",
    channelName: "Sofa",
    sourceWatchSupported: true,
    sourceSubscriptions: { jonas: { s: true } },
    localCamera: pictureStream(),
    participants: { jonas: { pubs: ["a", "s"] }, mira: { pubs: ["a", "v"] } },
    remote: { jonas: { s: live }, mira: { v: camera } },
  });
});

afterEach(() => {
  popIn();
  clearToasts();
  useVoice.setState({ ...IDLE_VOICE });
  useSession.setState({ status: "unknown", user: null });
  for (const stop of stops.splice(0)) stop();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("a picture in a window of its own (GEL-238)", () => {
  /** The browser's windows, as frames: a headless browser opens none. */
  let frames: HTMLIFrameElement[];
  const requestWindow = vi.fn(async () => {
    const frame = document.createElement("iframe");
    document.body.append(frame);
    frames.push(frame);
    const opened = frame.contentWindow!;
    // Leaving the page fires `pagehide`, as closing the window does.
    opened.close = () => frame.remove();
    return opened;
  });
  const shown = (at = 0) => {
    const content = frames[at]?.contentDocument;
    return content
      ? {
          text: content.querySelector(".voice-popout-name")?.textContent,
          stream: content.querySelector("video")?.srcObject,
          title: content.title,
        }
      : null;
  };

  beforeEach(() => {
    frames = [];
    requestWindow.mockClear();
    vi.stubGlobal("documentPictureInPicture", { requestWindow });
  });
  afterEach(() => frames.forEach((frame) => frame.remove()));

  it("moves a watched Live there and back, and goes on watching it", async () => {
    await render(<App />);
    const watches = useVoice.getState().sourceSubscriptions;
    await popOutFrom("Jonas — Live");
    await expect
      .poll(() => shown())
      .toEqual({
        text: "Jonas — Live",
        // The call's stream itself: no second connection.
        stream: live,
        title: "Jonas — Live – Gelabber",
      });
    const stage = tile("Jonas — Live");
    await expect.element(stage.getByText("In eigenem Fenster")).toBeVisible();
    expect(playsIn("Jonas — Live")).toBeNull();
    // Its sound stays in the tab, and so does the way to turn it down.
    await expect
      .element(stage.getByRole("button", { name: "Ton aus" }))
      .toBeInTheDocument();
    await expect
      .element(stage.getByRole("button", { name: "Vollbild" }))
      .not.toBeInTheDocument();

    await back("Jonas — Live").click();
    await expect.poll(() => frames[0]!.isConnected).toBe(false);
    await expect.element(back("Jonas — Live")).not.toBeInTheDocument();
    expect(playsIn("Jonas — Live")).toBe(live);
    // The button went; the keyboard is still on the picture.
    expect(
      tile("Jonas — Live").element().contains(document.activeElement),
    ).toBe(true);
    expect(useVoice.getState().sourceSubscriptions).toBe(watches);
  });

  it("is back on the stage when the window is closed, or asked to from there", async () => {
    await render(<App />);
    await popOutFrom("Mira");
    await expect.poll(() => shown()?.text).toBe("Mira");
    // The window's own close button.
    frames[0]!.remove();
    await expect.poll(() => playsIn("Mira")).toBe(camera);

    await popOutFrom("Mira");
    await expect.poll(() => shown(1)?.text).toBe("Mira");
    frames[1]!.contentDocument!.querySelector("button")!.click();
    await expect.poll(() => playsIn("Mira")).toBe(camera);
    expect(frames[1]!.isConnected).toBe(false);
  });

  it("has one window: a second picture takes it, the first goes back", async () => {
    await render(<App />);
    await popOutFrom("Jonas — Live");
    await expect.element(back("Jonas — Live")).toBeVisible();
    await popOutFrom("Mira");
    await expect
      .poll(() => shown())
      .toEqual({ text: "Mira", stream: camera, title: "Mira – Gelabber" });
    expect(requestWindow).toHaveBeenCalledOnce();
    expect(playsIn("Jonas — Live")).toBe(live);
    await expect.element(back("Mira")).toBeVisible();
  });

  it("stays over other channels, where the floating view does not repeat it", async () => {
    const floating = page.getByRole("region", {
      name: "Live von Jonas in der schwebenden Ansicht",
    });
    const screen = await render(<App stage={false} />);
    await expect.element(floating).toBeVisible();
    await screen.rerender(<App />);
    await popOutFrom("Jonas — Live");
    await expect.poll(() => shown()?.stream).toBe(live);
    await screen.rerender(<App stage={false} />);
    await expect.element(tile("Mira")).not.toBeInTheDocument();
    await expect.element(floating).not.toBeInTheDocument();
    expect(shown()?.stream).toBe(live);

    frames[0]!.remove();
    await expect.element(floating).toBeVisible();
  });

  it.each([
    [
      "the viewer stops watching",
      () =>
        tile("Jonas — Live")
          .getByRole("button", { name: "Nicht mehr zuschauen" })
          .click(),
    ],
    ["the call ends", () => useVoice.setState({ ...IDLE_VOICE })],
  ])("closes when %s", async (_, end) => {
    await render(<App />);
    await popOutFrom("Jonas — Live");
    await expect.element(back("Jonas — Live")).toBeVisible();
    await end();
    await expect.poll(() => frames[0]!.isConnected).toBe(false);
  });

  it("closes when the app behind it goes, as on signing out", async () => {
    const screen = await render(<App />);
    await popOutFrom("Jonas — Live");
    await expect.element(back("Jonas — Live")).toBeVisible();
    await screen.unmount();
    expect(frames[0]!.isConnected).toBe(false);
  });

  it("keeps the screen on from the window, as its tab may be hidden", async () => {
    const request = vi.fn(async () => {
      const sentinel = new EventTarget() as WakeLockSentinel;
      sentinel.release = async () => undefined;
      return sentinel;
    });
    requestWindow.mockImplementationOnce(async () => {
      const opened = await requestWindow.getMockImplementation()!();
      Object.defineProperty(opened.navigator, "wakeLock", {
        value: { request },
      });
      return opened;
    });
    await render(<App />);
    await popOutFrom("Jonas — Live");
    await expect.poll(() => request.mock.calls).toEqual([["screen"]]);
  });

  it("leaves full screen, where the picture has nothing left to show", async () => {
    await render(<App />);
    await tile("Jonas — Live")
      .getByRole("button", { name: "Vollbild" })
      .click();
    await expect
      .poll(() => document.fullscreenElement)
      .toBe(tile("Jonas — Live").element());
    await popOutFrom("Jonas — Live");
    await expect.poll(() => document.fullscreenElement).toBeNull();
    await expect.element(back("Jonas — Live")).toBeVisible();
    expect(shown()?.stream).toBe(live);
  });

  it("is not for the own picture", async () => {
    await render(<App />);
    await openMenu("Lena");
    await expect
      .element(page.getByRole("switch", { name: "Technische Angaben" }))
      .toBeVisible();
    expect(entry().query()).toBeNull();
  });

  it("says so when the browser opens none", async () => {
    requestWindow.mockRejectedValueOnce(
      new DOMException("no", "NotAllowedError"),
    );
    await render(<App />);
    await popOutFrom("Jonas — Live");
    await expect
      .poll(() => useToasts.getState().toasts.map((toast) => toast.message))
      .toEqual(["Das Videofenster konnte nicht geöffnet werden."]);
    expect(playsIn("Jonas — Live")).toBe(live);
  });
});

describe("a browser with the video's own window only (GEL-238)", () => {
  let inWindow: HTMLVideoElement | null;
  const supported = (enabled: boolean) => {
    vi.stubGlobal("documentPictureInPicture", undefined);
    vi.spyOn(document, "pictureInPictureEnabled", "get").mockReturnValue(
      enabled,
    );
  };
  beforeEach(() => {
    inWindow = null;
    vi.spyOn(document, "pictureInPictureElement", "get").mockImplementation(
      () => inWindow,
    );
    const enter = (video: HTMLVideoElement) => {
      // As the browsers do: not before the picture is there.
      if (video.readyState < HTMLMediaElement.HAVE_METADATA)
        throw new DOMException("no metadata", "InvalidStateError");
      inWindow = video;
      return {} as PictureInPictureWindow;
    };
    vi.spyOn(
      HTMLVideoElement.prototype,
      "requestPictureInPicture",
    ).mockImplementation(async function (this: HTMLVideoElement) {
      return enter(this);
    });
    vi.spyOn(document, "exitPictureInPicture").mockImplementation(async () => {
      const video = inWindow;
      inWindow = null;
      video?.dispatchEvent(new Event("leavepictureinpicture"));
    });
  });

  /** Opens the menu and waits for the picture the window needs. */
  const popOutOnceReady = async (name: string) => {
    await openMenu(name);
    await expect
      .poll(
        () =>
          document.querySelector<HTMLVideoElement>(".voice-popout-source")
            ?.readyState,
      )
      .toBeGreaterThanOrEqual(HTMLMediaElement.HAVE_METADATA);
    await entry().click();
  };

  it("uses that, with the same way back", async () => {
    supported(true);
    const screen = await render(<App />);
    await popOutOnceReady("Jonas — Live");
    await expect.element(back("Jonas — Live")).toBeVisible();
    expect(inWindow?.srcObject).toBe(live);

    // The window is not the stage's video: other channels keep it.
    await screen.rerender(<App stage={false} />);
    expect(inWindow?.isConnected).toBe(true);
    await screen.rerender(<App />);

    // A second picture takes the window.
    const video = inWindow;
    await popOutFrom("Mira");
    await expect.poll(() => inWindow?.srcObject).toBe(camera);
    expect(inWindow).toBe(video);
    expect(playsIn("Jonas — Live")).toBe(live);

    await back("Mira").click();
    expect(inWindow).toBeNull();
    expect(video!.isConnected).toBe(false);
    expect(playsIn("Mira")).toBe(camera);
  });

  it("follows the browser's own close button", async () => {
    supported(true);
    await render(<App />);
    await popOutOnceReady("Mira");
    await expect.element(back("Mira")).toBeVisible();
    await document.exitPictureInPicture();
    await expect.poll(() => playsIn("Mira")).toBe(camera);
    await expect
      .poll(() => document.querySelector(".voice-popout-source"))
      .toBeNull();
  });

  it("leaves no video behind when the menu closes unused", async () => {
    supported(true);
    await render(<App />);
    await openMenu("Mira");
    await expect
      .poll(() => document.querySelector(".voice-popout-source"))
      .not.toBeNull();
    await openMenu("Mira");
    await expect
      .poll(() => document.querySelector(".voice-popout-source"))
      .toBeNull();
  });

  it("offers nothing where there is neither", async () => {
    supported(false);
    await render(<App />);
    await openMenu("Jonas — Live");
    await expect
      .element(page.getByRole("switch", { name: "Technische Angaben" }))
      .toBeVisible();
    expect(entry().query()).toBeNull();
  });
});
