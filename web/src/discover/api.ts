// One function per directory route. No caching here; `queries.ts` owns that.

import { api } from "../api/client.ts";
import { wholeServer } from "../servers/api.ts";
import type {
  DirectoryStatus,
  JoinHistoryPage,
  JoinRequest,
  Listing,
  ListingPage,
  ListingQuery,
  ListingSettings,
  ListingSettingsInput,
  OwnJoinRequest,
  RequestState,
} from "./types.ts";

export const directoryStatus = (signal?: AbortSignal) =>
  api<DirectoryStatus>("/directory", { signal });

export function listingsPath(query: ListingQuery, offset: number): string {
  const search = new URLSearchParams();
  if (query.q) search.set("q", query.q);
  if (query.language) search.set("language", query.language);
  if (query.topic) search.set("topic", query.topic);
  if (offset > 0) search.set("offset", String(offset));
  const text = search.toString();
  return `/directory/listings${text ? `?${text}` : ""}`;
}

export const listListings = (
  query: ListingQuery,
  offset: number,
  signal?: AbortSignal,
) => api<ListingPage>(listingsPath(query, offset), { signal });

export const getListing = (serverId: string, signal?: AbortSignal) =>
  api<Listing>(`/directory/listings/${serverId}`, { signal });

/** An open server: the caller becomes a member; the answer is the list row. */
export const joinListing = (serverId: string) =>
  api<unknown>(`/directory/listings/${serverId}/join`, {
    method: "POST",
  }).then(wholeServer);

export const requestJoin = (serverId: string, message: string) =>
  api<{ request: RequestState }>(`/directory/listings/${serverId}/request`, {
    method: "POST",
    body: { message },
  });

export const listOwnRequests = (signal?: AbortSignal) =>
  api<OwnJoinRequest[]>("/users/me/join-requests", { signal });

/** Also once the server left the directory. */
export const withdrawRequest = (serverId: string) =>
  api<null>(`/users/me/join-requests/${serverId}`, { method: "DELETE" });

export const getListingSettings = (serverId: string, signal?: AbortSignal) =>
  api<ListingSettings>(`/servers/${serverId}/listing`, { signal });

export const putListingSettings = (
  serverId: string,
  input: ListingSettingsInput,
) =>
  api<ListingSettings>(`/servers/${serverId}/listing`, {
    method: "PUT",
    body: input,
  });

export const listJoinRequests = (serverId: string, signal?: AbortSignal) =>
  api<JoinRequest[]>(`/servers/${serverId}/join-requests`, { signal });

export const acceptJoinRequest = (serverId: string, userId: string) =>
  api<null>(`/servers/${serverId}/join-requests/${userId}/accept`, {
    method: "POST",
  });

export const declineJoinRequest = (serverId: string, userId: string) =>
  api<null>(`/servers/${serverId}/join-requests/${userId}/decline`, {
    method: "POST",
  });

/** How many requests one call declines at most (`directory::requests`). */
export const DECLINE_ALL_MAX = 100;

/** Declines the requests of `userIds` that are still open, no others. */
export async function declineJoinRequests(
  serverId: string,
  userIds: readonly string[],
): Promise<void> {
  for (let from = 0; from < userIds.length; from += DECLINE_ALL_MAX)
    await api<{ declined: number }>(
      `/servers/${serverId}/join-requests/decline-all`,
      {
        method: "POST",
        body: { user_ids: userIds.slice(from, from + DECLINE_ALL_MAX) },
      },
    );
}

export const listJoinHistory = (
  serverId: string,
  before: number | undefined,
  signal?: AbortSignal,
) =>
  api<JoinHistoryPage>(
    `/servers/${serverId}/join-requests/history${before === undefined ? "" : `?before=${before}`}`,
    { signal },
  );
