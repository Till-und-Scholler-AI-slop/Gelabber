// TanStack Query layer for the server directory. Keys live under the
// signed-in user's scope like `serverKeys`, so signing out drops them.
// Joins are not optimistic: whether the door is open is the server's call.

import {
  keepPreviousData,
  skipToken,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
  type InfiniteData,
  type QueryClient,
} from "@tanstack/react-query";

import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import { useEffect } from "react";

import { ApiError } from "../api/client.ts";
import { isMalformedAnswer } from "../api/wire.ts";
import { notify } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { listServers, requestInvite } from "../servers/api.ts";
import { can } from "../servers/permissions.ts";
import {
  mergeServer,
  rememberJoinedServer,
  serverKeys,
  contentAcknowledged,
  rulesAccepted,
} from "../servers/queries.ts";
import type { InvitePreview, Server } from "../servers/types.ts";
import { getGateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import * as remote from "./api.ts";
import type {
  DirectoryStatus,
  JoinRequest,
  Listing,
  ListingPage,
  ListingQuery,
  ListingSettingsInput,
  OwnJoinRequest,
} from "./types.ts";

export const directoryKeys = {
  all: (userId: string, generation: number) =>
    ["user", userId, generation, "directory"] as const,
  status: (userId: string, generation: number) =>
    ["user", userId, generation, "directory", "status"] as const,
  listings: (userId: string, generation: number) =>
    ["user", userId, generation, "directory", "listings"] as const,
  search: (userId: string, generation: number, query: ListingQuery) =>
    [
      "user",
      userId,
      generation,
      "directory",
      "listings",
      query.q ?? "",
      query.language ?? "",
      query.topic ?? "",
    ] as const,
  listing: (userId: string, generation: number, serverId: string) =>
    ["user", userId, generation, "directory", "listing", serverId] as const,
  /** `useOwnJoinRequests` (GEL-150). */
  ownRequests: (userId: string, generation: number) =>
    ["user", userId, generation, "directory", "ownRequests"] as const,
  /** `useServerTagChoices` (GEL-98). */
  tag: (userId: string, generation: number) =>
    ["user", userId, generation, "directory", "tag"] as const,
  settings: (userId: string, generation: number, serverId: string) =>
    ["user", userId, generation, "directory", "settings", serverId] as const,
  requests: (userId: string, generation: number, serverId: string) =>
    ["user", userId, generation, "directory", "requests", serverId] as const,
  requestCount: (userId: string, generation: number, serverId: string) =>
    [
      "user",
      userId,
      generation,
      "directory",
      "requestCount",
      serverId,
    ] as const,
  requestHistory: (userId: string, generation: number, serverId: string) =>
    [
      "user",
      userId,
      generation,
      "directory",
      "requestHistory",
      serverId,
    ] as const,
};

/** Listings and their counts move slowly; a minute is fresh enough. */
const STALE_MS = 60_000;

const statusQuery = (userId: string, generation: number) => ({
  queryKey: directoryKeys.status(userId, generation),
  queryFn: ({ signal }: { signal?: AbortSignal }) =>
    remote.directoryStatus(signal),
  staleTime: STALE_MS,
});

/** `GET /api/directory`: on or off, and the languages and topics with
 * listings. */
export function useDirectoryStatus() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    ...statusQuery(userId, generation),
    enabled: userId.length > 0,
    // Off, a failed check hides the tile rather than retrying.
    retry: false,
  });
}

/** The status from the cache, else fetched: the `/discover` guard. */
export function ensureDirectoryStatus(
  client: QueryClient,
  stamp: { userId: string; generation: number },
): Promise<DirectoryStatus> {
  return client.ensureQueryData(statusQuery(stamp.userId, stamp.generation));
}

/** The directory, 30 rows a page, for one search, language and topic. */
export function useListings(
  q: string,
  language: string | undefined,
  topic: string | undefined,
  enabled = true,
) {
  const userId = useUserId();
  const generation = scopeGeneration();
  const query: ListingQuery = { q: q || undefined, language, topic };
  return useInfiniteQuery({
    queryKey: directoryKeys.search(userId, generation, query),
    queryFn: ({ pageParam, signal }) =>
      remote.listListings(query, pageParam, signal),
    initialPageParam: 0,
    getNextPageParam: (page: ListingPage) => page.next_offset ?? undefined,
    enabled: userId.length > 0 && enabled,
    staleTime: STALE_MS,
    // A new search keeps the old rows until its own arrive.
    placeholderData: keepPreviousData,
  });
}

/** One server's listing: what a click on its tag shows (GEL-98). A 404
 * says that the viewer cannot see it, whatever the reason. */
export function useListing(serverId: string) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: directoryKeys.listing(userId, generation, serverId),
    queryFn: ({ signal }) => remote.getListing(serverId, signal),
    enabled: userId.length > 0,
    retry: (failures, error) => !(error instanceof ApiError) && failures < 3,
  });
}

/** The caller's own requests to join, wherever the servers are now. Read
 * anew by every page and dialog that shows them. */
export function useOwnJoinRequests(enabled = true) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: directoryKeys.ownRequests(userId, generation),
    queryFn: ({ signal }) => remote.listOwnRequests(signal),
    enabled: userId.length > 0 && enabled,
  });
}

/** Rewrites one server's row in every cached search and its card. */
function patchListing(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  serverId: string,
  update: (listing: Listing) => Listing,
): void {
  client.setQueryData<Listing>(
    directoryKeys.listing(stamp.userId, stamp.generation, serverId),
    (listing) => listing && update(listing),
  );
  client.setQueriesData<InfiniteData<ListingPage, number>>(
    { queryKey: directoryKeys.listings(stamp.userId, stamp.generation) },
    (data) =>
      data && {
        ...data,
        pages: data.pages.map((page) => ({
          ...page,
          listings: page.listings.map((listing) =>
            listing.server_id === serverId ? update(listing) : listing,
          ),
        })),
      },
  );
}

/** The previews of invite links show the caller's own request (GEL-153). */
function refreshInvites(
  client: QueryClient,
  stamp: { userId: string; generation: number },
): void {
  void client.invalidateQueries({
    queryKey: serverKeys.invitePreviews(stamp.userId, stamp.generation),
  });
}

/** After a refusal the row is out of date (a new mode, a ban, a delist). */
function refreshDirectory(
  client: QueryClient,
  stamp: { userId: string; generation: number },
): void {
  void client.invalidateQueries({
    queryKey: directoryKeys.all(stamp.userId, stamp.generation),
  });
  refreshInvites(client, stamp);
}

/** "Beitreten": the server joins the list, the row turns into "Öffnen". */
export function useJoinListing() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (serverId: string) => remote.joinListing(serverId),
    onMutate: () => takeStamp(),
    onSuccess: (server, serverId, stamp) => {
      if (!stampHolds(stamp)) return;
      rememberJoinedServer(client, stamp, server);
      patchListing(client, stamp, serverId, (listing) => ({
        ...listing,
        member: true,
        request: null,
        retry_at: null,
        member_count: listing.member
          ? listing.member_count
          : listing.member_count + 1,
      }));
    },
    onError: (error, _serverId, stamp) => {
      if (!stampHolds(stamp)) return;
      refreshDirectory(client, stamp);
      // Joined although the answer was rejected: the list shows it.
      if (isMalformedAnswer(error))
        void client.invalidateQueries({
          queryKey: serverKeys.list(stamp.userId, stamp.generation),
        });
    },
  });
}

/** "Beitritt anfragen" at a listed server, with a message. */
export function useRequestJoin(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (message: string) =>
      remote.requestJoin(serverId, message.trim()),
    onMutate: () => takeStamp(),
    onSuccess: (answer, _message, stamp) => {
      if (!stampHolds(stamp)) return;
      patchListing(client, stamp, serverId, (listing) => ({
        ...listing,
        request: answer.request,
        retry_at: null,
      }));
      void client.invalidateQueries({
        queryKey: directoryKeys.ownRequests(stamp.userId, stamp.generation),
      });
      refreshInvites(client, stamp);
    },
    onError: (_error, _input, stamp) => {
      if (stampHolds(stamp)) refreshDirectory(client, stamp);
    },
  });
}

/** The same through an invite link (GEL-153), listed or not. */
export function useRequestInvite(code: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (message: string) => requestInvite(code, message.trim()),
    onMutate: () => takeStamp(),
    onSuccess: ({ request }, _message, stamp) => {
      if (!stampHolds(stamp)) return;
      client.setQueryData<InvitePreview>(
        serverKeys.invite(stamp.userId, stamp.generation, code),
        (preview) =>
          preview?.approval
            ? {
                ...preview,
                approval: { ...preview.approval, request, retry_at: null },
              }
            : preview,
      );
      refreshDirectory(client, stamp);
    },
    onError: (_error, _message, stamp) => {
      if (stampHolds(stamp)) refreshDirectory(client, stamp);
    },
  });
}

/** "Anfrage zurückziehen". */
export function useWithdrawRequest() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (serverId: string) => remote.withdrawRequest(serverId),
    onMutate: () => takeStamp(),
    onSuccess: (_answer, serverId, stamp) => {
      if (!stampHolds(stamp)) return;
      client.setQueryData<OwnJoinRequest[]>(
        directoryKeys.ownRequests(stamp.userId, stamp.generation),
        (own) => own?.filter((request) => request.server_id !== serverId),
      );
      patchListing(client, stamp, serverId, (listing) => ({
        ...listing,
        request: null,
        retry_at: null,
      }));
      refreshInvites(client, stamp);
    },
    onError: (_error, _serverId, stamp) => {
      if (stampHolds(stamp)) refreshDirectory(client, stamp);
    },
  });
}

/** A server's own listing form (any member may read it). */
export function useListingSettings(serverId: string, enabled: boolean) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: directoryKeys.settings(userId, generation, serverId),
    queryFn: ({ signal }) => remote.getListingSettings(serverId, signal),
    enabled: userId.length > 0 && enabled,
    staleTime: STALE_MS,
  });
}

export function useSaveListingSettings(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: ListingSettingsInput) =>
      remote.putListingSettings(serverId, input),
    onMutate: () => takeStamp(),
    onSuccess: (settings, _input, stamp) => {
      if (!stampHolds(stamp)) return;
      client.setQueryData(
        directoryKeys.settings(stamp.userId, stamp.generation, serverId),
        settings,
      );
      // The form writes the server's own description (GEL-130) and what a
      // request is asked (GEL-153).
      mergeServer(client, stamp.userId, stamp.generation, {
        id: serverId,
        description: settings.description,
        join_request_prompt: settings.request_prompt,
        join_message_required: settings.message_required,
      });
      refreshDirectory(client, stamp);
    },
  });
}

/** The pending requests of a server (owner and `moderate_members`). */
export function useJoinRequests(serverId: string, enabled: boolean) {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: directoryKeys.requests(userId, generation, serverId),
    queryFn: async ({ signal }) => {
      const requests = await remote.listJoinRequests(serverId, signal);
      // The queue just read is the newest count, too.
      client.setQueryData(
        directoryKeys.requestCount(userId, generation, serverId),
        requests.length,
      );
      return requests;
    },
    enabled: userId.length > 0 && enabled,
    staleTime: STALE_MS,
  });
}

/** How many requests wait in a server's queue, for those who answer them;
 * 0 for everyone else. The gateway says it on connecting and after every
 * change (`jq`), so nothing is asked for here. */
export function useOpenJoinRequests(
  server: Pick<Server, "id" | "role" | "permissions">,
): number {
  const userId = useUserId();
  const generation = scopeGeneration();
  const { data } = useQuery<number>({
    queryKey: directoryKeys.requestCount(userId, generation, server.id),
    queryFn: skipToken,
  });
  return can(server, "moderate_members") ? (data ?? 0) : 0;
}

/** The answered requests of a server, fifty a page. */
export function useJoinHistory(serverId: string) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useInfiniteQuery({
    queryKey: directoryKeys.requestHistory(userId, generation, serverId),
    queryFn: ({ pageParam, signal }) =>
      remote.listJoinHistory(serverId, pageParam, signal),
    initialPageParam: undefined as number | undefined,
    getNextPageParam: (page) => page.next ?? undefined,
    enabled: userId.length > 0,
  });
}

/**
 * The directory's account frames: `jn` (a request was accepted) adds the
 * server to the list and says so, `jd` (one was declined, announced by
 * joinNotices.ts) reads the own requests again, `jq` (a queue changed) sets
 * its count and reloads the queue. All are best effort; the next read
 * catches up.
 */
export function useDirectoryBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    // The counts come once per connection: they outlast a rail tile that is
    // scrolled out of view.
    client.setQueryDefaults(
      [...directoryKeys.all(userId, generation), "requestCount"],
      { gcTime: Infinity },
    );
    return getGateway().onAccount(
      (frame) => void applyDirectoryFrame(client, stamp, frame),
    );
  }, [client, userId, generation]);
}

/** What `jn`, `ra`, `ca`, `jd` and `jq` change in the cache; other frames pass
 * by. */
export async function applyDirectoryFrame(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  frame: AccountFrame,
): Promise<void> {
  if (frame.op === "jn" && typeof frame.s === "string") {
    await announceJoin(client, stamp, frame.s);
    return;
  }
  if (frame.op === "ra" && typeof frame.s === "string") {
    rulesAccepted(client, stamp, frame.s);
    return;
  }
  if (frame.op === "ca" && typeof frame.s === "string") {
    contentAcknowledged(client, stamp, frame.s, frame.c);
    return;
  }
  if (frame.op === "jd") {
    refreshDirectory(client, stamp);
    return;
  }
  if (
    frame.op === "jq" &&
    typeof frame.s === "string" &&
    typeof frame.n === "number"
  ) {
    const { userId, generation } = stamp;
    client.setQueryData(
      directoryKeys.requestCount(userId, generation, frame.s),
      frame.n,
    );
    await Promise.all([
      client.invalidateQueries({
        queryKey: directoryKeys.requests(userId, generation, frame.s),
      }),
      client.invalidateQueries({
        queryKey: directoryKeys.requestHistory(userId, generation, frame.s),
      }),
    ]);
  }
}

/** `jn`: the server list is read again, then names the new server. */
async function announceJoin(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  serverId: string,
): Promise<void> {
  // The directory row becomes "Öffnen".
  refreshDirectory(client, stamp);
  let servers: Server[];
  try {
    servers = await client.fetchQuery({
      queryKey: serverKeys.list(stamp.userId, stamp.generation),
      queryFn: ({ signal }) => listServers(signal),
      staleTime: 0,
    });
  } catch {
    return;
  }
  if (!stampHolds(stamp)) return;
  const server = servers.find((entry) => entry.id === serverId);
  if (server)
    notify(translate(discovery, "toasts.joined", { name: server.name }));
}

/** "Annehmen" or "Ablehnen": the row leaves the queue either way. */
export function useAnswerJoinRequest(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ userId, accept }: { userId: string; accept: boolean }) =>
      accept
        ? remote.acceptJoinRequest(serverId, userId)
        : remote.declineJoinRequest(serverId, userId),
    onMutate: () => takeStamp(),
    onSuccess: (_answer, { userId }, stamp) => {
      // Off the list before the buttons come back, so it is not answered twice.
      if (stampHolds(stamp)) dropRequest(client, stamp, serverId, userId);
    },
    onSettled: (_answer, error, { accept }, stamp) => {
      if (!stampHolds(stamp)) return;
      settleJoinRequest(client, stamp, serverId, accept && !error);
    },
  });
}

/** "Alle ablehnen": the requests of `userIds`, which are those on screen;
 * ones that came in since stay. */
export function useDeclineJoinRequests(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (userIds: readonly string[]) =>
      remote.declineJoinRequests(serverId, userIds),
    onMutate: () => takeStamp(),
    onSettled: (_answer, _error, _userIds, stamp) => {
      if (stampHolds(stamp)) settleJoinRequest(client, stamp, serverId, false);
    },
  });
}

function dropRequest(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  serverId: string,
  userId: string,
): void {
  client.setQueryData<JoinRequest[]>(
    directoryKeys.requests(stamp.userId, stamp.generation, serverId),
    (requests) => requests?.filter((request) => request.user_id !== userId),
  );
}

/** A banned requester's request is gone on the server too (GEL-121): off
 * the queue at once, then the queue is read again. */
export function useDropJoinRequest(serverId: string) {
  const client = useQueryClient();
  return (userId: string) => {
    const stamp = takeStamp();
    if (!stamp) return;
    dropRequest(client, stamp, serverId, userId);
    settleJoinRequest(client, stamp, serverId, false);
  };
}

/** After an answer the queue is read again; an accepted request also adds a
 * member, so the server's member list is read again too. */
export function settleJoinRequest(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  serverId: string,
  accepted: boolean,
): void {
  const { userId, generation } = stamp;
  void client.invalidateQueries({
    queryKey: directoryKeys.requests(userId, generation, serverId),
  });
  void client.invalidateQueries({
    queryKey: directoryKeys.requestHistory(userId, generation, serverId),
  });
  if (accepted)
    void client.invalidateQueries({
      queryKey: serverKeys.detail(userId, generation, serverId),
    });
}
