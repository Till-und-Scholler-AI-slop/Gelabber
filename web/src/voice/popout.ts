// "Eigenes Fenster" (GEL-238): someone else's Live or camera in a window of
// the browser that stays over other tabs and programs. Where the browser can
// put a page into such a window (document picture-in-picture), PopoutHost.tsx
// draws the picture, the name and "Zurückholen" there; elsewhere the window
// is the video's own (picture-in-picture), with the browser's buttons.
//
// A browser has one such window, so one picture is out at a time. The window
// plays the call's `MediaStream`: watching it goes on as it was, and its
// sound stays in the tab.

import { create } from "zustand";

import { showCamera } from "./cameraSizes.ts";
import { useUserVolumes, userVolumeOf } from "./userVolume.ts";
import { useVoice, type VoiceState } from "./voiceStore.ts";
import { keepScreenAwake } from "./wakeLock.ts";

/** A camera or a Live of someone else in the call. */
export type CallPicture = { userId: string; kind: "v" | "s" };

type Popout = CallPicture & {
  /** The call it is from: joining another one ends it. */
  channelId: string;
  surface: Surface;
};

type Surface = {
  /** The window's page, which PopoutHost draws; null where the window is the
   * video's own. */
  page: Window | null;
  /** Plays `stream` in a window that is the video's own. */
  show: (stream: MediaStream | null) => void;
  close: () => void;
};

export const usePopout = create<{ open: Popout | null }>(() => ({
  open: null,
}));

const SIZE = { width: 640, height: 360 };

type PageWindows = {
  requestWindow: (size: typeof SIZE) => Promise<Window>;
};

function pageWindows(): PageWindows | undefined {
  return (window as { documentPictureInPicture?: PageWindows })
    .documentPictureInPicture;
}

/** Whether this browser has a window for a picture. */
export function canPopOut(): boolean {
  return pageWindows() !== undefined || document.pictureInPictureEnabled;
}

export function isPoppedOut(
  open: Popout | null,
  picture: CallPicture | undefined,
): boolean {
  return (
    open !== null &&
    open.userId === picture?.userId &&
    open.kind === picture.kind
  );
}

export function usePoppedOut(picture: CallPicture | undefined): boolean {
  return usePopout((state) => isPoppedOut(state.open, picture));
}

/**
 * Whether the picture in the window is gone for good: the call or the watch
 * ended, or the camera went off or is hidden here. A call that reconnects
 * has no streams and forgets who sends what for a moment; that is no end.
 */
export function popoutOver(
  open: Pick<Popout, "userId" | "kind" | "channelId">,
  voice: Pick<
    VoiceState,
    | "status"
    | "connection"
    | "channelId"
    | "sourceSubscriptions"
    | "participants"
    | "remote"
  >,
  cameraHidden: boolean,
): boolean {
  if (voice.status !== "joined" || voice.channelId !== open.channelId)
    return true;
  if (open.kind === "s")
    return voice.sourceSubscriptions[open.userId]?.s !== true;
  return (
    cameraHidden ||
    (voice.connection === "connected" &&
      !voice.participants[open.userId]?.pubs.includes("v") &&
      !voice.remote[open.userId]?.v)
  );
}

/** Whether the picture in the window is gone, as the host reads it. */
export function usePopoutOver(): boolean {
  const open = usePopout((state) => state.open);
  const cameraHidden = useUserVolumes(
    (state) => userVolumeOf(open?.userId, state.users).cameraHidden === true,
  );
  return useVoice(
    (voice) => open !== null && popoutOver(open, voice, cameraHidden),
  );
}

function streamOf({ userId, kind }: CallPicture): MediaStream | null {
  return useVoice.getState().remote[userId]?.[kind] ?? null;
}

/** The browser closed the window, or `popIn` did. */
function closed(surface: Surface): void {
  if (usePopout.getState().open?.surface === surface)
    usePopout.setState({ open: null });
}

/**
 * Moves `picture` into the window; one that is there goes back to the stage.
 * Call it in the press itself: the browser opens the window only then.
 * Rejects when it does not.
 */
export async function popOut(picture: CallPicture): Promise<void> {
  const { channelId } = useVoice.getState();
  if (!channelId) return;
  const { open } = usePopout.getState();
  if (open) {
    usePopout.setState({ open: { ...open, ...picture } });
    return;
  }
  const pages = pageWindows();
  const surface = pages
    ? await pageSurface(pages)
    : await videoSurface(picture);
  // A second press may have opened one while the browser was at it.
  popIn();
  usePopout.setState({ open: { ...picture, channelId, surface } });
}

/** "Zurückholen": the window closes, and the stage has the picture again. */
export function popIn(): void {
  const { open } = usePopout.getState();
  if (!open) return;
  usePopout.setState({ open: null });
  open.surface.close();
}

async function pageSurface(pages: PageWindows): Promise<Surface> {
  const page = await pages.requestWindow(SIZE);
  // The app's look: its theme on the root element and its stylesheets.
  const root = page.document.documentElement;
  for (const { name, value } of document.documentElement.attributes)
    root.setAttribute(name, value);
  for (const sheet of document.querySelectorAll<
    HTMLLinkElement | HTMLStyleElement
  >('link[rel="stylesheet"], style')) {
    const copy = page.document.importNode(sheet, true);
    // The window's own address is about:blank.
    if ("href" in sheet) copy.setAttribute("href", sheet.href);
    page.document.head.append(copy);
  }
  const surface: Surface = {
    page,
    show: () => {},
    close: () => page.close(),
  };
  page.addEventListener("pagehide", () => closed(surface));
  return surface;
}

/** The video for the next window that is a video's own. */
let spare: HTMLVideoElement | null = null;

/**
 * Such a window takes only a video that has its picture already, and Safari
 * opens it only in the press itself: the video starts when the menu with the
 * entry opens. Returns what discards it again.
 */
export function preparePopout(picture: CallPicture): () => void {
  if (pageWindows() || usePopout.getState().open) return () => {};
  const video = hiddenVideo(streamOf(picture));
  spare = video;
  return () => {
    if (spare !== video) return;
    spare = null;
    discard(video);
  };
}

/** A video outside the stage, which goes with the page the app shows. */
function hiddenVideo(stream: MediaStream | null): HTMLVideoElement {
  const video = document.createElement("video");
  video.className = "voice-popout-source";
  video.ariaHidden = "true";
  video.muted = true;
  video.playsInline = true;
  document.body.append(video);
  play(video, stream);
  return video;
}

/** What ends that a video here shows its camera. */
const shown = new WeakMap<HTMLVideoElement, () => void>();
function endShown(video: HTMLVideoElement): void {
  shown.get(video)?.();
  shown.delete(video);
}

export function play(
  video: HTMLVideoElement,
  stream: MediaStream | null,
): void {
  if (video.srcObject === stream) return;
  video.srcObject = stream;
  endShown(video);
  const track = stream?.getVideoTracks()[0];
  if (track) shown.set(video, showCamera(video, track));
  // Interrupted by the next stream or the window closing.
  if (stream) void video.play().catch(() => {});
}

function discard(video: HTMLVideoElement): void {
  endShown(video);
  video.srcObject = null;
  video.remove();
}

async function videoSurface(picture: CallPicture): Promise<Surface> {
  const video = spare ?? hiddenVideo(streamOf(picture));
  spare = null;
  try {
    await video.requestPictureInPicture();
  } catch (error) {
    discard(video);
    throw error;
  }
  const letSleep = keepScreenAwake(window, "picture");
  const surface: Surface = {
    page: null,
    show: (stream) => play(video, stream),
    close: () => {
      letSleep();
      if (document.pictureInPictureElement === video)
        void document.exitPictureInPicture().catch(() => {});
      discard(video);
    },
  };
  video.addEventListener(
    "leavepictureinpicture",
    () => {
      closed(surface);
      letSleep();
      discard(video);
    },
    { once: true },
  );
  return surface;
}
