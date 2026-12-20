// The background worker (GEL-184): takes the camera's pictures, replaces
// their background and hands them on. Nothing leaves it unchanged; when it
// cannot do its work it says so and stops.
import type { FromWorker, ToWorker } from "./backgroundMessages.ts";
import { BackgroundRenderer } from "./backgroundRenderer.ts";

/** How long the mean time per picture is taken over. */
const PACE_WINDOW_MS = 5_000;
/** Between two pictures the page hands over: 30 a second at most. */
const PICTURE_MS = 1000 / 30;

// The project's types are those of a page, where `self` is a window.
const page = self as unknown as {
  postMessage: (message: FromWorker, transfer?: Transferable[]) => void;
  onmessage: ((event: MessageEvent<ToWorker>) => void) | null;
};

let running = false;
const pace = { start: 0, busy: 0, pictures: 0 };

/** Runs `work` for one picture and reports how long pictures take. */
function timed(work: () => void): void {
  const start = performance.now();
  work();
  const end = performance.now();
  if (pace.pictures === 0) pace.start = start;
  pace.busy += end - start;
  pace.pictures += 1;
  if (end - pace.start < PACE_WINDOW_MS) return;
  page.postMessage({ type: "pace", ms: pace.busy / pace.pictures });
  pace.busy = pace.pictures = 0;
}

function delivered(): void {
  if (running) return;
  running = true;
  page.postMessage({ type: "running" });
}

function fail(error: unknown): void {
  const detail = error instanceof Error ? error.message : String(error);
  page.postMessage({ type: "failed", detail });
}

async function runStreams(
  renderer: BackgroundRenderer,
  readable: ReadableStream<VideoFrame>,
  writable: WritableStream<VideoFrame>,
): Promise<void> {
  const reader = readable.getReader();
  const writer = writable.getWriter();
  for (;;) {
    const { done, value: frame } = await reader.read();
    if (done) return;
    const { timestamp } = frame;
    try {
      timed(() =>
        renderer.draw(frame, frame.displayWidth, frame.displayHeight),
      );
    } finally {
      frame.close();
    }
    const finished = new VideoFrame(renderer.canvas, { timestamp });
    try {
      await writer.write(finished);
    } catch {
      // The page stopped the track this goes to.
      finished.close();
      return;
    }
    delivered();
  }
}

function runPictures(renderer: BackgroundRenderer): void {
  let asked = 0;
  const ask = () => {
    asked = performance.now();
    page.postMessage({ type: "next" });
  };
  page.onmessage = ({ data }) => {
    if (data.type !== "picture") return;
    const { picture } = data;
    if (picture)
      try {
        timed(() => renderer.draw(picture, picture.width, picture.height));
        const finished = renderer.canvas.transferToImageBitmap();
        page.postMessage({ type: "picture", picture: finished }, [finished]);
        delivered();
      } catch (error) {
        fail(error);
        return;
      } finally {
        picture.close();
      }
    // This timer also runs at full pace behind a hidden tab.
    setTimeout(ask, Math.max(0, PICTURE_MS - (performance.now() - asked)));
  };
  ask();
}

page.onmessage = ({ data }) => {
  if (data.type !== "start") return;
  const { module, effect, streams } = data;
  try {
    const renderer = new BackgroundRenderer(module, effect);
    if (streams)
      runStreams(renderer, streams.readable, streams.writable).catch(fail);
    else runPictures(renderer);
  } catch (error) {
    fail(error);
  }
};
