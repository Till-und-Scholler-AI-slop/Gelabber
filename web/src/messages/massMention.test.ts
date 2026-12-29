import { expect, it } from "vitest";

import { massMentionReach } from "./massMention.ts";

const people = Array.from({ length: 30 }, (_, n) => ({ id: `p${n}` }));
const server = {
  memberCount: people.length,
  audience: people,
  me: "p0",
  online: { p0: "o", p1: "o", p2: "i" } as const,
};

it("counts everyone else who sees the channel, for @here those online", () => {
  expect(massMentionReach("Hallo @everyone", server)).toEqual({
    count: 29,
    exact: true,
  });
  expect(massMentionReach("@here", server)).toEqual({ count: 2, exact: true });
  expect(massMentionReach("@here und @everyone", server)?.count).toBe(29);
  const limited = { ...server, audience: people.slice(0, 4) };
  expect(massMentionReach("@everyone", limited)?.count).toBe(3);
});

it("says at most how many an @here reaches while nobody's presence is known", () => {
  expect(massMentionReach("@here", { ...server, online: undefined })).toEqual({
    count: 29,
    exact: false,
  });
});

it("asks nobody for other text, in a small server and where it reaches no one", () => {
  expect(massMentionReach("Hallo <@p1> `@everyone`", server)).toBeNull();
  expect(massMentionReach("@everyone", { ...server, memberCount: 25 })).toBe(
    null,
  );
  expect(massMentionReach("@here", { ...server, online: {} })).toBeNull();
});

// GEL-802: the server reads no code there and notifies everyone.
it("asks for @everyone between backticks that do not match", () => {
  for (const text of ["` @everyone ``", "`` @everyone `", "``` @everyone ``"])
    expect(massMentionReach(text, server)?.count, text).toBe(29);
  for (const text of ["`` ` @everyone ``", "```\n@everyone\n````"])
    expect(massMentionReach(text, server), text).toBeNull();
});

it("counts no bots: a mention reaches people", () => {
  const audience = people.map((one, n) => ({ ...one, bot: n > 20 }));
  expect(massMentionReach("@everyone", { ...server, audience })?.count).toBe(
    20,
  );
});
