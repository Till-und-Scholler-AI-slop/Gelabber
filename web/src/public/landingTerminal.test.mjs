// The terminal on the landing page runs the README's quick start.
/* global URL */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { SELF_HOST_COMMANDS } from "./text.ts";

const readme = readFileSync(new URL("../../../README.md", import.meta.url));

describe("the landing terminal", () => {
  it("runs the commands of the README's quick start", () => {
    const blocks = [
      ...readme.toString().matchAll(/```(?:sh|bash)\n([\s\S]*?)\n```/g),
    ].map(([, block]) => block);
    const quickStart = blocks.find((block) => block.includes("docker compose"));
    // Before them, the README gets the code and enters its folder.
    expect(quickStart?.split("\n").slice(2)).toEqual(SELF_HOST_COMMANDS);
  });
});
