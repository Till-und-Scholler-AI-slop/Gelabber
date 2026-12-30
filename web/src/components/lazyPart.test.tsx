import { QueryClient } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  FIRST_READS_MAX_MS,
  lazyPart,
  preloadPartsWhenIdle,
} from "./lazyPart.tsx";
import { LazyPartFailedView } from "./LazyPartFailed.tsx";

function Hello({ name }: { name: string }) {
  return <p>Hallo {name}</p>;
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("lazy parts", () => {
  it("shows the fallback until loaded, then the part at once", async () => {
    const load = vi.fn(() => Promise.resolve(Hello));
    const part = lazyPart(load, "Fehlt.");
    expect(load).not.toHaveBeenCalled();
    expect(
      renderToStaticMarkup(
        <part.Component name="Ada" fallback={<span>lädt</span>} />,
      ),
    ).toBe("<span>lädt</span>");
    await part.preload();
    expect(part.loaded()).toBe(true);
    expect(
      renderToStaticMarkup(
        <part.Component name="Ada" fallback={<span>lädt</span>} />,
      ),
    ).toBe("<p>Hallo Ada</p>");
    await part.preload();
    expect(load).toHaveBeenCalledTimes(1);
  });

  // A failed chunk (a deploy replaced it) is asked for again by the next
  // use, as the media SDK's loader does.
  it("asks again after a failed load", async () => {
    const load = vi
      .fn<() => Promise<typeof Hello>>()
      .mockRejectedValueOnce(new TypeError("Failed to fetch module"))
      .mockResolvedValue(Hello);
    const part = lazyPart(load, "Fehlt.");
    await expect(part.preload()).resolves.toBeUndefined();
    expect(part.loaded()).toBe(false);
    expect(
      renderToStaticMarkup(<part.Component name="Ada" fallback="lädt" />),
    ).toBe("lädt");
    await part.preload();
    expect(load).toHaveBeenCalledTimes(2);
    expect(part.loaded()).toBe(true);
  });

  /** The browser's idle callbacks, run when the test says so. */
  function holdIdle() {
    const idle = new Map<number, () => void>();
    let next = 0;
    vi.stubGlobal("window", {
      requestIdleCallback: (run: () => void) => {
        idle.set(++next, run);
        return next;
      },
      cancelIdleCallback: (id: number) => idle.delete(id),
    });
    return () => {
      const runs = [...idle.values()];
      idle.clear();
      for (const run of runs) run();
      return runs.length;
    };
  }
  /** A read of the page whose answer comes when the test sends it. */
  function heldRead(client: QueryClient, queryKey: string[]) {
    let answer: (value: string) => void = () => {};
    const done = client.fetchQuery({
      queryKey,
      queryFn: () => new Promise<string>((resolve) => (answer = resolve)),
    });
    return async () => {
      answer("da");
      await done;
      // The cache tells its listeners in a task of its own.
      await new Promise((resolve) => setTimeout(resolve));
    };
  }

  it("preloads the parts once the first reads are there and the browser is idle", async () => {
    const runIdle = holdIdle();
    const client = new QueryClient();
    const messages = heldRead(client, ["messages"]);
    const load = vi.fn(() => Promise.resolve(Hello));
    const part = lazyPart(load, "Fehlt.");
    const stop = preloadPartsWhenIdle(client);
    expect(runIdle()).toBe(0);
    await messages();
    expect(load).not.toHaveBeenCalled();
    expect(runIdle()).toBe(1);
    await vi.waitFor(() => expect(part.loaded()).toBe(true));
    stop();
  });

  it("waits again for a first read that began before the browser was idle", async () => {
    const runIdle = holdIdle();
    const client = new QueryClient();
    const load = vi.fn(() => Promise.resolve(Hello));
    lazyPart(load, "Fehlt.");
    const stop = preloadPartsWhenIdle(client);
    const messages = heldRead(client, ["messages"]);
    expect(runIdle()).toBe(1);
    expect(load).not.toHaveBeenCalled();
    await messages();
    runIdle();
    expect(load).toHaveBeenCalledOnce();
    stop();
  });

  it("does not wait for data that is read again", () => {
    const runIdle = holdIdle();
    const client = new QueryClient();
    client.setQueryData(["messages"], "schon da");
    void heldRead(client, ["messages"]);
    expect(client.isFetching()).toBe(1);
    const load = vi.fn(() => Promise.resolve(Hello));
    lazyPart(load, "Fehlt.");
    const stop = preloadPartsWhenIdle(client);
    runIdle();
    expect(load).toHaveBeenCalledOnce();
    stop();
  });

  it("preloads the parts although the messages never arrive", () => {
    vi.useFakeTimers();
    const runIdle = holdIdle();
    const client = new QueryClient();
    void heldRead(client, ["messages"]);
    const load = vi.fn(() => Promise.resolve(Hello));
    lazyPart(load, "Fehlt.");
    const stop = preloadPartsWhenIdle(client);
    vi.advanceTimersByTime(FIRST_READS_MAX_MS - 1);
    expect(runIdle()).toBe(0);
    vi.advanceTimersByTime(1);
    runIdle();
    expect(load).toHaveBeenCalledOnce();
    stop();
  });

  it("preloads the emoji picker with the other parts", async () => {
    const runIdle = holdIdle();
    const { EmojiPickerPart } = await import("./emojiPickerPart.ts");
    // Waits for the load the idle preload started, however long the real
    // chunk takes to import, instead of polling against a time limit.
    const preload = vi.spyOn(EmojiPickerPart, "preload");
    const stop = preloadPartsWhenIdle(new QueryClient());
    runIdle();
    expect(preload).toHaveBeenCalledOnce();
    await preload.mock.results[0]?.value;
    expect(EmojiPickerPart.loaded()).toBe(true);
    stop();
  });

  it("falls back to a timer without requestIdleCallback", () => {
    const timers: number[] = [];
    vi.stubGlobal("window", {
      setTimeout: (_run: () => void, ms: number) => timers.push(ms),
      clearTimeout: vi.fn(),
    });
    preloadPartsWhenIdle(new QueryClient())();
    expect(timers).toEqual([2_000]);
  });
});

describe("a part that failed to load", () => {
  it("offers a page reload outside a call", () => {
    const html = renderToStaticMarkup(
      <LazyPartFailedView failure="Fehlt." inCall={false} />,
    );
    expect(html).toContain('role="alert"');
    expect(html).toContain("Fehlt.");
    expect(html).toContain("Seite neu laden");
  });

  it("never offers a reload during a call, which would end it", () => {
    const html = renderToStaticMarkup(
      <LazyPartFailedView failure="Fehlt." inCall />,
    );
    expect(html).toContain("Fehlt.");
    expect(html).not.toContain("Seite neu laden");
    expect(html).toContain("nach dem Anruf neu");
  });
});
