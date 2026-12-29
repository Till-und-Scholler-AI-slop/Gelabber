import { readFileSync } from "node:fs";
import { afterEach, expect, it, vi } from "vitest";

afterEach(() => vi.unstubAllGlobals());

it("turns the page's scripts to their phone form where phone.css does", async () => {
  const matchMedia = vi.fn(() => ({ matches: true }));
  vi.stubGlobal("matchMedia", matchMedia);
  await import("./landing/client/phone.ts");
  const css = readFileSync(`${import.meta.dirname}/landing/phone.css`, "utf8");
  expect(matchMedia).toHaveBeenCalledExactlyOnceWith(
    /@media (\(max-width: \d+px\)) \{/.exec(css)?.[1],
  );
});
