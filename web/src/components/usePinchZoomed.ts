import { useSyncExternalStore } from "react";

function subscribe(onChange: () => void): () => void {
  const view = window.visualViewport;
  view?.addEventListener("resize", onChange);
  return () => view?.removeEventListener("resize", onChange);
}

const zoomed = () => (window.visualViewport?.scale ?? 1) > 1.01;

/** Whether two fingers enlarged the page: a finger then moves it sideways. */
export function usePinchZoomed(): boolean {
  return useSyncExternalStore(subscribe, zoomed, () => false);
}
