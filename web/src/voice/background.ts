// The camera's background effects (GEL-184). The camera's pictures go through
// a worker of this page (backgroundWorker.ts), and only what it hands back
// leaves here: no stream exists before the first finished picture, and an
// effect that fails or is too slow ends the track instead of letting the room
// through.
import { create } from "zustand";

import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import type {
  BackgroundEffect,
  FromWorker,
  ToWorker,
} from "./backgroundMessages.ts";
import { fetchVerified, onceWithRetry } from "./pinnedAssets.ts";

export const SEGMENTATION_HASH =
  "d31f4d65950dd1c95b199386400c7fe7a2fced4b957a293aed47a6264fa6120c";

/** Above this mean time per picture a device is too slow for the effect. The
 * worker reports it every five seconds. */
export const MAX_PICTURE_MS = 40;
/** A camera that delivers nothing, or a worker that never answers. */
const START_MS = 20_000;

export type BackgroundProblem = "slow" | "failed";

export class BackgroundError extends Error {
  constructor(readonly reason: BackgroundProblem) {
    super(
      translate(
        texts,
        reason === "slow" ? "video.backgroundSlow" : "video.backgroundFailed",
      ),
    );
  }
}

/** The effect that last ended here and why, for the settings. It stands until
 * that effect has kept up for a while. */
export const useBackgroundProblem = create<{
  effect: BackgroundEffect | null;
  reason: BackgroundProblem;
}>(() => ({ effect: null, reason: "failed" }));

/** One capture whose pictures are replaced. */
type Replaced = {
  effect: BackgroundEffect;
  camera: MediaStream;
  release: () => void;
  failure: BackgroundError | null;
};
const replaced = new WeakMap<MediaStream, Replaced>();

/** The camera's own stream behind `stream`, for its constraints. */
export function cameraBehind(stream: MediaStream): MediaStream {
  return replaced.get(stream)?.camera ?? stream;
}
export function backgroundOf(stream: MediaStream): BackgroundEffect | "off" {
  return replaced.get(stream)?.effect ?? "off";
}
/** Why the effect ended this stream, if it did. */
export function backgroundFailure(stream: MediaStream): BackgroundError | null {
  return replaced.get(stream)?.failure ?? null;
}
/** Stops what feeds `stream`: the camera and the worker. */
export function releaseBackground(stream: MediaStream): void {
  replaced.get(stream)?.release();
}

// Chromium's breakout boxes, which TypeScript's DOM library does not know.
type Breakout = {
  MediaStreamTrackProcessor?: new (options: { track: MediaStreamTrack }) => {
    readable: ReadableStream<VideoFrame>;
  };
  MediaStreamTrackGenerator?: new (options: {
    kind: "video";
  }) => MediaStreamTrack & { writable: WritableStream<VideoFrame> };
};
const breakout = () => globalThis as unknown as Breakout;
const hasStreams = () =>
  breakout().MediaStreamTrackProcessor !== undefined &&
  breakout().MediaStreamTrackGenerator !== undefined;

let supported: boolean | null = null;
/** Whether this browser can run an effect at all. */
export function backgroundSupported(): boolean {
  supported ??=
    typeof Worker !== "undefined" &&
    typeof WebAssembly !== "undefined" &&
    typeof OffscreenCanvas !== "undefined" &&
    (hasStreams() ||
      (typeof createImageBitmap !== "undefined" &&
        typeof HTMLCanvasElement !== "undefined" &&
        "captureStream" in HTMLCanvasElement.prototype)) &&
    new OffscreenCanvas(1, 1).getContext("webgl2") !== null;
  return supported;
}

const segmentation = onceWithRetry(async () =>
  WebAssembly.compile(
    await fetchVerified("video/segmentation.wasm", SEGMENTATION_HASH),
  ),
);

/** The part of a worker this module uses. */
export type BackgroundWorker = Pick<
  Worker,
  "postMessage" | "terminate" | "onmessage" | "onerror"
>;
const startWorker = (): BackgroundWorker =>
  new Worker(new URL("./backgroundWorker.ts", import.meta.url), {
    type: "module",
  });
let newWorker = startWorker;
export function setBackgroundWorkerForTests(
  next?: () => BackgroundWorker,
): void {
  newWorker = next ?? startWorker;
  segmentation.reset();
  supported = next ? true : null;
  useBackgroundProblem.setState({ effect: null });
}

/** The finished pictures as a track, and how the worker gets the camera's. */
type Path = {
  track: MediaStreamTrack;
  streams?: Extract<ToWorker, { type: "start" }>["streams"];
  /** Without `streams`: the camera's picture now. */
  next?: () => Promise<ImageBitmap | null>;
  show?: (picture: ImageBitmap) => void;
  close: () => void;
};

function streamsPath(camera: MediaStreamTrack): Path {
  const { MediaStreamTrackProcessor, MediaStreamTrackGenerator } = breakout();
  const { readable } = new MediaStreamTrackProcessor!({ track: camera });
  const track = new MediaStreamTrackGenerator!({ kind: "video" });
  return {
    track,
    streams: { readable, writable: track.writable },
    close: () => {},
  };
}

/** Safari and Firefox: a hidden video element and a canvas. */
async function canvasPath(camera: MediaStream): Promise<Path> {
  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.srcObject = camera;
  const canvas = document.createElement("canvas");
  const context = canvas.getContext("2d", { alpha: false });
  const track = canvas.captureStream().getVideoTracks()[0];
  if (!context || !track) throw new Error("no canvas stream");
  await video.play();
  return {
    track,
    next: async () =>
      video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA
        ? createImageBitmap(video)
        : null,
    show: (picture) => {
      if (canvas.width !== picture.width || canvas.height !== picture.height) {
        canvas.width = picture.width;
        canvas.height = picture.height;
      }
      context.drawImage(picture, 0, 0);
      picture.close();
    },
    close: () => {
      video.srcObject = null;
    },
  };
}

/**
 * The camera's pictures with their background replaced, once the first one is
 * finished. `camera` belongs to the result from here on, and is released when
 * this throws: a `BackgroundError`, or a `NotReadableError` when the camera
 * itself ended.
 */
export async function replaceBackground(
  camera: MediaStream,
  effect: BackgroundEffect,
): Promise<MediaStream> {
  const source = camera.getVideoTracks()[0];
  const stopCamera = () => camera.getTracks().forEach((track) => track.stop());
  let path: Path | null = null;
  let worker: BackgroundWorker | null = null;
  const release = () => {
    worker?.terminate();
    worker = null;
    path?.track.stop();
    path?.close();
    stopCamera();
  };
  const problem = (reason: BackgroundProblem): BackgroundError => {
    useBackgroundProblem.setState({ effect, reason });
    return new BackgroundError(reason);
  };

  const cameraEnded = () =>
    new DOMException("the camera ended", "NotReadableError");

  try {
    if (!source) throw new Error("no camera track");
    if (!backgroundSupported()) throw new Error("unsupported browser");
    // Each attempt is someone's own: a download that failed is tried again.
    segmentation.clearFailure();
    const module = await segmentation.get();
    // The first download takes a while, and nothing listened meanwhile.
    if (source.readyState === "ended") throw cameraEnded();
    path = hasStreams() ? streamsPath(source) : await canvasPath(camera);
    const { track, streams, next, show } = path;
    const stream = new MediaStream([track]);
    const entry: Replaced = {
      effect,
      camera,
      release,
      failure: null,
    };
    const running = (worker = newWorker());
    const tell = (message: ToWorker, transfer: Transferable[] = []) =>
      running.postMessage(message, transfer);

    await new Promise<void>((resolve, reject) => {
      const end = (error: Error) => {
        clearTimeout(timeout);
        source.removeEventListener("ended", unplugged);
        if (error instanceof BackgroundError) entry.failure = error;
        const live = track.readyState === "live";
        release();
        reject(error);
        // A track stopped from here is silent about it, and whoever shows or
        // sends this stream has to let go of it.
        if (live) track.dispatchEvent(new Event("ended"));
      };
      const unplugged = () => end(cameraEnded());
      const timeout = setTimeout(() => end(problem("failed")), START_MS);
      source.addEventListener("ended", unplugged);
      if (source.readyState === "ended") return unplugged();
      running.onerror = () => end(problem("failed"));
      running.onmessage = ({ data }: MessageEvent<FromWorker>) => {
        if (worker !== running) return;
        switch (data.type) {
          case "running":
            clearTimeout(timeout);
            resolve();
            break;
          case "next":
            void next!()
              .catch(() => null)
              .then((picture) =>
                tell({ type: "picture", picture }, picture ? [picture] : []),
              );
            break;
          case "picture":
            show!(data.picture);
            break;
          case "pace":
            if (data.ms > MAX_PICTURE_MS) end(problem("slow"));
            else if (useBackgroundProblem.getState().effect === effect)
              useBackgroundProblem.setState({ effect: null });
            break;
          case "failed":
            console.warn(`background effect: ${data.detail}`);
            end(problem("failed"));
        }
      };
      tell(
        { type: "start", module, effect, streams },
        streams ? [streams.readable, streams.writable] : [],
      );
    });
    replaced.set(stream, entry);
    return stream;
  } catch (error) {
    release();
    if (error instanceof BackgroundError || error instanceof DOMException)
      throw error;
    console.warn("background effect:", error);
    throw problem("failed");
  }
}
