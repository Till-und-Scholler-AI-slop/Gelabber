import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import { StreamVideo } from "./CommunityOverview.tsx";

class Sentinel extends EventTarget {
  release = vi.fn(async () => {
    this.dispatchEvent(new Event("release"));
  });
}

const sentinels: Sentinel[] = [];
const request = vi.fn(async (type: string) => {
  void type;
  const sentinel = new Sentinel();
  sentinels.push(sentinel);
  return sentinel;
});

// GEL-152: a Live watched in the call plays on its card of the overview too.
describe("screen wake lock of a Live's card", () => {
  beforeEach(() => {
    // The page's own lock, whatever this Chromium grants a headless page.
    Object.defineProperty(navigator, "wakeLock", {
      configurable: true,
      value: { request },
    });
  });
  afterEach(() => {
    delete (navigator as { wakeLock?: unknown }).wakeLock;
    request.mockClear();
    sentinels.length = 0;
  });

  it("keeps the screen on while someone else's Live plays, not for the own screen", async () => {
    const stream = new MediaStream();
    const screen = await render(<StreamVideo stream={stream} own={false} />);
    await expect.poll(() => request.mock.calls).toEqual([["screen"]]);
    expect(sentinels[0]?.release).not.toHaveBeenCalled();

    await screen.rerender(<StreamVideo stream={stream} own />);
    await expect.poll(() => sentinels[0]?.release.mock.calls.length).toBe(1);
    expect(request).toHaveBeenCalledOnce();
  });

  it("lets go when the card's picture goes", async () => {
    const screen = await render(
      <StreamVideo stream={new MediaStream()} own={false} />,
    );
    await expect.poll(() => request.mock.calls.length).toBe(1);
    await screen.unmount();
    await expect.poll(() => sentinels[0]?.release.mock.calls.length).toBe(1);
  });
});
