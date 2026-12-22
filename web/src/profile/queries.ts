// Someone else's profile card (`GET /api/users/{id}`). Loaded when a card
// opens; the member list only carries its short parts. Also the signed-in
// user's own earlier pictures (`GET /api/me/avatars`, GEL-332).
//
// Keys include the signed-in user, like every other per-user query, so a
// later login never shows a card fetched for the previous account.

import { useQuery } from "@tanstack/react-query";

import { api } from "../api/client.ts";
import { record, text, type Check } from "../api/shapes.ts";
import { wholeRows } from "../api/wire.ts";
import { isUploadedAvatar } from "../auth/avatarUrl.ts";
import { scopeGeneration, useUserId } from "../auth/scope.ts";
import type { PublicProfile } from "../auth/types.ts";

export const profileKeys = {
  all: (userId: string, generation: number) =>
    ["user", userId, generation, "profile"] as const,
  /** `id`'s card, as it shows in `server` (GEL-94); without one it matches
   * the card everywhere. */
  detail: (userId: string, generation: number, id: string, server?: string) =>
    [
      "user",
      userId,
      generation,
      "profile",
      id,
      ...(server === undefined ? [] : [server]),
    ] as const,
};

/** Short: an opened card should show what the person set a moment ago. */
const STALE_MS = 15_000;

/** With `server`, the card also holds what the person shows there. */
export const getProfile = (id: string, server?: string, signal?: AbortSignal) =>
  api<PublicProfile>(
    `/users/${encodeURIComponent(id)}${server === undefined ? "" : `?server=${encodeURIComponent(server)}`}`,
    { signal },
  );

export function useUserProfile(
  id: string | null,
  enabled = true,
  server?: string,
) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: profileKeys.detail(userId, generation, id ?? "", server),
    queryFn: ({ signal }) => getProfile(id ?? "", server, signal),
    enabled: userId.length > 0 && Boolean(id) && enabled,
    staleTime: STALE_MS,
    retry: (count, error) =>
      count < 2 &&
      !(
        error instanceof Error &&
        "code" in error &&
        error.code === "not_found"
      ),
  });
}

/** An earlier upload of the signed-in user's own picture (GEL-332). */
export type RecentAvatar = { file: string; url: string; replaced_at: string };

const isRecentAvatar: Check<RecentAvatar> = (value): value is RecentAvatar =>
  record(value) &&
  text(value.file) &&
  text(value.url) &&
  isUploadedAvatar(value.url) &&
  text(value.replaced_at);

/** At most 6, the latest replaced first, as the API sorts them. */
const getRecentAvatars = (signal?: AbortSignal) =>
  api<unknown>("/me/avatars", { signal }).then((value) =>
    wholeRows(value, isRecentAvatar, "recent avatar"),
  );

/** Deletes the stored picture for good. */
export const removeRecentAvatar = (file: string) =>
  api<void>(`/me/avatars/${encodeURIComponent(file)}`, { method: "DELETE" });

export const recentAvatarsKey = (userId: string, generation: number) =>
  ["user", userId, generation, "recent-avatars"] as const;

/** The pictures `userId`, the signed-in user, used before. */
export function useRecentAvatars(userId: string) {
  return useQuery({
    queryKey: recentAvatarsKey(userId, scopeGeneration()),
    queryFn: ({ signal }) => getRecentAvatars(signal),
    retry: false,
  });
}
