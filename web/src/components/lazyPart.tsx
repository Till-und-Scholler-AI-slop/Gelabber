// Parts of the app that load after the first screen. Each is its own chunk:
// it starts loading when it is first shown, or in the background once the
// first screen has its data.
//
// No automatic page reload on a failed load. After a deploy this tab may ask
// for a chunk the server no longer has, and a reload would end a running
// call. The part says so and offers a reload only while no call runs. A
// failed load is not kept: the part's next use asks again. The idle preload
// is what keeps this rare.

import type { QueryClient } from "@tanstack/react-query";
import { useEffect, useState, type ComponentType, type ReactNode } from "react";

import { LazyPartFailed } from "./LazyPartFailed.tsx";

export type LazyPart<P extends object> = {
  /** Shows the part, or `fallback` until its chunk is there. */
  Component: ComponentType<P & LazyPartFrame>;
  /** Starts loading the chunk; settles once it is there or has failed. */
  preload: () => Promise<void>;
  /** Tests: whether the chunk is loaded. */
  loaded: () => boolean;
};

type LazyPartFrame = {
  fallback?: ReactNode;
  /** Puts the failure note where the part would be, so what the part
   * would have drawn around it (a header) stays on screen. */
  failedFrame?: (failure: ReactNode) => ReactNode;
};

const parts: LazyPart<never>[] = [];

/**
 * `failure` is the sentence shown when the chunk cannot be loaded; a
 * function gives it in the language shown at that moment.
 */
export function lazyPart<P extends object>(
  load: () => Promise<ComponentType<P>>,
  failure: string | (() => string),
): LazyPart<P> {
  let ready: ComponentType<P> | null = null;
  let pending: Promise<ComponentType<P>> | null = null;
  const start = () =>
    (pending ??= load().then(
      (component) => (ready = component),
      (error: unknown) => {
        pending = null;
        throw error;
      },
    ));

  function Component({
    fallback = null,
    failedFrame = (failure) => failure,
    ...props
  }: P & LazyPartFrame) {
    const [state, setState] = useState<{
      ready: ComponentType<P> | null;
      failed: boolean;
    }>(() => ({ ready, failed: false }));
    useEffect(() => {
      if (state.ready || state.failed) return;
      let alive = true;
      start().then(
        (component) => {
          if (alive) setState({ ready: component, failed: false });
        },
        () => {
          if (alive) setState({ ready: null, failed: true });
        },
      );
      return () => {
        alive = false;
      };
    }, [state.ready, state.failed]);
    if (state.ready) {
      const Ready = state.ready;
      return <Ready {...(props as P)} />;
    }
    if (state.failed)
      return failedFrame(
        <LazyPartFailed
          failure={typeof failure === "function" ? failure() : failure}
        />,
      );
    return fallback;
  }
  Component.displayName = "LazyPart";

  const part: LazyPart<P> = {
    Component,
    preload: () =>
      start().then(
        () => undefined,
        () => undefined,
      ),
    loaded: () => ready !== null,
  };
  parts.push(part as unknown as LazyPart<never>);
  return part;
}

/** A start whose first reads never end loads the parts after this long. */
export const FIRST_READS_MAX_MS = 20_000;

function whenIdle(run: () => void): () => void {
  if (typeof window.requestIdleCallback === "function") {
    const id = window.requestIdleCallback(run, { timeout: 5_000 });
    return () => window.cancelIdleCallback(id);
  }
  const id = window.setTimeout(run, 2_000);
  return () => window.clearTimeout(id);
}

/** Loads every part that is not loaded yet, so a later deploy cannot take a
 * chunk away from this tab. Not before what the page reads for the first
 * time is there, the messages above all: on a slow network the chunks would
 * take their bandwidth. */
export function preloadPartsWhenIdle(client: QueryClient): () => void {
  let waited = false;
  let cancelIdle: (() => void) | null = null;
  const reading = () =>
    !waited &&
    client.isFetching({
      predicate: (query) => query.state.data === undefined,
    }) > 0;
  const next = () => {
    if (!cancelIdle && !reading()) cancelIdle = whenIdle(run);
  };
  const run = () => {
    cancelIdle = null;
    // A read that began meanwhile, or that a reconnect started again.
    if (reading()) return;
    stop();
    for (const part of parts) if (!part.loaded()) void part.preload();
  };
  const unsubscribe = client.getQueryCache().subscribe(next);
  const limit = setTimeout(() => {
    waited = true;
    next();
  }, FIRST_READS_MAX_MS);
  const stop = () => {
    unsubscribe();
    clearTimeout(limit);
    cancelIdle?.();
  };
  next();
  return stop;
}
