// The still picture of the own screen that a Live shows to members who have
// not joined (GEL-222), within what the server takes.

import { pictureOf } from "./streamPicture.ts";

/** The server's limits (`servers/live_preview.rs`). */
const MAX_EDGE = 640;
const MAX_BYTES = 100 * 1024;

const QUALITIES = [0.8, 0.6, 0.4];

function scaled(
  source: CanvasImageSource,
  width: number,
  height: number,
  scale: number,
): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  const context = canvas.getContext("2d", { alpha: false });
  if (!context) throw new Error("no canvas");
  context.imageSmoothingQuality = "high";
  context.drawImage(source, 0, 0, canvas.width, canvas.height);
  return canvas;
}

const encoded = (canvas: HTMLCanvasElement, quality: number) =>
  new Promise<Blob | null>((resolve) =>
    canvas.toBlob(resolve, "image/jpeg", quality),
  );

/** What `stream` shows now, as a JPEG the server takes. */
export async function livePreviewImage(stream: MediaStream): Promise<Blob> {
  let canvas = await pictureOf(stream, (video) => {
    const { videoWidth: width, videoHeight: height } = video;
    if (width === 0 || height === 0) throw new Error("no picture");
    return scaled(
      video,
      width,
      height,
      Math.min(1, MAX_EDGE / width, MAX_EDGE / height),
    );
  });
  for (;;) {
    for (const quality of QUALITIES) {
      const image = await encoded(canvas, quality);
      if (!image) throw new Error("no JPEG");
      if (image.size <= MAX_BYTES) return image;
    }
    canvas = scaled(canvas, canvas.width, canvas.height, 0.75);
  }
}
