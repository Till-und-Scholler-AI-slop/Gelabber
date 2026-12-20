// What the page and the background worker (GEL-184) say to each other.

/** The built-in backgrounds, in the order of `Backdrop::ALL`
 * (desktop/background/src/backdrop.rs). */
export const BACKDROPS = ["dusk", "sea", "forest", "sand"] as const;
export type BackgroundEffect = "blur" | (typeof BACKDROPS)[number];

export type ToWorker =
  | {
      type: "start";
      /** segmentation.wasm */
      module: WebAssembly.Module;
      effect: BackgroundEffect;
      /** The camera's pictures and where the finished ones go. Without
       * them the page hands over one picture for each "next". */
      streams?: {
        readable: ReadableStream<VideoFrame>;
        writable: WritableStream<VideoFrame>;
      };
    }
  /** The answer to "next"; null while the camera has no picture yet. */
  | { type: "picture"; picture: ImageBitmap | null };

export type FromWorker =
  /** The first finished picture is out. */
  | { type: "running" }
  | { type: "next" }
  | { type: "picture"; picture: ImageBitmap }
  /** Mean time per picture over the last `PACE_WINDOW_MS`. */
  | { type: "pace"; ms: number }
  | { type: "failed"; detail: string };
