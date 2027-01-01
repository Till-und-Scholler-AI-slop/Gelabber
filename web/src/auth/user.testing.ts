// For tests: an account as the API sends it to its owner.
import type { User } from "./types.ts";

export const fakeUser = (
  id: string,
  name: string,
  patch: Partial<User> = {},
): User => ({
  id,
  email: `${name.toLowerCase()}@example.com`,
  name,
  username: name.toLowerCase(),
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00.000Z",
  locale: "de",
  ...patch,
});
