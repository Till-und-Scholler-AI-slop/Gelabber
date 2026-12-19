import { describe, expect, it } from "vitest";

import { messageExcerpt } from "./excerpt.ts";
import type { Message } from "./types.ts";

const nobody = { members: [], roles: [], channels: [], emoji: [] };
const excerpt = (content: string) =>
  messageExcerpt({ content, attachments: [] } as unknown as Message, nobody);

describe("the excerpt in the delete question", () => {
  it("keeps the first three lines", () => {
    expect(excerpt("eins\n\n**zwei**\ndrei")).toBe("eins\nzwei\ndrei");
    expect(excerpt("eins\nzwei\ndrei\nvier")).toBe("eins\nzwei\ndrei…");
  });

  it("stops at 200 characters without splitting one", () => {
    expect(excerpt("😀".repeat(200))).toBe("😀".repeat(200));
    expect(excerpt("😀".repeat(201))).toBe(`${"😀".repeat(200)}…`);
  });

  it("keeps spoilers masked", () => {
    expect(excerpt("sag ||Snape\nstirbt|| nicht")).toBe("sag ▒▒▒ nicht");
  });

  it("is empty for files alone", () => {
    expect(excerpt("")).toBe("");
  });
});
