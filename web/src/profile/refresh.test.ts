// GEL-320: an open profile offers "Nachricht senden" and "Freund hinzufügen"
// by its `can_message` and `can_friend`, which follow the friendship and the
// blocks. When either changes the profile is read again, so a removed friend
// can be asked again without reopening the card.

import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { scopeGeneration } from "../auth/scope.ts";
import { applyBlockFrame } from "../blocks/queries.ts";
import { applyFriendFrame } from "../friends/queries.ts";
import { profileKeys } from "./queries.ts";

const fetchProfile = vi.fn(async () => ({ id: "bob", can_friend: true }));
let client: QueryClient;
let stop: () => void;

beforeEach(async () => {
  fetchProfile.mockClear();
  client = new QueryClient();
  const observer = new QueryObserver(client, {
    queryKey: profileKeys.detail("me", scopeGeneration(), "bob"),
    queryFn: fetchProfile,
    staleTime: Infinity,
  });
  stop = observer.subscribe(() => {});
  await vi.waitFor(() => expect(fetchProfile).toHaveBeenCalledTimes(1));
});
afterEach(() => {
  stop();
  client.clear();
});

it("reads an open profile again when the friendship changes", async () => {
  applyFriendFrame(client, "me", { op: "fr" });
  await vi.waitFor(() => expect(fetchProfile).toHaveBeenCalledTimes(2));
});

it("reads an open profile again when a block changes", async () => {
  applyBlockFrame(client, "me", { op: "bl" });
  await vi.waitFor(() => expect(fetchProfile).toHaveBeenCalledTimes(2));
});
