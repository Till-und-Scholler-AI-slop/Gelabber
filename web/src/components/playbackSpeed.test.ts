import { beforeEach, expect, it, vi } from "vitest";

const saved = new Map<string, string>();
beforeEach(() => {
  saved.clear();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => void saved.set(key, value),
  });
});

/** The store as a page that just loaded has it. */
async function afterReload() {
  vi.resetModules();
  return import("./playbackSpeed.ts");
}

it("starts at normal speed and remembers the chosen one", async () => {
  const first = await afterReload();
  expect(first.usePlaybackSpeed.getState()).toBe(1);
  first.setPlaybackSpeed(1.25);
  expect(first.usePlaybackSpeed.getState()).toBe(1.25);
  const second = await afterReload();
  expect(second.usePlaybackSpeed.getState()).toBe(1.25);
});

it("ignores a stored speed that is no choice", async () => {
  const { setPlaybackSpeed } = await afterReload();
  setPlaybackSpeed(2);
  const key = [...saved.keys()][0]!;
  for (const value of ["16", "0", "-1", "schnell", ""]) {
    saved.set(key, value);
    const { usePlaybackSpeed } = await afterReload();
    expect(usePlaybackSpeed.getState(), value).toBe(1);
  }
});
