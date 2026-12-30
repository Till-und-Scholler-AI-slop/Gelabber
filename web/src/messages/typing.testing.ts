import { vi } from "vitest";
import { userEvent } from "vitest/browser";

/** Types `first` before the page draws a frame, as when someone types fast
 * or the browser is busy, and `then` after it. */
export async function typeAcrossFrame(first: string, then: string) {
  const held: FrameRequestCallback[] = [];
  const frame = vi
    .spyOn(window, "requestAnimationFrame")
    .mockImplementation((callback) => held.push(callback));
  try {
    await userEvent.keyboard(first);
  } finally {
    frame.mockRestore();
  }
  for (const callback of held) callback(performance.now());
  await userEvent.keyboard(then);
}
