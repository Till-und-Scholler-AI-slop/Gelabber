// TanStack Query layer for servers, channels and invites.
//
// Feel rule: the sidebar never waits on the server. Reads come from the
// cache first (prefetched on hover), and every rename/move/delete is applied
// to the cache *before* the request leaves; the server's answer replaces the
// optimistic row, an error rolls it back. Creates insert a pending row with a
// `tmp:` id that is swapped for the real one on success.

import {
  mutationOptions,
  queryOptions,
  useInfiniteQuery,
  useMutation,
  useQueries,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useRef } from "react";

import { ApiError } from "../api/client.ts";
import { isMalformedAnswer } from "../api/wire.ts";
import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import { notify, notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { formatUntil } from "../i18n/format.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import type { PublicProfile } from "../auth/types.ts";
import type { ListingSettings } from "../discover/types.ts";
import type { ProfileChange } from "../profile/changes.ts";
import { profileKeys } from "../profile/queries.ts";
import { randomUuid } from "../lib/uuid.ts";
import * as remote from "./api.ts";
import { withChannelLast, withMove, type ListMove } from "./channelMoves.ts";
import { isPendingId, pendingId } from "./pendingId.ts";
import { endPreview, usePreviewLens } from "./preview.ts";
import { refreshReadState } from "../messages/readState.ts";
import type { ContentNotice } from "./contentWarning.ts";
import { effectivePermissions } from "./roles.ts";
import { storedName } from "./rules.ts";
import type {
  AuditFilter,
  Ban,
  Category,
  Channel,
  CreateCategoryInput,
  CreateChannelInput,
  CreateInviteInput,
  CreateRoleInput,
  Invite,
  InvitePreview,
  JoinsPause,
  Member,
  OwnTemplate,
  Permission,
  RoleMembersChange,
  Server,
  ServerNotifyLevel,
  ServerDetail,
  ServerLook,
  ServerProfile,
  ServerRole,
  ServerSafetyInput,
  UpdateCategoryInput,
  UpdateChannelInput,
  UpdateRoleInput,
  UpdateServerInput,
} from "./types.ts";

export const serverKeys = {
  all: (userId: string, generation: number) =>
    ["user", userId, generation, "servers"] as const,
  list: (userId: string, generation: number) =>
    ["user", userId, generation, "servers", "list"] as const,
  detail: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "detail", id] as const,
  invites: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "invites", id] as const,
  bans: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "bans", id] as const,
  memberJoins: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "memberJoins", id] as const,
  /** Without `id`: every server's, for a change that may touch them all. */
  safety: (userId: string, generation: number, id?: string) =>
    [
      "user",
      userId,
      generation,
      "servers",
      "safety",
      ...(id === undefined ? [] : [id]),
    ] as const,
  bots: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "bots", id] as const,
  webhooks: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "webhooks", id] as const,
  prunable: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "prunable", id] as const,
  /** Every filter of a server's audit log; the filter follows. */
  audit: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "audit", id] as const,
  template: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "template", id] as const,
  stats: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "servers", "stats", id] as const,
  /** Its entry in the directory, as its settings show it. */
  listingSettings: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "directory", "settings", id] as const,
  invitePreviews: (userId: string, generation: number) =>
    ["user", userId, generation, "invite"] as const,
  invite: (userId: string, generation: number, code: string) =>
    ["user", userId, generation, "invite", code] as const,
};

/** Detail data stays fresh for a minute; switching servers is a cache hit. */
const STALE_MS = 60_000;

export { isPendingId };

const tmpId = () => pendingId(randomUuid());

function now(): string {
  return new Date().toISOString();
}

export function useServers() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.list(userId, generation),
    queryFn: ({ signal }) => remote.listServers(signal),
    enabled: userId.length > 0,
    staleTime: STALE_MS,
  });
}

/** A server's detail as the signed-in user sees it: through the lens of a
 * role preview of it while one runs (GEL-110). */
export function useServer(id: string | undefined) {
  return useServerQuery(id, usePreviewLens());
}

/** A server's detail as the API sent it, never through a preview: the
 * gateway subscribes to what the account itself reads (GEL-110). */
export function useRawServer(id: string | undefined) {
  return useServerQuery(id, undefined);
}

function useServerQuery(
  id: string | undefined,
  select: ((detail: ServerDetail) => ServerDetail) | undefined,
) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.detail(userId, generation, id ?? ""),
    select,
    queryFn: ({ signal }) => remote.getServer(id ?? "", signal),
    enabled: userId.length > 0 && id !== undefined,
    staleTime: STALE_MS,
    // A server that vanished (deleted, kicked) should not be retried three
    // times before the page reacts.
    retry: (count, error) =>
      count < 2 &&
      !(
        error instanceof Error &&
        "code" in error &&
        (error.code === "not_found" ||
          error.code === "forbidden" ||
          error.code === "server_blocked")
      ),
  });
}

/**
 * A server's detail as the cache holds it, fetched only while `fetch`. The
 * rail names channels and people in its tooltips with it (GEL-173): it
 * reads a server with a call and otherwise takes what a hover or a visit
 * loaded, so a long rail does not load every server.
 */
export function useServerNames(
  id: string,
  fetch: boolean,
): ServerDetail | undefined {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.detail(userId, generation, id),
    queryFn: ({ signal }) => remote.getServer(id, signal),
    enabled: userId.length > 0 && fetch,
    staleTime: STALE_MS,
    select: usePreviewLens(),
  }).data;
}

/** The loaded details of several servers (the quick switcher, the people
 * to write to); the ones still loading are left out. */
export function useServerDetails(ids: readonly string[]): ServerDetail[] {
  const userId = useUserId();
  const generation = scopeGeneration();
  const lens = usePreviewLens();
  return useQueries({
    queries: ids.map((id) => ({
      queryKey: serverKeys.detail(userId, generation, id),
      queryFn: ({ signal }: { signal: AbortSignal }) =>
        remote.getServer(id, signal),
      enabled: userId.length > 0,
      staleTime: STALE_MS,
    })),
    combine: (results) =>
      results.flatMap((result) => (result.data ? [lens(result.data)] : [])),
  });
}

export function prefetchServer(
  client: QueryClient,
  userId: string,
  id: string,
): void {
  const generation = scopeGeneration();
  void client.prefetchQuery({
    queryKey: serverKeys.detail(userId, generation, id),
    queryFn: ({ signal }) => remote.getServer(id, signal),
    staleTime: STALE_MS,
  });
}

/** A server's detail from the cache, else fetched: a Live notice can be
 * about a server whose page was not open yet (voice/liveNotices.ts). */
export function ensureServer(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  id: string,
): Promise<ServerDetail> {
  return client.ensureQueryData({
    queryKey: serverKeys.detail(stamp.userId, stamp.generation, id),
    queryFn: ({ signal }) => remote.getServer(id, signal),
    staleTime: STALE_MS,
  });
}

/** The server's invite list. Read again each time the section mounts: the
 * use counts move when someone joins, and no event says so. */
export function invitesQuery(
  userId: string,
  generation: number,
  serverId: string,
) {
  return queryOptions({
    queryKey: serverKeys.invites(userId, generation, serverId),
    queryFn: ({ signal }) => remote.listInvites(serverId, signal),
    staleTime: STALE_MS,
    refetchOnMount: "always",
  });
}

export function useInvites(serverId: string, enabled: boolean) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    ...invitesQuery(userId, generation, serverId),
    enabled: userId.length > 0 && enabled,
  });
}

export function useBans(serverId: string, enabled: boolean) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.bans(userId, generation, serverId),
    queryFn: ({ signal }) => remote.listBans(serverId, signal),
    enabled: userId.length > 0 && enabled,
    staleTime: STALE_MS,
  });
}

/** How each member joined (GEL-166); only `moderate_members` may read it.
 * A member's join reads it again (applyMemberJoined). */
export function useMemberJoins(serverId: string, enabled: boolean) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.memberJoins(userId, generation, serverId),
    queryFn: ({ signal }) => remote.listMemberJoins(serverId, signal),
    enabled: userId.length > 0 && enabled,
    staleTime: STALE_MS,
  });
}

/** The spam limits and the members they flag (GEL-154). Read again each
 * time a section shows them; a profile change invalidates them. */
export function useServerSafety(serverId: string, enabled: boolean) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.safety(userId, generation, serverId),
    queryFn: ({ signal }) => remote.getSafety(serverId, signal),
    enabled: userId.length > 0 && enabled,
    staleTime: STALE_MS,
    refetchOnMount: "always",
  });
}

export function useSaveServerSafety(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: ServerSafetyInput) => remote.putSafety(serverId, input),
    onMutate: () => takeStamp(),
    onSuccess: (safety, _input, stamp) => {
      if (!stampHolds(stamp)) return;
      client.setQueryData(
        serverKeys.safety(stamp.userId, stamp.generation, serverId),
        safety,
      );
    },
  });
}

/** Shows a pause of joins (GEL-157), or its end, at once in the list
 * and the detail; the `{"k":"a"}` that follows reads both again. */
function setJoinsPause(
  client: QueryClient,
  ctx: { userId: string; generation: number },
  serverId: string,
  pause: JoinsPause | null,
): void {
  patchList(client, ctx.userId, ctx.generation, (rows) =>
    rows.map((row) =>
      row.id === serverId ? { ...row, joins_pause: pause } : row,
    ),
  );
  patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
    ...detail,
    joins_pause: pause,
  }));
}

/** Pauses every way into the server (GEL-157), or replaces the pause. */
export function usePauseJoins(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: remote.PauseInput) =>
      remote.pauseJoins(serverId, input),
    onMutate: () => takeStamp(),
    onSuccess: (pause, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      setJoinsPause(client, ctx, serverId, pause);
      refreshAudit(client, ctx, serverId);
    },
    onError: (error, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      notifyError(error, translate(servers, "error.joinsNotPaused"));
    },
  });
}

/** Ends the pause of joins now. */
export function useResumeJoins(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => remote.resumeJoins(serverId),
    onMutate: () => takeStamp(),
    onSuccess: (_data, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      setJoinsPause(client, ctx, serverId, null);
      refreshAudit(client, ctx, serverId);
    },
    onError: (error, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      notifyError(error, translate(servers, "error.joinsNotResumed"));
    },
  });
}

/** The audit log (GEL-140), a page at a time, newest first. */
export function useAuditLog(serverId: string, filter: AuditFilter) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useInfiniteQuery({
    queryKey: [
      ...serverKeys.audit(userId, generation, serverId),
      filter,
    ] as const,
    queryFn: ({ pageParam, signal }) =>
      remote.listAudit(serverId, filter, pageParam, signal),
    initialPageParam: undefined as number | undefined,
    getNextPageParam: (page) => page.next ?? undefined,
    enabled: userId.length > 0,
  });
}

/** After a change the log names, its pages are read again. */
function refreshAudit(
  client: QueryClient,
  ctx: { userId: string; generation: number },
  serverId: string,
): void {
  void client.invalidateQueries({
    queryKey: serverKeys.audit(ctx.userId, ctx.generation, serverId),
  });
}

// ---------------------------------------------------------------------------
// Cache helpers

function toListItem(detail: ServerDetail): Server {
  const {
    id,
    name,
    owner_id,
    icon_url,
    banner_url,
    description,
    created_at,
    role,
    permissions,
    member_permissions,
    blocked,
    timeout_until,
    waiting_until,
    joins_pause,
    default_notify_level,
    afk_channel_id,
    afk_timeout_s,
    system_channel_id,
    role_choice,
    join_approval,
    join_request_prompt,
    join_message_required,
    needs_rules,
    rail_folder,
    stats_since,
    adult,
    adult_notice,
    accent,
    whiteboard,
    webhooks,
  } = detail;
  return {
    id,
    name,
    owner_id,
    icon_url,
    banner_url,
    description,
    created_at,
    role,
    permissions,
    member_permissions,
    blocked,
    timeout_until,
    waiting_until,
    joins_pause,
    default_notify_level,
    afk_channel_id,
    afk_timeout_s,
    system_channel_id,
    role_choice,
    join_approval,
    join_request_prompt,
    join_message_required,
    needs_rules,
    rail_folder,
    stats_since,
    adult,
    adult_notice,
    accent,
    whiteboard,
    webhooks,
  };
}

function patchList(
  client: QueryClient,
  userId: string,
  generation: number,
  update: (servers: Server[]) => Server[],
): void {
  client.setQueryData<Server[]>(
    serverKeys.list(userId, generation),
    (current) => (current ? update(current) : current),
  );
}

function patchDetail(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
  update: (detail: ServerDetail) => ServerDetail,
): void {
  client.setQueryData<ServerDetail>(
    serverKeys.detail(userId, generation, serverId),
    (current) => (current ? update(current) : current),
  );
}

/** Applies a `Server` (list shape), or what changed of one, onto both the
 * list row and the detail. */
export function mergeServer(
  client: QueryClient,
  userId: string,
  generation: number,
  server: Partial<Server> & Pick<Server, "id">,
): void {
  patchList(client, userId, generation, (servers) =>
    servers.map((s) => (s.id === server.id ? { ...s, ...server } : s)),
  );
  patchDetail(client, userId, generation, server.id, (detail) => ({
    ...detail,
    ...server,
  }));
}

function removeServer(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
  options: { keepDetail?: boolean; keepList?: boolean } = {},
): void {
  // A server that went ends its preview (GEL-110).
  endPreview(serverId);
  if (!options.keepList) {
    patchList(client, userId, generation, (servers) =>
      servers.filter((s) => s.id !== serverId),
    );
  }
  if (!options.keepDetail) {
    client.removeQueries({
      queryKey: serverKeys.detail(userId, generation, serverId),
    });
  }
  client.removeQueries({
    queryKey: serverKeys.invites(userId, generation, serverId),
  });
  client.removeQueries({
    queryKey: serverKeys.bans(userId, generation, serverId),
  });
  client.removeQueries({
    queryKey: serverKeys.memberJoins(userId, generation, serverId),
  });
}

type Snapshot = {
  list: Server[] | undefined;
  detail: ServerDetail | undefined;
};

function snapshot(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): Snapshot {
  return {
    list: client.getQueryData<Server[]>(serverKeys.list(userId, generation)),
    detail: client.getQueryData<ServerDetail>(
      serverKeys.detail(userId, generation, serverId),
    ),
  };
}

/** Undoes a failed burst write: writes the whole snapshot back, but only
 * while the cache still holds what the write itself showed. Anything newer
 * (another write, a live event) would be wiped: false then, and the caller
 * reads the server again. Other writes undo only their own change
 * (`putBack`, `unpatchChannel`). */
function restore(
  client: QueryClient,
  ctx: {
    userId: string;
    generation: number;
    snap: Snapshot;
    shown: Snapshot;
  },
  serverId: string,
): boolean {
  const { userId, generation, snap, shown } = ctx;
  const current = snapshot(client, userId, generation, serverId);
  if (current.list !== shown.list || current.detail !== shown.detail)
    return false;
  if (snap.list)
    client.setQueryData(serverKeys.list(userId, generation), snap.list);
  if (snap.detail) {
    client.setQueryData(
      serverKeys.detail(userId, generation, serverId),
      snap.detail,
    );
  }
  return true;
}

/** Swaps a `tmp:` row for the real one (or drops it on failure). */
function replaceRow<T extends { id: string }>(
  rows: T[],
  tmp: string,
  real: T | null,
): T[] {
  return real
    ? rows.map((row) => (row.id === tmp ? real : row))
    : rows.filter((row) => row.id !== tmp);
}

const byId = (row: { id: string }) => row.id;

/**
 * Puts a created category, channel or role where its optimistic row was.
 * A read of the server can answer while the create is on its way: the
 * gateway reads every server again whenever it connects. A category and a
 * channel without roles come with no live event, so nothing else brings
 * them; a role and a channel with roles are followed by the access event,
 * which reads the server again, and are settled the same way in case that
 * event is missed. A read that answered in between replaced the optimistic
 * row: the created one is added if that read did not hold it, and the
 * server is read again, since that read may also have known it deleted. A
 * read still in flight may have left before the create was saved: it is
 * made again (GEL-443).
 */
function settleCreated<
  F extends "categories" | "channels" | "roles",
  T extends ServerDetail[F][number],
>(
  client: QueryClient,
  ctx: { userId: string; generation: number; tmp: string },
  serverId: string,
  field: F,
  created: T,
  patch: typeof patchDetail = patchDetail,
): void {
  let replaced = false;
  patch(client, ctx.userId, ctx.generation, serverId, (detail) => {
    const rows = detail[field] as T[];
    replaced = !rows.some((row) => row.id === ctx.tmp);
    return {
      ...detail,
      [field]: !replaced
        ? replaceRow(rows, ctx.tmp, created)
        : rows.some((row) => row.id === created.id)
          ? rows
          : [...rows, created],
    };
  });
  const queryKey = serverKeys.detail(ctx.userId, ctx.generation, serverId);
  if (replaced || client.isFetching({ queryKey }) > 0)
    void client.invalidateQueries(
      { queryKey, refetchType: "all" },
      { cancelRefetch: true, throwOnError: false },
    );
}

/**
 * Settles a deleted category, channel or role. A read of the server that
 * reached the database before the delete was saved answers with the deleted
 * row, and nothing else takes it out again: a channel or category delete
 * announces no event that reads the server, and a role's access event may be
 * missed. A read that answered already put the row back: `drop`, the same
 * removal as the optimistic one, takes it out again. A read still in flight
 * may have left before the delete was saved: it is made again (GEL-469).
 */
function settleDeleted(
  client: QueryClient,
  ctx: { userId: string; generation: number },
  serverId: string,
  drop: (detail: ServerDetail) => ServerDetail,
  patch: typeof patchDetail = patchDetail,
): void {
  patch(client, ctx.userId, ctx.generation, serverId, drop);
  const queryKey = serverKeys.detail(ctx.userId, ctx.generation, serverId);
  if (client.isFetching({ queryKey }) > 0)
    void client.invalidateQueries(
      { queryKey, refetchType: "all" },
      { cancelRefetch: true, throwOnError: false },
    );
}

/**
 * Undoes an optimistic removal that failed: the row goes back after the
 * nearest row that stood before it and is still there. Rows that came or
 * went while the request was in flight stay as they are, and a row that is
 * back already is left alone.
 */
function putBack<T>(
  rows: T[],
  before: readonly T[],
  row: T,
  key: (row: T) => string,
): T[] {
  const id = key(row);
  if (rows.some((r) => key(r) === id)) return rows;
  for (let i = before.findIndex((r) => key(r) === id) - 1; i >= 0; i--) {
    const anchor = key(before[i]!);
    const at = rows.findIndex((r) => key(r) === anchor);
    if (at >= 0) return [...rows.slice(0, at + 1), row, ...rows.slice(at + 1)];
  }
  return [row, ...rows];
}

/** A removal that failed because its target is already gone (a member who
 * left, a channel deleted elsewhere): there is nothing to put back. */
const targetGone = (error: unknown) =>
  error instanceof ApiError && error.code === "not_found";

/** Undoes a failed removal from a cached list: only its own row goes back. */
function undoRemoval<T>(
  client: QueryClient,
  queryKey: readonly unknown[],
  before: readonly T[] | undefined,
  id: string,
  key: (row: T) => string,
  error: unknown,
): void {
  const was = before?.find((row) => key(row) === id);
  if (!before || !was || targetGone(error)) return;
  client.setQueryData<T[]>(
    queryKey,
    (rows) => rows && putBack(rows, before, was, key),
  );
}

// ---------------------------------------------------------------------------
// Servers

/** The picture chosen with a server that was just created (GEL-115): the
 * server stays when it fails. */
async function addPicture(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  serverId: string,
  picture: Blob,
): Promise<void> {
  try {
    const server = await remote.uploadServerIcon(serverId, picture);
    if (stampHolds(stamp))
      mergeServer(client, stamp.userId, stamp.generation, server);
  } catch (error) {
    if (stampHolds(stamp))
      notifyError(error, translate(servers, "error.pictureNotSaved"));
  }
}

export function createServerOptions(client: QueryClient) {
  return mutationOptions({
    mutationFn: ({
      name,
      template,
    }: {
      name: string;
      template: string;
      picture?: Blob | null;
    }) => remote.createServer(name.trim(), template),
    onMutate: () => takeStamp(),
    onSuccess: (detail, { picture }, stamp) => {
      if (!stampHolds(stamp)) return;
      const userId = stamp.userId;
      const generation = stamp.generation;
      client.setQueryData(
        serverKeys.detail(userId, generation, detail.id),
        detail,
      );
      patchList(client, userId, generation, (servers) => [
        ...servers,
        toListItem(detail),
      ]);
      // A first server created while the list was still empty/unfetched.
      if (!client.getQueryData(serverKeys.list(userId, generation))) {
        client.setQueryData(serverKeys.list(userId, generation), [
          toListItem(detail),
        ]);
      }
      if (picture) void addPicture(client, stamp, detail.id, picture);
    },
    // The server may exist although its answer was rejected: show the list
    // as it is, so a second click does not create a second one.
    onError: (error, _server, stamp) => {
      if (stampHolds(stamp) && isMalformedAnswer(error))
        void client.invalidateQueries({
          queryKey: serverKeys.list(stamp.userId, stamp.generation),
        });
    },
  });
}

export function useCreateServer() {
  const client = useQueryClient();
  return useMutation(createServerOptions(client));
}

/** The layouts a new server can start with (GEL-142). Their names come in
 * the account's language. */
export function useStarterLayouts(enabled: boolean) {
  const userId = useUserId();
  const generation = scopeGeneration();
  const locale = useCurrentLocale();
  return useQuery({
    queryKey: ["user", userId, generation, "starterLayouts", locale],
    queryFn: ({ signal }) => remote.listStarterLayouts(signal),
    enabled: userId.length > 0 && enabled,
    staleTime: STALE_MS,
  });
}

export function useTemplatePreview(code: string) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: ["user", userId, generation, "template", code],
    queryFn: ({ signal }) => remote.previewTemplate(code, signal),
    enabled: userId.length > 0,
    staleTime: STALE_MS,
    retry: false,
  });
}

export function useServerTemplate(serverId: string) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.template(userId, generation, serverId),
    queryFn: ({ signal }) => remote.getTemplate(serverId, signal),
    enabled: userId.length > 0,
    staleTime: STALE_MS,
    refetchOnMount: "always",
  });
}

export function useServerStats(serverId: string) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.stats(userId, generation, serverId),
    queryFn: ({ signal }) => remote.getStats(serverId, signal),
    enabled: userId.length > 0,
    staleTime: STALE_MS,
    refetchOnMount: "always",
  });
}

/** Makes the server's template link, syncs it or, with `delete`, ends it. */
export function useChangeTemplate(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (change: "create" | "sync" | "delete") => {
      if (change === "create") return remote.createTemplate(serverId);
      if (change === "sync") return remote.syncTemplate(serverId);
      await remote.deleteTemplate(serverId);
      return null;
    },
    onMutate: () => takeStamp(),
    onSuccess: (template, _change, stamp) => {
      if (!stampHolds(stamp)) return;
      client.setQueryData<OwnTemplate>(
        serverKeys.template(stamp.userId, stamp.generation, serverId),
        (current) => current && { ...current, template },
      );
    },
  });
}

/** What a channel's notifications follow in its server
 * (notificationSettings.ts `InServer`), as far as cached: the level a member
 * without their own setting gets (GEL-203), from the list, which is read
 * again when it changes, and the channel's category, from the detail. */
export function readPlace(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  serverId: string,
  channelId: string,
): { id: string; defaultLevel: ServerNotifyLevel; categoryId: string | null } {
  const { userId, generation } = stamp;
  const server = client
    .getQueryData<Server[]>(serverKeys.list(userId, generation))
    ?.find((row) => row.id === serverId);
  const channel = client
    .getQueryData<ServerDetail>(serverKeys.detail(userId, generation, serverId))
    ?.channels.find((row) => row.id === channelId);
  return {
    id: serverId,
    defaultLevel: server?.default_notify_level ?? "all",
    categoryId: channel?.category_id ?? null,
  };
}

/** The cached detail, if any — the freshest state including optimistic writes. */
export function readServer(
  client: QueryClient,
  userId: string,
  serverId: string,
): ServerDetail | undefined {
  return client.getQueryData<ServerDetail>(
    serverKeys.detail(userId, scopeGeneration(), serverId),
  );
}

/**
 * Consecutive PATCHes on one server (six permission checkboxes clicked in a
 * row) overlap. Each is applied optimistically at once; only the *last* one
 * in flight may write the server's answer back, otherwise an earlier reply
 * would undo a later click. If any PATCH in such a burst fails, the burst
 * ends with a refetch instead of a rollback, because the snapshot of the
 * failed one would also wipe the clicks that came after it.
 */
export function useUpdateServer(serverId: string) {
  const client = useQueryClient();
  const userId = useUserId();
  const mutationKey = ["servers", "update", userId, serverId];
  const resync = useRef(false);
  const lastInFlight = () => client.isMutating({ mutationKey }) <= 1;
  return useMutation({
    mutationKey,
    mutationFn: (patch: UpdateServerInput) =>
      remote.updateServer(serverId, patch),
    onMutate: (patch) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      // A member's flags are the new base role plus their own roles.
      const mine =
        patch.member_permissions !== undefined && snap.detail
          ? ownPermissions(
              { ...snap.detail, member_permissions: patch.member_permissions },
              stamp.userId,
            )
          : undefined;
      const apply = <T extends Server>(server: T): T => {
        const next = { ...server };
        if (patch.name !== undefined) next.name = patch.name.trim();
        if (patch.description !== undefined)
          next.description = patch.description.trim();
        if (patch.default_notify_level !== undefined)
          next.default_notify_level = patch.default_notify_level;
        if (patch.afk_channel_id !== undefined)
          next.afk_channel_id = patch.afk_channel_id || null;
        if (patch.afk_timeout_s !== undefined)
          next.afk_timeout_s = patch.afk_timeout_s;
        if (patch.system_channel_id !== undefined)
          next.system_channel_id = patch.system_channel_id || null;
        if (patch.join_approval !== undefined)
          next.join_approval = patch.join_approval;
        if (patch.join_request_prompt !== undefined)
          next.join_request_prompt = patch.join_request_prompt.trim() || null;
        if (patch.join_message_required !== undefined)
          next.join_message_required = patch.join_message_required;
        if (patch.adult !== undefined) next.adult = patch.adult;
        if (patch.accent !== undefined) next.accent = patch.accent || null;
        if (patch.member_permissions !== undefined) {
          next.member_permissions = patch.member_permissions;
          if (server.role === "member")
            next.permissions = mine ?? patch.member_permissions;
        }
        return next;
      };
      patchList(client, stamp.userId, stamp.generation, (servers) =>
        servers.map((s) => (s.id === serverId ? apply(s) : s)),
      );
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => {
          const next = apply(detail);
          if (patch.rules_required !== undefined && next.rules)
            next.rules = { ...next.rules, required: patch.rules_required };
          return next;
        },
      );
      // Marked 18+ (GEL-264) it leaves the directory, and stays out when the
      // mark goes.
      if (patch.adult)
        client.setQueryData<ListingSettings>(
          serverKeys.listingSettings(stamp.userId, stamp.generation, serverId),
          (listing) => listing && { ...listing, listed: false },
        );
      const shown = snapshot(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap, shown };
    },
    onError: (error, _patch, ctx) => {
      if (!stampHolds(ctx)) return;
      if (!restore(client, ctx, serverId)) resync.current = true;
      notifyError(error, translate(servers, "error.serverNotSaved"));
    },
    onSuccess: (server, _patch, ctx) => {
      if (!stampHolds(ctx)) return;
      if (lastInFlight())
        mergeServer(client, ctx.userId, ctx.generation, server);
    },
    onSettled: (_data, _error, patch, ctx) => {
      if (!stampHolds(ctx)) return;
      const failed = lastInFlight() && resync.current;
      if (failed) resync.current = false;
      if (patch.adult !== undefined)
        refetchListingSettings(client, ctx.userId, ctx.generation, serverId);
      settleBurst(client, ctx, serverId, failed);
    },
  });
}

export type ServerPicturePart = "icon" | "banner";

const PICTURE_CALLS = {
  icon: { set: remote.uploadServerIcon, clear: remote.removeServerIcon },
  banner: { set: remote.uploadServerBanner, clear: remote.removeServerBanner },
};

/**
 * Sets (`Blob`, rendered at `SERVER_ICON_TARGET` or `BANNER_TARGET`) or
 * removes (`null`) the server's icon or banner. Not optimistic: the new URL
 * only exists once the server stored the file.
 */
export function useServerPicture(serverId: string, part: ServerPicturePart) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (image: Blob | null) => {
      const stamp = takeStamp();
      const server = image
        ? await PICTURE_CALLS[part].set(serverId, image)
        : await PICTURE_CALLS[part].clear(serverId);
      return { server, stamp };
    },
    onSuccess: ({ server, stamp }) => {
      if (stamp && stampHolds(stamp))
        mergeServer(client, stamp.userId, stamp.generation, server);
    },
  });
}

/** The server's bots (GEL-292). Read again each time the section shows them:
 * the gateway tells of their member rows, not of a token's use. */
export function useBots(serverId: string) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.bots(userId, generation, serverId),
    queryFn: ({ signal }) => remote.listBots(serverId, signal),
    enabled: userId.length > 0,
    staleTime: STALE_MS,
    refetchOnMount: "always",
  });
}

/** One change of the server's bots. The list is read again after it; the
 * member list follows by the server's event. */
export function useBotChange<Input, Answer>(
  serverId: string,
  change: (input: Input) => Promise<Answer>,
) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: change,
    onMutate: () => takeStamp(),
    onSettled: (_answer, _error, _input, stamp) => {
      if (!stamp || !stampHolds(stamp)) return;
      refreshAudit(client, stamp, serverId);
      void client.invalidateQueries({
        queryKey: serverKeys.bots(stamp.userId, stamp.generation, serverId),
      });
    },
  });
}

/** The webhooks of the server's channels (GEL-337). No event tells of them:
 * read again each time a list shows them. */
export function useWebhooks(serverId: string) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.webhooks(userId, generation, serverId),
    queryFn: ({ signal }) => remote.listWebhooks(serverId, signal),
    enabled: userId.length > 0,
    staleTime: STALE_MS,
    refetchOnMount: "always",
  });
}

/** One change of the server's webhooks. The list is read again after it. */
export function useWebhookChange<Input, Answer>(
  serverId: string,
  change: (input: Input) => Promise<Answer>,
) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: change,
    onMutate: () => takeStamp(),
    onSettled: (_answer, _error, _input, stamp) => {
      if (!stamp || !stampHolds(stamp)) return;
      refreshAudit(client, stamp, serverId);
      return client.invalidateQueries({
        queryKey: serverKeys.webhooks(stamp.userId, stamp.generation, serverId),
      });
    },
  });
}

export type ServerEmojiChange =
  | { kind: "add"; name: string; image: Blob }
  | { kind: "rename"; id: string; name: string }
  | { kind: "delete"; id: string };

/** Adds, renames or deletes one of the server's own emoji (GEL-349). The
 * others learn of it by the server's event; here it shows with the answer. */
export function useChangeServerEmoji(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (change: ServerEmojiChange) => {
      const stamp = takeStamp();
      switch (change.kind) {
        case "add": {
          const { name, image } = change;
          const emoji = await remote.addServerEmoji(serverId, name, image);
          return { emoji, stamp };
        }
        case "rename": {
          const { id, name } = change;
          const emoji = await remote.renameServerEmoji(serverId, id, name);
          return { emoji, stamp };
        }
        case "delete":
          await remote.deleteServerEmoji(serverId, change.id);
          return { emoji: null, stamp };
      }
    },
    onSuccess: ({ emoji, stamp }, change) => {
      if (!stamp || !stampHolds(stamp)) return;
      const id = change.kind === "add" ? emoji?.id : change.id;
      refreshAudit(client, stamp, serverId);
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => ({
          ...detail,
          emoji: [
            ...detail.emoji.filter((other) => other.id !== id),
            ...(emoji ? [emoji] : []),
          ].sort((a, b) =>
            a.name.toLowerCase() < b.name.toLowerCase() ? -1 : 1,
          ),
        }),
      );
    },
  });
}

/** Deletes and leaves of servers share this key, so the list is read again
 * only once none of them is in flight. */
const removeServerKey = ["servers", "remove"];
const resyncServerList = new Set<string>();

/**
 * A delete or leave that failed: the server's row goes back into the list.
 * While it was out, events had nothing to patch: its detail shows the
 * snapshot again at once and is read anew, and the list is read again once
 * no other delete or leave is in flight, which an earlier read could undo.
 */
function undoRemoveServer(
  client: QueryClient,
  ctx: { userId: string; generation: number; snap: Snapshot },
  serverId: string,
  error: unknown,
): void {
  if (targetGone(error)) return;
  const { userId, generation, snap } = ctx;
  const before = snap.list;
  const row = before?.find((s) => s.id === serverId);
  if (before && row)
    patchList(client, userId, generation, (list) =>
      putBack(list, before, row, byId),
    );
  const key = serverKeys.detail(userId, generation, serverId);
  if (snap.detail && client.getQueryData(key) === undefined) {
    client.setQueryData(key, snap.detail);
    void client.invalidateQueries({ queryKey: key });
  }
  resyncServerList.add(`${userId}/${generation}`);
}

function settleRemoveServer(
  client: QueryClient,
  ctx: { userId: string; generation: number },
): void {
  const id = `${ctx.userId}/${ctx.generation}`;
  if (
    client.isMutating({ mutationKey: removeServerKey }) > 1 ||
    !resyncServerList.delete(id)
  )
    return;
  void client.invalidateQueries({
    queryKey: serverKeys.list(ctx.userId, ctx.generation),
  });
}

export function deleteServerOptions(client: QueryClient) {
  return mutationOptions({
    mutationKey: removeServerKey,
    mutationFn: (serverId: string) => remote.deleteServer(serverId),
    onMutate: (serverId) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      removeServer(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap };
    },
    onError: (error, serverId, ctx) => {
      if (!stampHolds(ctx)) return;
      undoRemoveServer(client, ctx, serverId, error);
      notifyError(error, translate(servers, "error.serverNotDeleted"));
    },
    onSettled: (_data, _error, _serverId, ctx) => {
      if (stampHolds(ctx)) settleRemoveServer(client, ctx);
    },
  });
}

export function useDeleteServer() {
  const client = useQueryClient();
  return useMutation(deleteServerOptions(client));
}

export function leaveServerOptions(client: QueryClient) {
  return mutationOptions({
    mutationKey: removeServerKey,
    mutationFn: (serverId: string) => remote.leaveServer(serverId),
    onMutate: (serverId) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      removeServer(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap };
    },
    onError: (error, serverId, ctx) => {
      if (!stampHolds(ctx)) return;
      undoRemoveServer(client, ctx, serverId, error);
      notifyError(error, translate(servers, "error.serverNotLeft"));
    },
    onSettled: (_data, _error, _serverId, ctx) => {
      if (stampHolds(ctx)) settleRemoveServer(client, ctx);
    },
  });
}

export function useLeaveServer() {
  const client = useQueryClient();
  return useMutation(leaveServerOptions(client));
}

/**
 * An operator blocked the server: it stays in the list, marked, and its
 * cached details go, so the next read meets `server_blocked`.
 */
export function markServerBlocked(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): void {
  patchList(client, userId, generation, (servers) =>
    servers.map((s) => (s.id === serverId ? { ...s, blocked: true } : s)),
  );
  removeServer(client, userId, generation, serverId, { keepList: true });
}

/**
 * Called when a read comes back 404: the server is gone for this user.
 * `keepDetail` leaves the (failed) detail query alone while a component
 * still observes it; removing it would trigger an immediate refetch.
 */
export function forgetServer(
  client: QueryClient,
  userId: string,
  serverId: string,
  options: { keepDetail?: boolean } = {},
): void {
  removeServer(client, userId, scopeGeneration(), serverId, options);
}

// ---------------------------------------------------------------------------
// Categories

export function useCreateCategory(serverId: string) {
  const client = useQueryClient();
  return useMutation(createCategoryOptions(client, serverId));
}

export function createCategoryOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (input: CreateCategoryInput) =>
      remote.createCategory(serverId, { ...input, name: input.name.trim() }),
    onMutate: (input) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const tmp = tmpId();
      const pending: Category = patchCategory(
        {
          id: tmp,
          server_id: serverId,
          name: "",
          created_at: now(),
          limited: false,
          role_ids: [],
          send_limited: false,
          send_role_ids: [],
        },
        input,
      );
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => ({
          ...detail,
          categories: [...detail.categories, pending],
        }),
      );
      return { ...stamp, tmp };
    },
    onSuccess: (category, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      settleCreated(client, ctx, serverId, "categories", category);
    },
    onError: (error, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
        ...detail,
        categories: replaceRow(detail.categories, ctx.tmp, null),
      }));
      // Read the roles again, so the dialog offers only those that exist.
      if (staleRoles(error))
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.categoryNotCreated"));
    },
  });
}

/** A category as the PATCH will leave it, by the rules of a channel's
 * lists without single members. */
function patchCategory(c: Category, patch: UpdateCategoryInput): Category {
  const { limited, role_ids, send_limited, send_role_ids } = {
    ...c,
    ...patchAccess(c, c, patch),
  };
  return {
    ...c,
    name: patch.name?.trim() ?? c.name,
    starter_key: patch.starter_key ?? c.starter_key,
    limited,
    role_ids,
    send_limited,
    send_role_ids,
  };
}

/** A channel given the category's role lists by "Auch auf … übertragen":
 * exactly them, so its single members go (GEL-99). */
const alignChannel = (ch: Channel, category: Category): Channel => ({
  ...ch,
  limited: category.limited,
  role_ids: category.role_ids,
  member_ids: [],
  send_limited: category.send_limited,
  send_role_ids: category.send_role_ids,
});

/**
 * Saves the category dialog (GEL-95): the PATCH when a field changed, then
 * `channelIds` take the category's role lists. A failed rename puts the
 * old name back; a failure that touched a role list reads the server again,
 * since either step may have been saved.
 */
export function updateCategoryOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: async ({
      id,
      patch,
      channelIds = [],
    }: {
      id: string;
      patch: UpdateCategoryInput;
      channelIds?: string[];
    }) => {
      const saved =
        Object.keys(patch).length > 0
          ? await remote.updateCategory(id, {
              ...patch,
              name: patch.name?.trim(),
            })
          : null;
      if (channelIds.length > 0)
        await remote.applyCategoryAccess(id, channelIds);
      return saved;
    },
    onMutate: ({ id, patch, channelIds = [] }) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      const ours = new Set(channelIds);
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => {
          const was = detail.categories.find((c) => c.id === id);
          const next = was ? patchCategory(was, patch) : null;
          return {
            ...detail,
            categories: detail.categories.map((c) =>
              c.id === id && next ? next : c,
            ),
            channels: detail.channels.map((ch) =>
              ours.has(ch.id) && next ? alignChannel(ch, next) : ch,
            ),
          };
        },
      );
      return { ...stamp, snap };
    },
    onError: (error, { id, patch, channelIds = [] }, ctx) => {
      if (!stampHolds(ctx)) return;
      // The old name comes back unless a later rename replaced ours.
      const was = ctx.snap.detail?.categories.find((c) => c.id === id);
      const name = patch.name?.trim();
      if (was && name !== undefined)
        patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
          ...detail,
          categories: detail.categories.map((c) =>
            c.id === id && c.name === name
              ? { ...c, name: was.name, starter_key: was.starter_key }
              : c,
          ),
        }));
      if (
        patch.role_ids !== undefined ||
        patch.send_role_ids !== undefined ||
        channelIds.length > 0
      )
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.categoryNotSaved"));
    },
    onSuccess: (category, _vars, ctx) => {
      if (!stampHolds(ctx) || !category) return;
      patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
        ...detail,
        categories: detail.categories.map((c) =>
          c.id === category.id ? category : c,
        ),
      }));
    },
  });
}

export function useUpdateCategory(serverId: string) {
  const client = useQueryClient();
  return useMutation(updateCategoryOptions(client, serverId));
}

/** Channels stay, uncategorised — exactly what the foreign key does. */
const withoutCategory =
  (id: string) =>
  (detail: ServerDetail): ServerDetail => ({
    ...detail,
    categories: detail.categories.filter((c) => c.id !== id),
    channels: detail.channels.map((ch) =>
      ch.category_id === id ? { ...ch, category_id: null } : ch,
    ),
  });

export function deleteCategoryOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (id: string) => remote.deleteCategory(id),
    onMutate: (id) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        withoutCategory(id),
      );
      return { ...stamp, snap };
    },
    onSuccess: (_data, id, ctx) => {
      if (!stampHolds(ctx)) return;
      settleDeleted(client, ctx, serverId, withoutCategory(id));
    },
    onError: (error, id, ctx) => {
      if (!stampHolds(ctx)) return;
      const before = ctx.snap.detail;
      const was = before?.categories.find((c) => c.id === id);
      if (before && was && !targetGone(error)) {
        // Only the channels we uncategorised and nobody moved since go back.
        const ours = new Set(
          before.channels.filter((ch) => ch.category_id === id).map(byId),
        );
        patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
          ...detail,
          categories: putBack(detail.categories, before.categories, was, byId),
          channels: detail.channels.map((ch) =>
            ours.has(ch.id) && ch.category_id === null
              ? { ...ch, category_id: id }
              : ch,
          ),
        }));
      }
      notifyError(error, translate(servers, "error.categoryNotDeleted"));
    },
  });
}

export function useDeleteCategory(serverId: string) {
  const client = useQueryClient();
  return useMutation(deleteCategoryOptions(client, serverId));
}

// ---------------------------------------------------------------------------
// Channels

/** Creates the channel, then saves the voice settings that creating one does
 * not take. If only those fail, the channel is there without them. */
async function createWithSettings(
  serverId: string,
  input: CreateChannelInput,
): Promise<Channel> {
  const stamp = takeStamp();
  const created = await remote.createChannel(serverId, input);
  const { user_limit = null, audio_quality = "standard" } = input;
  if (user_limit === null && audio_quality === "standard") return created;
  if (!stampHolds(stamp)) return created;
  try {
    return await remote.updateChannel(created.id, {
      user_limit,
      audio_quality,
    });
  } catch (error) {
    if (stampHolds(stamp))
      notifyError(error, translate(servers, "error.channelNotSaved"));
    return created;
  }
}

export function createChannelOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (input: CreateChannelInput) =>
      createWithSettings(serverId, input),
    onMutate: (input) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const tmp = tmpId();
      const open: Channel = {
        id: tmp,
        server_id: serverId,
        category_id: input.category_id,
        name: storedName(input.name, input.kind),
        kind: input.kind,
        created_at: now(),
        limited: false,
        role_ids: [],
        user_limit: input.user_limit ?? null,
        audio_quality: input.audio_quality ?? "standard",
        topic: input.topic || null,
        content_warning: input.content_warning || null,
        member_ids: [],
        send_limited: false,
        send_role_ids: [],
      };
      const pending = { ...open, ...patchAccess(open, open, input) };
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => ({
          ...detail,
          channels: [...detail.channels, pending],
        }),
      );
      return { ...stamp, tmp };
    },
    onSuccess: (channel, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      settleCreated(client, ctx, serverId, "channels", channel);
    },
    onError: (error, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
        ...detail,
        channels: replaceRow(detail.channels, ctx.tmp, null),
      }));
      if (isMalformedAnswer(error)) {
        // It may have been created: show the server as it is.
        refetchServer(client, ctx.userId, ctx.generation, serverId);
        notifyError(error);
        return;
      }
      // Read the roles again, so the dialog offers only those that exist.
      if (staleRoles(error))
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.channelNotCreated"));
    },
  });
}

export function useCreateChannel(serverId: string) {
  const client = useQueryClient();
  return useMutation(createChannelOptions(client, serverId));
}

/** A channel as the PATCH will leave it. */
function patchChannel(ch: Channel, patch: UpdateChannelInput): Channel {
  const next = { ...ch };
  if (patch.name !== undefined) next.name = storedName(patch.name, ch.kind);
  if (patch.starter_key !== undefined) next.starter_key = patch.starter_key;
  if (patch.category_id !== undefined) next.category_id = patch.category_id;
  if (patch.user_limit !== undefined) next.user_limit = patch.user_limit;
  if (patch.audio_quality !== undefined)
    next.audio_quality = patch.audio_quality;
  if (patch.topic !== undefined) next.topic = patch.topic || null;
  if (patch.content_warning !== undefined)
    next.content_warning = patch.content_warning || null;
  return { ...next, ...patchAccess(ch, ch, patch) };
}

/** Who sees, writes or speaks as the server will store it: a list one of
 * whose fields is given takes the given ones and keeps the others, and
 * without its flag is limited when it holds roles or members (GEL-99). */
function patchAccess(
  see: Pick<Channel, "limited" | "role_ids" | "member_ids">,
  talk: Pick<Channel, "send_limited" | "send_role_ids">,
  patch: UpdateChannelInput,
): Partial<Channel> {
  const next: Partial<Channel> = {};
  if (
    patch.limited !== undefined ||
    patch.role_ids !== undefined ||
    patch.member_ids !== undefined
  ) {
    const role_ids = patch.role_ids ?? see.role_ids;
    const member_ids = patch.member_ids ?? see.member_ids ?? [];
    next.limited =
      patch.limited ?? (role_ids.length > 0 || member_ids.length > 0);
    next.role_ids = next.limited ? role_ids : [];
    next.member_ids = next.limited ? member_ids : [];
  }
  if (patch.send_limited !== undefined || patch.send_role_ids !== undefined) {
    const send_role_ids = patch.send_role_ids ?? talk.send_role_ids ?? [];
    next.send_limited = patch.send_limited ?? send_role_ids.length > 0;
    next.send_role_ids = next.send_limited ? send_role_ids : [];
  }
  return next;
}

const sameIds = (a: readonly string[], b: readonly string[]) =>
  a.length === b.length && a.every((id, i) => id === b[i]);

/** A failed PATCH: each field it set goes back to `was`, unless something
 * later (another edit, an event) has replaced the value it wrote. */
function unpatchChannel(
  ch: Channel,
  was: Channel,
  patch: UpdateChannelInput,
): Channel {
  const ours = patchChannel(was, patch);
  const next = { ...ch };
  if (patch.name !== undefined && ch.name === ours.name) {
    next.name = was.name;
    next.starter_key = was.starter_key;
  }
  if (patch.category_id !== undefined && ch.category_id === ours.category_id)
    next.category_id = was.category_id;
  if (patch.user_limit !== undefined && ch.user_limit === ours.user_limit)
    next.user_limit = was.user_limit;
  if (
    patch.audio_quality !== undefined &&
    ch.audio_quality === ours.audio_quality
  )
    next.audio_quality = was.audio_quality;
  if (patch.topic !== undefined && ch.topic === ours.topic)
    next.topic = was.topic;
  if (
    patch.content_warning !== undefined &&
    ch.content_warning === ours.content_warning
  )
    next.content_warning = was.content_warning;
  if (
    (patch.limited !== undefined ||
      patch.role_ids !== undefined ||
      patch.member_ids !== undefined) &&
    ch.limited === ours.limited &&
    sameIds(ch.role_ids, ours.role_ids) &&
    sameIds(ch.member_ids ?? [], ours.member_ids ?? [])
  ) {
    next.limited = was.limited;
    next.role_ids = was.role_ids;
    next.member_ids = was.member_ids;
  }
  if (
    (patch.send_limited !== undefined || patch.send_role_ids !== undefined) &&
    ch.send_limited === ours.send_limited &&
    sameIds(ch.send_role_ids ?? [], ours.send_role_ids ?? [])
  ) {
    next.send_limited = was.send_limited;
    next.send_role_ids = was.send_role_ids;
  }
  return next;
}

export function updateChannelOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: ({ id, patch }: { id: string; patch: UpdateChannelInput }) =>
      remote.updateChannel(id, patch),
    onMutate: ({ id, patch }) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => {
          const was = detail.channels.find((ch) => ch.id === id);
          const next = {
            ...detail,
            channels: detail.channels.map((ch) =>
              ch.id === id ? patchChannel(ch, patch) : ch,
            ),
          };
          return patch.category_id === undefined ||
            patch.category_id === was?.category_id
            ? next
            : withChannelLast(next, id);
        },
      );
      return { ...stamp, snap };
    },
    onError: (error, { id, patch }, ctx) => {
      if (!stampHolds(ctx)) return;
      const before = ctx.snap.detail?.channels;
      const was = before?.find((ch) => ch.id === id);
      if (before && was)
        patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => {
          const ours = detail.channels.find((ch) => ch.id === id);
          if (!ours) return detail;
          const old = unpatchChannel(ours, was, patch);
          return {
            ...detail,
            channels:
              ours.category_id === old.category_id
                ? detail.channels.map((ch) => (ch.id === id ? old : ch))
                : putBack(
                    detail.channels.filter((ch) => ch.id !== id),
                    before,
                    old,
                    byId,
                  ),
          };
        });
      if (staleRoles(error))
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.channelNotSaved"));
    },
    onSuccess: (channel, { patch }, ctx) => {
      if (!stampHolds(ctx)) return;
      patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
        ...detail,
        channels: detail.channels.map((ch) =>
          ch.id === channel.id ? channel : ch,
        ),
      }));
      // Whether its notice stands before the user again comes with the
      // server.
      if (patch.content_warning !== undefined)
        refetchServer(client, ctx.userId, ctx.generation, serverId);
    },
  });
}

export function useUpdateChannel(serverId: string) {
  const client = useQueryClient();
  return useMutation(updateChannelOptions(client, serverId));
}

const moveKey = (userId: string, serverId: string) => [
  "servers",
  "moves",
  userId,
  serverId,
];

/**
 * Writes a move that `useMoveInList` shows already. Moves in a row are
 * written one after another, and the server is read again after the last.
 */
export function moveInListOptions(
  client: QueryClient,
  userId: string,
  serverId: string,
) {
  const mutationKey = moveKey(userId, serverId);
  const detailOf = (stamp: { userId: string; generation: number }) =>
    serverKeys.detail(stamp.userId, stamp.generation, serverId);
  return mutationOptions({
    mutationKey,
    scope: { id: mutationKey.join("/") },
    mutationFn: ({ move }: { move: ListMove; before: ServerDetail }) =>
      move.kind === "channel"
        ? remote.moveChannel(move.id, move.to)
        : remote.moveCategory(move.id, move.after),
    onMutate: async () => {
      const stamp = takeStamp();
      if (!stamp) return undefined;
      const queryKey = detailOf(stamp);
      // A read under way holds the order from before.
      await client.cancelQueries({ queryKey, exact: true });
      return { ...stamp, shown: client.getQueryData<ServerDetail>(queryKey) };
    },
    onError: (error, { before }, ctx) => {
      if (!stampHolds(ctx)) return;
      const queryKey = detailOf(ctx);
      // Only while nothing newer is shown; the read that follows settles
      // the rest.
      if (ctx.shown && client.getQueryData(queryKey) === ctx.shown)
        client.setQueryData(queryKey, before);
      notifyError(error, translate(servers, "error.notMoved"));
    },
    onSettled: (_data, _error, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      deferredAccess.add(`${ctx.userId}/${serverId}`);
      if (takeDeferredAccess(client, ctx.userId, serverId))
        refetchServer(client, ctx.userId, ctx.generation, serverId);
    },
  });
}

/** Moves channels and categories (GEL-174), shown at once. `next` picks the
 * move from the newest order: a held key is faster than the page. */
export function useMoveInList(serverId: string) {
  const client = useQueryClient();
  const userId = useUserId();
  const lens = usePreviewLens();
  const { mutate } = useMutation(moveInListOptions(client, userId, serverId));
  return (
    next: (server: ServerDetail) => ListMove | null,
  ): { move: ListMove; server: ServerDetail } | null => {
    const queryKey = serverKeys.detail(userId, scopeGeneration(), serverId);
    const before = client.getQueryData<ServerDetail>(queryKey);
    const move = before && next(lens(before));
    if (!move) return null;
    const after = withMove(before, move);
    client.setQueryData(queryKey, after);
    mutate({ move, before });
    return { move, server: lens(after) };
  };
}

const withoutChannel =
  (id: string) =>
  (detail: ServerDetail): ServerDetail => ({
    ...detail,
    channels: detail.channels.filter((ch) => ch.id !== id),
  });

export function deleteChannelOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (id: string) => remote.deleteChannel(id),
    onMutate: (id) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        withoutChannel(id),
      );
      return { ...stamp, snap };
    },
    onSuccess: (_data, id, ctx) => {
      if (!stampHolds(ctx)) return;
      settleDeleted(client, ctx, serverId, withoutChannel(id));
    },
    onError: (error, id, ctx) => {
      if (!stampHolds(ctx)) return;
      const before = ctx.snap.detail;
      const was = before?.channels.find((ch) => ch.id === id);
      if (before && was && !targetGone(error))
        patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
          ...detail,
          channels: putBack(detail.channels, before.channels, was, byId),
        }));
      notifyError(error, translate(servers, "error.channelNotDeleted"));
    },
  });
}

export function useDeleteChannel(serverId: string) {
  const client = useQueryClient();
  return useMutation(deleteChannelOptions(client, serverId));
}

// ---------------------------------------------------------------------------
// Invites

export function useCreateInvite(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: CreateInviteInput) =>
      remote.createInvite(serverId, input),
    onMutate: () => takeStamp(),
    onSuccess: (invite, _input, stamp) => {
      if (!stampHolds(stamp)) return;
      client.setQueryData<Invite[]>(
        serverKeys.invites(stamp.userId, stamp.generation, serverId),
        (current) => (current ? [invite, ...current] : current),
      );
    },
  });
}

export function revokeInviteOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (code: string) => remote.revokeInvite(code),
    onMutate: (code) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const previous = client.getQueryData<Invite[]>(
        serverKeys.invites(stamp.userId, stamp.generation, serverId),
      );
      client.setQueryData<Invite[]>(
        serverKeys.invites(stamp.userId, stamp.generation, serverId),
        (current) => current?.filter((invite) => invite.code !== code),
      );
      return { ...stamp, previous };
    },
    onError: (error, code, ctx) => {
      if (!stampHolds(ctx)) return;
      undoRemoval(
        client,
        serverKeys.invites(ctx.userId, ctx.generation, serverId),
        ctx.previous,
        code,
        (invite) => invite.code,
        error,
      );
      notifyError(error, translate(servers, "error.inviteNotRevoked"));
    },
  });
}

export function useRevokeInvite(serverId: string) {
  const client = useQueryClient();
  return useMutation(revokeInviteOptions(client, serverId));
}

/** Revokes every usable invite link of the server, read afresh (GEL-121),
 * and answers how many there were. A link gone in the meantime counts as
 * revoked. */
export function useRevokeAllInvites(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async () => {
      const invites = await remote.listInvites(serverId);
      for (const { code } of invites)
        await remote.revokeInvite(code).catch((error: unknown) => {
          if (!(error instanceof ApiError && error.code === "not_found"))
            throw error;
        });
      return invites.length;
    },
    onMutate: () => takeStamp(),
    onSettled: (_count, error, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      void client.invalidateQueries({
        queryKey: serverKeys.invites(ctx.userId, ctx.generation, serverId),
      });
      if (error)
        notifyError(error, translate(servers, "error.invitesNotRevoked"));
    },
  });
}

function dropMember(
  client: QueryClient,
  ownerId: string,
  generation: number,
  serverId: string,
  memberId: string,
): void {
  patchDetail(client, ownerId, generation, serverId, (detail) => ({
    ...detail,
    members: detail.members.filter((member) => member.user_id !== memberId),
  }));
}

/** Another tab / WS: this user left or was removed. */
export function applyMemberRemoved(
  client: QueryClient,
  ownerId: string,
  generation: number,
  serverId: string,
  removedUserId: string,
): "self" | "other" {
  if (ownerId === removedUserId) {
    removeServer(client, ownerId, generation, serverId, { keepDetail: true });
    return "self";
  }
  dropMember(client, ownerId, generation, serverId, removedUserId);
  return "other";
}

/**
 * Someone joined (#621): they enter the cached member list at its end, in
 * join order like the server lists them. A repeat of the event (a replay
 * after a gap) updates their row instead of adding it twice.
 */
export function applyMemberJoined(
  client: QueryClient,
  ownerId: string,
  generation: number,
  serverId: string,
  member: Member,
): void {
  patchDetail(client, ownerId, generation, serverId, (detail) => {
    const at = detail.members.findIndex(
      (listed) => listed.user_id === member.user_id,
    );
    if (at < 0) return { ...detail, members: [...detail.members, member] };
    const members = [...detail.members];
    members[at] = { ...members[at], ...member };
    return { ...detail, members };
  });
  // The event leaves out how they joined; a moderator's list reads it.
  void client.invalidateQueries({
    queryKey: serverKeys.memberJoins(ownerId, generation, serverId),
  });
}

/** A member changed their profile (GEL-278): their row in every cached
 * server shows it; role, roles and join date stay. */
export function applyMemberProfile(
  client: QueryClient,
  ownerId: string,
  generation: number,
  profile: ProfileChange,
): void {
  const theirs = (member: Member) => member.user_id === profile.user_id;
  for (const query of client.getQueryCache().findAll({
    queryKey: [...serverKeys.all(ownerId, generation), "detail"],
  })) {
    const detail = query.state.data as ServerDetail | undefined;
    if (!detail?.members.some(theirs)) continue;
    client.setQueryData<ServerDetail>(query.queryKey, {
      ...detail,
      members: detail.members.map((member) =>
        theirs(member) ? { ...member, ...profile } : member,
      ),
    });
  }
}

/** What a member shows in a server (GEL-91, GEL-94): their row there shows
 * it; the same again changes nothing. */
export function applyServerLook(
  client: QueryClient,
  ownerId: string,
  generation: number,
  serverId: string,
  memberId: string,
  look: Partial<ServerLook>,
): void {
  const differs = (member: Member) =>
    member.user_id === memberId &&
    (Object.keys(look) as (keyof ServerLook)[]).some(
      (part) => member[part] !== look[part],
    );
  patchDetail(client, ownerId, generation, serverId, (detail) =>
    detail.members.some(differs)
      ? {
          ...detail,
          members: detail.members.map((member) =>
            member.user_id === memberId ? { ...member, ...look } : member,
          ),
        }
      : detail,
  );
}

/** A channel was deleted (GEL-278): it is gone for everyone, so it leaves
 * the cached server before the server is read again. */
export function applyChannelDeleted(
  client: QueryClient,
  ownerId: string,
  generation: number,
  serverId: string,
  channelId: string,
): void {
  const key = serverKeys.detail(ownerId, generation, serverId);
  const detail = client.getQueryData<ServerDetail>(key);
  if (detail?.channels.some((channel) => channel.id === channelId))
    client.setQueryData(key, withoutChannel(channelId)(detail));
}

/** A kick or ban that failed: the member goes back into the list, unless
 * they had left already. */
function undoDropMember(
  client: QueryClient,
  ctx: { userId: string; generation: number; snap: Snapshot },
  serverId: string,
  memberId: string,
  error: unknown,
): void {
  const before = ctx.snap.detail?.members;
  const was = before?.find((member) => member.user_id === memberId);
  if (!before || !was || targetGone(error)) return;
  patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
    ...detail,
    members: putBack(detail.members, before, was, (m) => m.user_id),
  }));
}

export function kickMemberOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (removal: remote.Removal) =>
      remote.kickMember(serverId, removal),
    onMutate: ({ memberId }) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      dropMember(client, stamp.userId, stamp.generation, serverId, memberId);
      return { ...stamp, snap };
    },
    onError: (error, { memberId }, ctx) => {
      if (!stampHolds(ctx)) return;
      undoDropMember(client, ctx, serverId, memberId, error);
      notifyError(error, translate(servers, "error.memberNotKicked"));
    },
    onSuccess: (_data, { memberId }, ctx) => {
      if (!stampHolds(ctx)) return;
      announceRemoval(ctx, memberId, "member.kicked");
      refreshAudit(client, ctx, serverId);
    },
  });
}

/** "{name} was removed" in the polite toast region, so a screen reader
 * hears what the vanished row shows (GEL-126). The name comes from the
 * list as it was before the row was dropped. */
function announceRemoval(
  ctx: { snap: Snapshot },
  memberId: string,
  key: "member.kicked" | "member.banned",
): void {
  const name = ctx.snap.detail?.members.find(
    (member) => member.user_id === memberId,
  )?.name;
  if (name) notify(translate(servers, key, { name }));
}

export function useKickMember(serverId: string) {
  const client = useQueryClient();
  return useMutation(kickMemberOptions(client, serverId));
}

export function banMemberOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (ban: remote.BanInput) => remote.banMember(serverId, ban),
    onMutate: ({ memberId }) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      dropMember(client, stamp.userId, stamp.generation, serverId, memberId);
      return { ...stamp, snap };
    },
    onError: (error, { memberId }, ctx) => {
      if (!stampHolds(ctx)) return;
      undoDropMember(client, ctx, serverId, memberId, error);
      notifyError(error, translate(servers, "error.memberNotBanned"));
    },
    onSuccess: (_data, { memberId }, ctx) => {
      if (!stampHolds(ctx)) return;
      announceRemoval(ctx, memberId, "member.banned");
      void client.invalidateQueries({
        queryKey: serverKeys.bans(ctx.userId, ctx.generation, serverId),
      });
      refreshAudit(client, ctx, serverId);
    },
  });
}

export function useBanMember(serverId: string) {
  const client = useQueryClient();
  return useMutation(banMemberOptions(client, serverId));
}

/** Writes a member's timeout as the server answered it (GEL-113): its end,
 * or `null` once lifted. Answers the member's name, for the toast. */
function setMemberTimeout(
  client: QueryClient,
  ctx: { userId: string; generation: number },
  serverId: string,
  memberId: string,
  until: string | null,
): string | undefined {
  patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
    ...detail,
    members: detail.members.map((member) =>
      member.user_id === memberId
        ? { ...member, timeout_until: until }
        : member,
    ),
  }));
  return client
    .getQueryData<ServerDetail>(
      serverKeys.detail(ctx.userId, ctx.generation, serverId),
    )
    ?.members.find((member) => member.user_id === memberId)?.name;
}

/** Gives a member a timeout, or a new end for the one running. */
export function useTimeoutMember(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (timeout: remote.Timeout) =>
      remote.timeoutMember(serverId, timeout),
    onMutate: () => takeStamp(),
    onSuccess: ({ timeout_until }, { memberId }, ctx) => {
      if (!stampHolds(ctx)) return;
      const name = setMemberTimeout(
        client,
        ctx,
        serverId,
        memberId,
        timeout_until,
      );
      if (name)
        notify(
          translate(servers, "member.timedOut", {
            name,
            time: formatUntil(timeout_until),
          }),
        );
      refreshAudit(client, ctx, serverId);
    },
    onError: (error, _timeout, ctx) => {
      if (!stampHolds(ctx)) return;
      notifyError(error, translate(servers, "error.timeoutNotGiven"));
    },
  });
}

/** Members a bulk ban or kick took out (GEL-121) leave the cached list;
 * the refused stay, the caller names them. */
function dropMembers(
  client: QueryClient,
  ctx: { userId: string; generation: number },
  serverId: string,
  gone: readonly string[],
): void {
  const ids = new Set(gone);
  patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
    ...detail,
    members: detail.members.filter((member) => !ids.has(member.user_id)),
  }));
  refreshAudit(client, ctx, serverId);
}

export function useBanMembers(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: remote.BulkBanInput) =>
      remote.banMembers(serverId, input),
    onMutate: () => takeStamp(),
    onSuccess: ({ banned }, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      dropMembers(client, ctx, serverId, banned);
      void client.invalidateQueries({
        queryKey: serverKeys.bans(ctx.userId, ctx.generation, serverId),
      });
    },
    onError: (error, _input, ctx) => {
      if (stampHolds(ctx))
        notifyError(error, translate(servers, "error.membersNotBanned"));
    },
  });
}

export function useLiftTimeout(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (memberId: string) => remote.liftTimeout(serverId, memberId),
    onMutate: () => takeStamp(),
    onSuccess: (_data, memberId, ctx) => {
      if (!stampHolds(ctx)) return;
      const name = setMemberTimeout(client, ctx, serverId, memberId, null);
      if (name) notify(translate(servers, "member.timeoutLifted", { name }));
      refreshAudit(client, ctx, serverId);
    },
    onError: (error, _memberId, ctx) => {
      if (!stampHolds(ctx)) return;
      notifyError(error, translate(servers, "error.timeoutNotLifted"));
    },
  });
}

/** Saves a part of the user's own server profile (GEL-91, GEL-94); their
 * row and their card there show what the server kept. A failure is the
 * caller's to show. */
export function useSaveServerProfile(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (save: () => Promise<ServerProfile>) => save(),
    onMutate: () => takeStamp(),
    onSuccess: (profile, _save, ctx) => {
      if (!stampHolds(ctx)) return;
      const { userId, generation } = ctx;
      applyServerLook(client, userId, generation, serverId, userId, {
        nickname: profile.nickname,
        server_avatar_url: profile.avatar_url,
      });
      client.setQueryData<PublicProfile>(
        profileKeys.detail(userId, generation, userId, serverId),
        (card) => card && { ...card, server_profile: profile },
      );
    },
  });
}

/** Clears a member's nickname in the server (GEL-91). */
export function useResetNickname(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (memberId: string) => remote.resetNickname(serverId, memberId),
    onMutate: () => takeStamp(),
    onSuccess: (_data, memberId, ctx) => {
      if (!stampHolds(ctx)) return;
      applyServerLook(client, ctx.userId, ctx.generation, serverId, memberId, {
        nickname: null,
      });
      const name = client
        .getQueryData<ServerDetail>(
          serverKeys.detail(ctx.userId, ctx.generation, serverId),
        )
        ?.members.find((member) => member.user_id === memberId)?.name;
      if (name) notify(translate(servers, "member.nicknameReset", { name }));
      refreshAudit(client, ctx, serverId);
    },
    onError: (error, _memberId, ctx) => {
      if (stampHolds(ctx))
        notifyError(error, translate(servers, "error.nicknameNotReset"));
    },
  });
}

export function useKickMembers(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: remote.BulkRemoval) =>
      remote.kickMembers(serverId, input),
    onMutate: () => takeStamp(),
    onSuccess: ({ kicked }, _input, ctx) => {
      if (stampHolds(ctx)) dropMembers(client, ctx, serverId, kicked);
    },
    onError: (error, _input, ctx) => {
      if (stampHolds(ctx))
        notifyError(error, translate(servers, "error.membersNotKicked"));
    },
  });
}

/** How many members a prune would remove; read afresh each time the
 * dialog opens or its choice changes. */
export function usePrunableCount(
  serverId: string,
  input: remote.PruneInput,
  enabled: boolean,
) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: [
      ...serverKeys.prunable(userId, generation, serverId),
      input.days,
      input.roles,
    ],
    queryFn: ({ signal }) => remote.countPrunable(serverId, input, signal),
    enabled: userId.length > 0 && enabled,
    staleTime: 0,
  });
}

export function usePruneMembers(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (input: remote.PruneInput) =>
      remote.pruneMembers(serverId, input),
    onMutate: () => takeStamp(),
    onSuccess: ({ count }, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      notify(translate(servers, "member.pruned", { count }));
      refetchServer(client, ctx.userId, ctx.generation, serverId);
      void client.invalidateQueries({
        queryKey: serverKeys.prunable(ctx.userId, ctx.generation, serverId),
      });
    },
    onError: (error, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      notifyError(error, translate(servers, "error.membersNotPruned"));
    },
  });
}

export function unbanMemberOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (memberId: string) => remote.unbanMember(serverId, memberId),
    onMutate: (memberId) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const previous = client.getQueryData<Ban[]>(
        serverKeys.bans(stamp.userId, stamp.generation, serverId),
      );
      client.setQueryData<Ban[]>(
        serverKeys.bans(stamp.userId, stamp.generation, serverId),
        (current) => current?.filter((ban) => ban.user_id !== memberId),
      );
      return { ...stamp, previous };
    },
    onError: (error, memberId, ctx) => {
      if (!stampHolds(ctx)) return;
      undoRemoval(
        client,
        serverKeys.bans(ctx.userId, ctx.generation, serverId),
        ctx.previous,
        memberId,
        (ban) => ban.user_id,
        error,
      );
      notifyError(error, translate(servers, "error.memberNotUnbanned"));
    },
    onSuccess: (_data, _memberId, ctx) => {
      if (stampHolds(ctx)) refreshAudit(client, ctx, serverId);
    },
  });
}

export function useUnbanMember(serverId: string) {
  const client = useQueryClient();
  return useMutation(unbanMemberOptions(client, serverId));
}

/** What an invite link leads to (its page, a card in chat): the server,
 * and whether the caller is in it. Not retried: a dead link says so at
 * once. */
export function useInvitePreview(code: string) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: serverKeys.invite(userId, generation, code),
    queryFn: ({ signal }) => remote.previewInvite(code, signal),
    enabled: userId.length > 0,
    staleTime: STALE_MS,
    retry: false,
  });
}

/** What an invite link leads to while nobody is signed in (GEL-123). No
 * account's data, so the key names none. */
export function usePublicInvitePreview(code: string) {
  return useQuery({
    queryKey: ["public", "invite", code],
    queryFn: ({ signal }) => remote.previewPublicInvite(code, signal),
    staleTime: STALE_MS,
    retry: false,
  });
}

export function useJoinInvite() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (code: string) => remote.joinInvite(code),
    onMutate: () => takeStamp(),
    onSuccess: (server, code, stamp) => {
      if (!stampHolds(stamp)) return;
      rememberJoinedServer(client, stamp, server);
      // Its other cards offer "Öffnen" now.
      client.setQueryData<InvitePreview>(
        serverKeys.invite(stamp.userId, stamp.generation, code),
        (current) => (current ? { ...current, member: true } : current),
      );
    },
    onError: (error, code, stamp) => {
      if (!stampHolds(stamp)) return;
      // Joined although the answer was rejected: the list shows it.
      if (isMalformedAnswer(error))
        void client.invalidateQueries({
          queryKey: serverKeys.list(stamp.userId, stamp.generation),
        });
      // The link leads to a request by now (GEL-153): the preview says what
      // to ask.
      if (error instanceof ApiError && error.code === "join_request_required")
        void client.invalidateQueries({
          queryKey: serverKeys.invite(stamp.userId, stamp.generation, code),
        });
    },
  });
}

/** A server just joined (by invite or from the directory) joins the list. */
export function rememberJoinedServer(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  server: Server,
): void {
  const { userId, generation } = stamp;
  patchList(client, userId, generation, (servers) =>
    servers.some((s) => s.id === server.id) ? servers : [...servers, server],
  );
  // Members and channels are not part of the join answer.
  void client.invalidateQueries({
    queryKey: serverKeys.detail(userId, generation, server.id),
  });
}

// ---------------------------------------------------------------------------
// Roles

/** The signed-in user's flags in a cached detail, as the server computes
 * them; `undefined` when they are not among its members. */
function ownPermissions(
  detail: ServerDetail,
  userId: string,
): Permission[] | undefined {
  const me = detail.members.find((member) => member.user_id === userId);
  return me ? effectivePermissions(me, detail) : undefined;
}

/**
 * Applies a role change to the cached detail and recomputes the caller's
 * own flags from it, in the detail and in the list row, so a page gated on
 * a right reacts before the answer comes back.
 */
function patchRoles(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
  update: (detail: ServerDetail) => ServerDetail,
): void {
  let permissions: Permission[] | undefined;
  patchDetail(client, userId, generation, serverId, (current) => {
    const detail = update(current);
    permissions = ownPermissions(detail, userId);
    return permissions ? { ...detail, permissions } : detail;
  });
  if (permissions) {
    const mine = permissions;
    patchList(client, userId, generation, (servers) =>
      servers.map((s) => (s.id === serverId ? { ...s, permissions: mine } : s)),
    );
  }
}

function byPosition(a: ServerRole, b: ServerRole): number {
  return a.position - b.position || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
}

/** Role ids in the order of the server's roles, as the API returns them. */
function inRoleOrder(detail: ServerDetail, ids: readonly string[]): string[] {
  const wanted = new Set(ids);
  return [...detail.roles]
    .sort(byPosition)
    .map((role) => role.id)
    .filter((id) => wanted.has(id));
}

/**
 * Role writes of one server overlap the way `useUpdateServer`'s do (switches
 * and checkboxes clicked in a row): each is applied at once, only the last
 * one in flight writes its answer back, and a failure inside a burst ends it
 * with a refetch instead of a rollback that would wipe the later clicks.
 * Every role write of a server shares the key, so a rename, a delete and an
 * assignment never roll each other back either.
 */
const resyncRoles = new Set<string>();

function roleBurst(client: QueryClient, userId: string, serverId: string) {
  const mutationKey = ["servers", "roles", userId, serverId];
  const id = `${userId}/${serverId}`;
  const last = () => client.isMutating({ mutationKey }) <= 1;
  return {
    mutationKey,
    last,
    /** On an error that could not be undone: the burst ends with a read. */
    resync(): void {
      resyncRoles.add(id);
    },
    /** On settle: true when the burst ended after a failure. */
    settled(): boolean {
      if (!last() || !resyncRoles.has(id)) return false;
      resyncRoles.delete(id);
      return true;
    },
  };
}

function refetchServer(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): void {
  void client.invalidateQueries({
    queryKey: serverKeys.detail(userId, generation, serverId),
  });
  void client.invalidateQueries({
    queryKey: serverKeys.list(userId, generation),
  });
  // Marked 18+ meanwhile, it left the directory (GEL-264).
  refetchListingSettings(client, userId, generation, serverId);
}

function refetchListingSettings(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): void {
  void client.invalidateQueries({
    queryKey: serverKeys.listingSettings(userId, generation, serverId),
  });
}

/** The API refused roles that no longer exist: another admin deleted one
 * before this client heard of it (GEL-135). */
function staleRoles(error: unknown): boolean {
  return (
    error instanceof ApiError &&
    error.code === "validation_failed" &&
    error.fields.role_ids === "invalid"
  );
}

/** The caller's role, server and order writes of a server still in flight. */
function writesInFlight(
  client: QueryClient,
  userId: string,
  serverId: string,
): number {
  return (
    client.isMutating({ mutationKey: ["servers", "roles", userId, serverId] }) +
    client.isMutating({
      mutationKey: ["servers", "update", userId, serverId],
    }) +
    client.isMutating({ mutationKey: moveKey(userId, serverId) })
  );
}

const deferredAccess = new Set<string>();

/**
 * The access-changed event (`{"k":"a"}`) reads the server and the list
 * again. Our own writes announce it too, so during a burst the refetch
 * could land between two PATCHes and the next click would build on it;
 * it waits until the burst has settled. An open channel that is gone sends
 * `ChannelPage` to the server's first channel.
 */
export function refetchOnAccessChange(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): void {
  if (writesInFlight(client, userId, serverId) > 0) {
    deferredAccess.add(`${userId}/${serverId}`);
    return;
  }
  refetchServer(client, userId, generation, serverId);
}

/** On settle of a burst write: true when an access change waited for the
 * last write of the server to end. */
function takeDeferredAccess(
  client: QueryClient,
  userId: string,
  serverId: string,
): boolean {
  const id = `${userId}/${serverId}`;
  if (!deferredAccess.has(id) || writesInFlight(client, userId, serverId) > 1)
    return false;
  deferredAccess.delete(id);
  return true;
}

/** The end of a burst write: refetch after a failure in the burst or an
 * access change that waited for it. */
function settleBurst(
  client: QueryClient,
  ctx: { userId: string; generation: number },
  serverId: string,
  failed: boolean,
): void {
  const deferred = takeDeferredAccess(client, ctx.userId, serverId);
  if (failed || deferred)
    refetchServer(client, ctx.userId, ctx.generation, serverId);
}

/** The caller's own flags may change with any role write. */
function refetchList(
  client: QueryClient,
  userId: string,
  generation: number,
): void {
  void client.invalidateQueries({
    queryKey: serverKeys.list(userId, generation),
  });
}

/** Adds a role after the others. It shows at once with a `tmp:` id that is
 * swapped for the real one; until then it cannot be edited or assigned. */
export function createRoleOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: (input: CreateRoleInput) => remote.createRole(serverId, input),
    onMutate: (input) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const tmp = tmpId();
      patchDetail(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => ({
          ...detail,
          roles: [
            ...detail.roles,
            {
              id: tmp,
              server_id: serverId,
              name: input.name.trim(),
              color: input.color,
              color2: null,
              icon: null,
              permissions: input.permissions ?? [],
              position:
                Math.max(-1, ...detail.roles.map((role) => role.position)) + 1,
              hoist: input.hoist ?? false,
              mentionable: input.mentionable ?? false,
              self_assignable: false,
              description: null,
              created_at: now(),
            },
          ],
        }),
      );
      return { ...stamp, tmp };
    },
    onSuccess: (role, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      settleCreated(client, ctx, serverId, "roles", role, patchRoles);
      refetchList(client, ctx.userId, ctx.generation);
    },
    onError: (error, _input, ctx) => {
      if (!stampHolds(ctx)) return;
      patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
        ...detail,
        roles: replaceRow(detail.roles, ctx.tmp, null),
      }));
      notifyError(error, translate(servers, "error.roleNotCreated"));
    },
  });
}

/** The detail with `copy`, the duplicate of role `sourceId`, ranked right
 * below it and in its channels; as it was when it holds the copy already. */
const withCopy =
  (sourceId: string, copy: ServerRole) =>
  (detail: ServerDetail): ServerDetail => {
    const source = detail.roles.find((role) => role.id === sourceId);
    if (!source || detail.roles.some((role) => role.id === copy.id))
      return detail;
    const next: ServerDetail = {
      ...detail,
      roles: [
        ...detail.roles.map((role) =>
          role.position > source.position
            ? { ...role, position: role.position + 1 }
            : role,
        ),
        { ...copy, position: source.position + 1 },
      ],
    };
    return {
      ...next,
      channels: detail.channels.map((channel) => {
        const sends = channel.send_role_ids ?? [];
        if (!channel.role_ids.includes(sourceId) && !sends.includes(sourceId))
          return channel;
        return {
          ...channel,
          role_ids: channel.role_ids.includes(sourceId)
            ? inRoleOrder(next, [...channel.role_ids, copy.id])
            : channel.role_ids,
          ...(sends.includes(sourceId)
            ? { send_role_ids: inRoleOrder(next, [...sends, copy.id]) }
            : {}),
        };
      }),
    };
  };

/** Copies a role (GEL-323). The copy shows once the server answers: it has
 * a place among the others no optimistic row could know. A read of the
 * server in flight may have left before the copy was saved: it is made
 * again, as for a created role. */
export function duplicateRoleOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: ({ id, name }: { id: string; name: string }) =>
      remote.duplicateRole(id, name),
    onMutate: () => takeStamp(),
    onSuccess: (copy, { id }, ctx) => {
      if (!stampHolds(ctx)) return;
      patchDetail(
        client,
        ctx.userId,
        ctx.generation,
        serverId,
        withCopy(id, copy),
      );
      const queryKey = serverKeys.detail(ctx.userId, ctx.generation, serverId);
      if (client.isFetching({ queryKey }) > 0)
        void client.invalidateQueries(
          { queryKey, refetchType: "all" },
          { cancelRefetch: true, throwOnError: false },
        );
    },
    onError: (error) =>
      notifyError(error, translate(servers, "error.roleNotCreated")),
  });
}

/** Renames, recolours or replaces the flags of a role. */
export function updateRoleOptions(
  client: QueryClient,
  userId: string,
  serverId: string,
) {
  const burst = roleBurst(client, userId, serverId);
  return mutationOptions({
    mutationKey: burst.mutationKey,
    mutationFn: ({ id, patch }: { id: string; patch: UpdateRoleInput }) =>
      remote.updateRole(id, patch),
    onMutate: ({ id, patch }) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchRoles(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => ({
          ...detail,
          roles: detail.roles.map((role) =>
            role.id === id
              ? {
                  ...role,
                  ...(patch.name !== undefined
                    ? { name: patch.name.trim() }
                    : {}),
                  ...(patch.color !== undefined ? { color: patch.color } : {}),
                  ...(patch.color2 !== undefined
                    ? { color2: patch.color2 || null }
                    : {}),
                  ...(patch.icon !== undefined
                    ? { icon: patch.icon || null }
                    : {}),
                  ...(patch.permissions !== undefined
                    ? { permissions: patch.permissions }
                    : {}),
                  ...(patch.hoist !== undefined ? { hoist: patch.hoist } : {}),
                  ...(patch.mentionable !== undefined
                    ? { mentionable: patch.mentionable }
                    : {}),
                  ...(patch.self_assignable !== undefined
                    ? { self_assignable: patch.self_assignable }
                    : {}),
                  ...(patch.description !== undefined
                    ? { description: patch.description || null }
                    : {}),
                }
              : role,
          ),
        }),
      );
      const shown = snapshot(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap, shown };
    },
    onError: (error, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      if (!restore(client, ctx, serverId)) burst.resync();
      notifyError(error, translate(servers, "error.roleNotSaved"));
    },
    onSuccess: (role, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      if (burst.last())
        patchRoles(client, ctx.userId, ctx.generation, serverId, (detail) => ({
          ...detail,
          roles: detail.roles.map((r) => (r.id === role.id ? role : r)),
        }));
      refetchList(client, ctx.userId, ctx.generation);
    },
    onSettled: (_data, _error, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      settleBurst(client, ctx, serverId, burst.settled());
    },
  });
}

/** Members lose the role's flags; a channel limited to it stays limited,
 * for seeing and for writing or speaking. */
const withoutRole =
  (id: string) =>
  (detail: ServerDetail): ServerDetail => ({
    ...detail,
    roles: detail.roles.filter((role) => role.id !== id),
    members: detail.members.map((member) =>
      member.role_ids.includes(id)
        ? { ...member, role_ids: member.role_ids.filter((r) => r !== id) }
        : member,
    ),
    channels: detail.channels.map((channel) =>
      channel.role_ids.includes(id) || channel.send_role_ids?.includes(id)
        ? {
            ...channel,
            role_ids: channel.role_ids.filter((r) => r !== id),
            ...(channel.send_role_ids
              ? { send_role_ids: channel.send_role_ids.filter((r) => r !== id) }
              : {}),
          }
        : channel,
    ),
  });

export function deleteRoleOptions(
  client: QueryClient,
  userId: string,
  serverId: string,
) {
  const burst = roleBurst(client, userId, serverId);
  return mutationOptions({
    mutationKey: burst.mutationKey,
    mutationFn: (id: string) => remote.deleteRole(id),
    onMutate: (id) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchRoles(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        withoutRole(id),
      );
      const shown = snapshot(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap, shown };
    },
    onError: (error, _id, ctx) => {
      if (!stampHolds(ctx)) return;
      if (!restore(client, ctx, serverId)) burst.resync();
      notifyError(error, translate(servers, "error.roleNotDeleted"));
    },
    onSuccess: (_data, id, ctx) => {
      if (!stampHolds(ctx)) return;
      settleDeleted(client, ctx, serverId, withoutRole(id), patchRoles);
      refetchList(client, ctx.userId, ctx.generation);
    },
    onSettled: (_data, _error, _id, ctx) => {
      if (!stampHolds(ctx)) return;
      settleBurst(client, ctx, serverId, burst.settled());
    },
  });
}

/** Full replacement of a member's custom roles. */
export function setMemberRolesOptions(
  client: QueryClient,
  userId: string,
  serverId: string,
) {
  const burst = roleBurst(client, userId, serverId);
  return mutationOptions({
    mutationKey: burst.mutationKey,
    mutationFn: ({
      userId: memberId,
      roleIds,
    }: {
      userId: string;
      roleIds: string[];
    }) => remote.setMemberRoles(serverId, memberId, roleIds),
    onMutate: ({ userId: memberId, roleIds }) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchRoles(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        (detail) => ({
          ...detail,
          members: detail.members.map((member) =>
            member.user_id === memberId
              ? { ...member, role_ids: inRoleOrder(detail, roleIds) }
              : member,
          ),
        }),
      );
      const shown = snapshot(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap, shown };
    },
    onError: (error, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      if (!restore(client, ctx, serverId)) burst.resync();
      if (staleRoles(error))
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.memberRolesNotSaved"));
    },
    onSuccess: (result, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      if (burst.last())
        patchRoles(client, ctx.userId, ctx.generation, serverId, (detail) => ({
          ...detail,
          members: detail.members.map((member) =>
            member.user_id === result.user_id
              ? { ...member, role_ids: result.role_ids }
              : member,
          ),
        }));
      refetchList(client, ctx.userId, ctx.generation);
    },
    onSettled: (_data, _error, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      settleBurst(client, ctx, serverId, burst.settled());
    },
  });
}

/** Each member holds the role or not as `holds` says, their roles in
 * position order. */
const withHolders =
  (roleId: string, holds: (member: Member) => boolean) =>
  (detail: ServerDetail): ServerDetail => ({
    ...detail,
    members: detail.members.map((member) => {
      const held = member.role_ids.includes(roleId);
      if (holds(member) === held) return member;
      return {
        ...member,
        role_ids: held
          ? member.role_ids.filter((id) => id !== roleId)
          : inRoleOrder(detail, [...member.role_ids, roleId]),
      };
    }),
  });

/** The role or a member to add is gone: another admin deleted the role, or
 * the member left, before this client heard of it. */
function staleHolders(error: unknown): boolean {
  return (
    error instanceof ApiError &&
    (error.code === "not_found" ||
      (error.code === "validation_failed" && error.fields.add === "invalid"))
  );
}

/** Gives one role to several members and takes it from others at once
 * (GEL-88). A role write like the others, so it shares their burst. */
export function setRoleMembersOptions(
  client: QueryClient,
  userId: string,
  serverId: string,
) {
  const burst = roleBurst(client, userId, serverId);
  return mutationOptions({
    mutationKey: burst.mutationKey,
    mutationFn: (change: RoleMembersChange) => remote.setRoleMembers(change),
    onMutate: ({ roleId, add, remove }) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchRoles(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        withHolders(roleId, (member) =>
          member.role_ids.includes(roleId)
            ? !remove.includes(member.user_id)
            : add.includes(member.user_id),
        ),
      );
      const shown = snapshot(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap, shown };
    },
    onError: (error, _change, ctx) => {
      if (!stampHolds(ctx)) return;
      if (!restore(client, ctx, serverId)) burst.resync();
      if (staleHolders(error))
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.memberRolesNotSaved"));
    },
    onSuccess: (result, _change, ctx) => {
      if (!stampHolds(ctx)) return;
      if (burst.last()) {
        const holders = new Set(result.user_ids);
        patchRoles(
          client,
          ctx.userId,
          ctx.generation,
          serverId,
          withHolders(result.role_id, (member) => holders.has(member.user_id)),
        );
      }
      refetchList(client, ctx.userId, ctx.generation);
    },
    onSettled: (_data, _error, _change, ctx) => {
      if (!stampHolds(ctx)) return;
      settleBurst(client, ctx, serverId, burst.settled());
    },
  });
}

/** The user takes or drops a role members choose themselves (GEL-163). A
 * role write like the others, so it shares their burst. */
export function chooseRoleOptions(
  client: QueryClient,
  userId: string,
  serverId: string,
) {
  const burst = roleBurst(client, userId, serverId);
  return mutationOptions({
    mutationKey: burst.mutationKey,
    mutationFn: ({ roleId, chosen }: { roleId: string; chosen: boolean }) =>
      remote.chooseRole(serverId, roleId, chosen),
    onMutate: ({ roleId, chosen }) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchRoles(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        withHolders(roleId, (member) =>
          member.user_id === stamp.userId
            ? chosen
            : member.role_ids.includes(roleId),
        ),
      );
      const shown = snapshot(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap, shown };
    },
    onError: (error, _choice, ctx) => {
      if (!stampHolds(ctx)) return;
      if (!restore(client, ctx, serverId)) burst.resync();
      // The role is gone or not for members to choose any more.
      if (
        error instanceof ApiError &&
        (error.code === "not_found" || error.code === "forbidden")
      )
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.memberRolesNotSaved"));
    },
    onSuccess: (result, _choice, ctx) => {
      if (!stampHolds(ctx)) return;
      if (burst.last())
        patchRoles(client, ctx.userId, ctx.generation, serverId, (detail) => ({
          ...detail,
          members: detail.members.map((member) =>
            member.user_id === result.user_id
              ? { ...member, role_ids: result.role_ids }
              : member,
          ),
        }));
    },
    onSettled: (_data, _error, _choice, ctx) => {
      if (!stampHolds(ctx)) return;
      settleBurst(client, ctx, serverId, burst.settled());
    },
  });
}

/** Closes "Rollen wählen" after joining (GEL-163). A read that left before
 * the server saved it would bring the step back: it is made again. */
export function closeRoleChoiceOptions(client: QueryClient, serverId: string) {
  return mutationOptions({
    mutationFn: () => remote.closeRoleChoice(serverId),
    onMutate: () => takeStamp(),
    onSuccess: (_data, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      patchList(client, ctx.userId, ctx.generation, (servers) =>
        servers.map((s) =>
          s.id === serverId ? { ...s, role_choice: false } : s,
        ),
      );
      settleDeleted(client, ctx, serverId, (detail) => ({
        ...detail,
        role_choice: false,
      }));
    },
  });
}

/** The user accepted the rules of a server, here or on another device
 * (GEL-160). A read that left before would ask them again: it is made
 * again. */
export function rulesAccepted(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  serverId: string,
): void {
  patchList(client, stamp.userId, stamp.generation, (servers) =>
    servers.map((s) => (s.id === serverId ? { ...s, needs_rules: false } : s)),
  );
  settleDeleted(client, stamp, serverId, (detail) => ({
    ...detail,
    needs_rules: false,
  }));
}

/** Accepts the rules of the version the user read (GEL-160). */
export function useAcceptRules(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (version: number) => remote.acceptRules(serverId, version),
    onMutate: () => takeStamp(),
    onSuccess: (_data, _version, ctx) => {
      if (stampHolds(ctx)) rulesAccepted(client, ctx, serverId);
    },
    onError: (error, _version, ctx) => {
      if (!stampHolds(ctx)) return;
      // The owner asked everyone again since: the rules to read are others.
      if (error instanceof ApiError && error.fields.version === "outdated")
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.rulesNotAccepted"));
    },
  });
}

/** The user confirmed a content warning, here or on another device
 * (GEL-264): the channel's, or without `channelId` the 18+ server's own. A
 * read that left before would ask them again: it is made again. */
export function contentAcknowledged(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  serverId: string,
  channelId?: string,
): void {
  if (channelId === undefined)
    patchList(client, stamp.userId, stamp.generation, (servers) =>
      servers.map((s) =>
        s.id === serverId ? { ...s, adult_notice: false } : s,
      ),
    );
  settleDeleted(client, stamp, serverId, (detail) =>
    channelId === undefined
      ? { ...detail, adult_notice: false }
      : {
          ...detail,
          channel_notices: detail.channel_notices.filter(
            (id) => id !== channelId,
          ),
        },
  );
  void refreshReadState(client, stamp);
}

/** Confirms what a content notice asks (GEL-264). `false` when it did not
 * go through, which is said. */
export async function acknowledgeContent(
  client: QueryClient,
  serverId: string,
  notice: ContentNotice,
): Promise<boolean> {
  const stamp = takeStamp();
  if (!stamp) return false;
  try {
    if (notice.of === "server") await remote.acknowledgeServer(serverId);
    else await remote.acknowledgeChannel(notice.channelId, notice.warning);
  } catch (error) {
    if (!stampHolds(stamp)) return false;
    // The warning is another one since: the notice to read is, too.
    if (error instanceof ApiError && error.fields.content_warning)
      refetchServer(client, stamp.userId, stamp.generation, serverId);
    notifyError(error, translate(servers, "error.contentNotConfirmed"));
    return false;
  }
  if (!stampHolds(stamp)) return false;
  contentAcknowledged(
    client,
    stamp,
    serverId,
    notice.of === "channel" ? notice.channelId : undefined,
  );
  return true;
}

/** Has every member but the owner accept the rules again (GEL-160). */
export function useAskRulesAgain(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => remote.askRulesAgain(serverId),
    onMutate: () => takeStamp(),
    onSuccess: (rules, _vars, ctx) => {
      if (!stampHolds(ctx)) return;
      patchDetail(client, ctx.userId, ctx.generation, serverId, (detail) => ({
        ...detail,
        rules,
      }));
      refreshAudit(client, ctx, serverId);
    },
    onError: (error, _vars, ctx) => {
      if (stampHolds(ctx))
        notifyError(error, translate(servers, "error.rulesNotAskedAgain"));
    },
  });
}

/** `ids` highest first: every role takes its index as its position, and
 * each member's roles follow the new order. */
const inOrder =
  (ids: readonly string[]) =>
  (detail: ServerDetail): ServerDetail => {
    const index = new Map(ids.map((id, at) => [id, at]));
    const reordered = {
      ...detail,
      roles: detail.roles.map((role) => ({
        ...role,
        position: index.get(role.id) ?? role.position,
      })),
    };
    return {
      ...reordered,
      members: detail.members.map((member) => ({
        ...member,
        role_ids: inRoleOrder(reordered, member.role_ids),
      })),
    };
  };

/** Puts the roles in a new order, highest first (GEL-317): every custom
 * role id once, as `moveRole` builds it. */
export function reorderRolesOptions(
  client: QueryClient,
  userId: string,
  serverId: string,
) {
  const burst = roleBurst(client, userId, serverId);
  return mutationOptions({
    mutationKey: burst.mutationKey,
    mutationFn: (roleIds: string[]) => remote.reorderRoles(serverId, roleIds),
    onMutate: (roleIds) => {
      const stamp = takeStamp();
      if (!stamp) return;
      const snap = snapshot(client, stamp.userId, stamp.generation, serverId);
      patchRoles(
        client,
        stamp.userId,
        stamp.generation,
        serverId,
        inOrder(roleIds),
      );
      const shown = snapshot(client, stamp.userId, stamp.generation, serverId);
      return { ...stamp, snap, shown };
    },
    onError: (error, _ids, ctx) => {
      if (!stampHolds(ctx)) return;
      if (!restore(client, ctx, serverId)) burst.resync();
      // A role was added or deleted elsewhere: the order was not complete.
      if (staleRoles(error))
        refetchServer(client, ctx.userId, ctx.generation, serverId);
      notifyError(error, translate(servers, "error.memberRolesNotSaved"));
    },
    onSuccess: (roles, _ids, ctx) => {
      if (!stampHolds(ctx)) return;
      if (burst.last())
        patchRoles(
          client,
          ctx.userId,
          ctx.generation,
          serverId,
          inOrder(roles.map((role) => role.id)),
        );
    },
    onSettled: (_data, _error, _ids, ctx) => {
      if (!stampHolds(ctx)) return;
      settleBurst(client, ctx, serverId, burst.settled());
    },
  });
}

export function useCreateRole(serverId: string) {
  const client = useQueryClient();
  return useMutation(createRoleOptions(client, serverId));
}

export function useDuplicateRole(serverId: string) {
  const client = useQueryClient();
  return useMutation(duplicateRoleOptions(client, serverId));
}

export function useUpdateRole(serverId: string) {
  const client = useQueryClient();
  return useMutation(updateRoleOptions(client, useUserId(), serverId));
}

export function useDeleteRole(serverId: string) {
  const client = useQueryClient();
  return useMutation(deleteRoleOptions(client, useUserId(), serverId));
}

export function useSetMemberRoles(serverId: string) {
  const client = useQueryClient();
  return useMutation(setMemberRolesOptions(client, useUserId(), serverId));
}

export function useSetRoleMembers(serverId: string) {
  const client = useQueryClient();
  return useMutation(setRoleMembersOptions(client, useUserId(), serverId));
}

export function useChooseRole(serverId: string) {
  const client = useQueryClient();
  return useMutation(chooseRoleOptions(client, useUserId(), serverId));
}

export function useCloseRoleChoice(serverId: string) {
  const client = useQueryClient();
  return useMutation(closeRoleChoiceOptions(client, serverId));
}

export function useReorderRoles(serverId: string) {
  const client = useQueryClient();
  return useMutation(reorderRolesOptions(client, useUserId(), serverId));
}

/**
 * Hands the server to another member (#519). Not optimistic: the answer is
 * the caller's new view of the server, and the members' roles and the
 * caller's rights are read again.
 */
export function useTransferServer(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (userId: string) => remote.transferServer(serverId, userId),
    onMutate: () => takeStamp(),
    onSuccess: (server, _userId, stamp) => {
      if (!stampHolds(stamp)) return;
      mergeServer(client, stamp.userId, stamp.generation, server);
      refetchServer(client, stamp.userId, stamp.generation, serverId);
    },
    // Moved although the answer was rejected: read the server again.
    onError: (error, _userId, stamp) => {
      if (stampHolds(stamp) && isMalformedAnswer(error))
        refetchServer(client, stamp.userId, stamp.generation, serverId);
    },
  });
}
