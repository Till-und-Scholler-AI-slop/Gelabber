// GEL-1035: a camera that is shown small arrives in half its size, for a
// quarter of the data. It gets smaller late and larger at once.

/** Small this long: a look at another channel or a resize changes nothing. */
export const SMALL_AFTER_MS = 10_000;
/** A 360p layer looks like the 720p one in up to 270 device pixels (SSIM
 * 0.993 against 0.997), not in more. */
const HALF_SHOWS = 0.75;

/** The height a video's picture has, and the one in device pixels at which it
 * is shown. */
type View = () => { height: number; shown: number };
type Follower = { views: Set<View>; look: () => void };
const cameras = new WeakMap<MediaStreamTrack, Follower>();
const camera = (track: MediaStreamTrack): Follower => {
  let known = cameras.get(track);
  if (!known) cameras.set(track, (known = { views: new Set(), look() {} }));
  return known;
};

/** A video on the page shows this camera; returns what ends that. */
export function showCamera(
  video: HTMLVideoElement,
  track: MediaStreamTrack,
): () => void {
  const { views } = camera(track);
  const page = video.ownerDocument.defaultView ?? window;
  const view = () => {
    const { videoWidth, videoHeight, clientWidth, clientHeight } = video;
    // Without a picture nothing is known, and a window or a full screen of its
    // own has whatever size.
    if (
      videoHeight === 0 ||
      video.ownerDocument.pictureInPictureElement === video ||
      (video as { webkitDisplayingFullscreen?: boolean })
        .webkitDisplayingFullscreen
    )
      return { height: videoHeight, shown: Infinity };
    return {
      height: videoHeight,
      shown:
        Math.max((clientWidth * videoHeight) / videoWidth, clientHeight) *
        page.devicePixelRatio,
    };
  };
  const look = () => camera(track).look();
  // The window's own observer: that of a hidden page would sleep.
  const observer = new page.ResizeObserver(look);
  try {
    // Reports a move to a denser screen as well.
    observer.observe(video, { box: "device-pixel-content-box" });
  } catch {
    observer.observe(video);
  }
  const events = [
    "resize",
    "enterpictureinpicture",
    "leavepictureinpicture",
    // An iPhone's own player.
    "webkitbeginfullscreen",
    "webkitendfullscreen",
  ];
  for (const event of events) video.addEventListener(event, look);
  views.add(view);
  look();
  return () => {
    observer.disconnect();
    for (const event of events) video.removeEventListener(event, look);
    views.delete(view);
    look();
  };
}

/** Tells `change` when half the size of this camera is enough for all that
 * shows it, and when it is not any more. Returns what ends that. */
export function followCameraSize(
  track: MediaStreamTrack,
  change: (half: boolean) => void,
): () => void {
  const follower = camera(track);
  let half = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** The full picture's height, as far as it was seen. */
  let full = 0;
  const enough = () => {
    const views = [...follower.views].map((view) => view());
    const height = Math.max(0, ...views.map((view) => view.height));
    const shown = Math.max(0, ...views.map((view) => view.shown));
    full = Math.max(full, height);
    if (shown === 0) return true;
    // The sender's half got smaller (a slow computer, a turned phone).
    if (half && height > 0 && height * HALF_SHOWS < shown) full = height * 2;
    return shown <= (full / 2) * HALF_SHOWS;
  };
  follower.look = () => {
    if (enough()) {
      if (half) return;
      timer ??= setTimeout(() => {
        half = true;
        change(true);
      }, SMALL_AFTER_MS);
      return;
    }
    clearTimeout(timer);
    timer = undefined;
    if (!half) return;
    half = false;
    change(false);
  };
  follower.look();
  return () => {
    clearTimeout(timer);
    follower.look = () => {};
  };
}
