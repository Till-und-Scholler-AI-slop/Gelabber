import { afterEach, beforeEach, vi } from "vitest";

class Sentinel extends EventTarget {
  release = vi.fn(async () => {
    this.dispatchEvent(new Event("release"));
  });
}

/** Gives the tests of a describe the page's own lock, whatever this
 * Chromium grants a headless page: each request, and the locks held. */
export function stubWakeLock() {
  const sentinels: Sentinel[] = [];
  const request = vi.fn(async (type: string) => {
    void type;
    const sentinel = new Sentinel();
    sentinels.push(sentinel);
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
    sentinels.length = 0;
  });
  return { request, sentinels };
}
