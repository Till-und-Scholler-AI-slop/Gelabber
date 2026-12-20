// One picture out of a running capture: to know that it shows something
// (liveSource.ts), or to keep it as a still (livePreviewImage.ts).

/** A source that shows nothing for this long is given up: a minimised window
 * may never deliver a picture. */
const FIRST_PICTURE_MS = 5_000;

/** What `take` makes of the next picture `stream` delivers. */
export function pictureOf<T>(
  stream: MediaStream,
  take: (video: HTMLVideoElement) => T,
): Promise<T> {
  const track = stream.getVideoTracks()[0];
  if (!track) return Promise.reject(new Error("no picture"));
  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  return new Promise<T>((resolve, reject) => {
    const failed = () => settle(() => reject(new Error("no picture")));
    const shown = () =>
      settle(() => {
        try {
          resolve(take(video));
        } catch (error) {
          reject(error as Error);
        }
      });
    const timer = setTimeout(failed, FIRST_PICTURE_MS);
    const settle = (done: () => void) => {
      clearTimeout(timer);
      track.removeEventListener("ended", failed);
      video.removeEventListener("loadeddata", shown);
      done();
      video.srcObject = null;
    };
    track.addEventListener("ended", failed);
    video.addEventListener("loadeddata", shown);
    video.srcObject = new MediaStream([track]);
    void video.play().catch(() => {});
  });
}
