// TanStack Query layer for flags and report notices (GEL-136). Keys live
// under the signed-in user's scope like `serverKeys`, so signing out drops
// them. The gateway keeps both current: `fl` sets a server's open-flag
// count, `rh` adds a notice.

import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { ApiError } from "../api/client.ts";
import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { notify, notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { reports } from "../i18n/catalogs/reports.ts";
import { deleteMessage } from "../messages/api.ts";
import type { Server } from "../servers/types.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import * as remote from "./api.ts";
import { isFlagModerator } from "./rules.ts";
import type {
  Flag,
  FlagPage,
  NoticeTargetKind,
  ReportNotice,
} from "./types.ts";

export const reportKeys = {
  flags: (userId: string, generation: number, serverId: string) =>
    ["user", userId, generation, "flags", serverId] as const,
  flagCount: (userId: string, generation: number, serverId: string) =>
    ["user", userId, generation, "flags", serverId, "count"] as const,
  notices: (userId: string, generation: number) =>
    ["user", userId, generation, "report-notices"] as const,
};

const STALE_MS = 60_000;

/** A server's open flags, for its flag moderators. */
export function useFlags(serverId: string) {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: reportKeys.flags(userId, generation, serverId),
    queryFn: async ({ signal }) => {
      const page = await remote.listFlags(serverId, signal);
      // The list just read has the newest count, too.
      client.setQueryData(
        reportKeys.flagCount(userId, generation, serverId),
        page.total,
      );
      return page;
    },
    enabled: userId.length > 0,
    staleTime: STALE_MS,
  });
}

/** How many flags are open on a server: read once (unless `load` is off
 * where the list is read anyway), then set by `fl`. Only flag moderators
 * ask; everyone else has none. */
export function useFlagCount(
  server: Pick<Server, "id" | "role" | "permissions">,
  load = true,
): number {
  const userId = useUserId();
  const generation = scopeGeneration();
  const { data } = useQuery({
    queryKey: reportKeys.flagCount(userId, generation, server.id),
    queryFn: async ({ signal }) =>
      (await remote.listFlags(server.id, signal)).total,
    enabled: userId.length > 0 && load && isFlagModerator(server),
    staleTime: STALE_MS,
  });
  return isFlagModerator(server) ? (data ?? 0) : 0;
}

/**
 * "Erledigt", and "Nachricht löschen", which deletes through the message
 * route first (a message already gone counts as deleted). Either way the
 * flag leaves the list at once; `fl` brings the count, which is not
 * counted down here: the frame may arrive before the answer.
 */
export function useSettleFlag(serverId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({ flag, remove }: { flag: Flag; remove: boolean }) => {
      if (remove) await deleteMessage(flag.message_id).catch(unlessGone);
      await remote.markFlagDone(flag.id);
    },
    onMutate: () => takeStamp(),
    onSuccess: (_result, { flag }, stamp) => {
      if (!stampHolds(stamp)) return;
      client.setQueryData<FlagPage>(
        reportKeys.flags(stamp.userId, stamp.generation, serverId),
        (page) =>
          page && {
            ...page,
            flags: page.flags.filter((other) => other.id !== flag.id),
          },
      );
    },
  });
}

/** The account's "handled" notices: read at start and after every
 * reconnect, added to by `rh`. */
export function useReportNotices() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: reportKeys.notices(userId, generation),
    queryFn: ({ signal }) => remote.listReportNotices(signal),
    enabled: userId.length > 0,
    staleTime: Infinity,
  });
}

/** "Ausblenden": off the list once the server forgot it, or had already. */
export function useDismissReportNotice() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      remote.dismissReportNotice(id).catch(unlessGone),
    onMutate: () => takeStamp(),
    onSuccess: (_result, id, stamp) => {
      if (!stampHolds(stamp)) return;
      client.setQueryData<ReportNotice[]>(
        reportKeys.notices(stamp.userId, stamp.generation),
        (notices) => notices?.filter((notice) => notice.id !== id),
      );
    },
    onError: (error) => notifyError(error),
  });
}

function unlessGone(error: unknown): null {
  if (error instanceof ApiError && error.status === 404) return null;
  throw error;
}

const NOTICE_TEXT = {
  server: "notice.about",
  account: "notice.about",
  message: "notice.message",
} as const satisfies Record<NoticeTargetKind, string>;

/** "Deine Meldung zu {name} wurde bearbeitet." and its kin. */
export function noticeText(notice: ReportNotice): string {
  return translate(reports, NOTICE_TEXT[notice.target_kind], {
    name: notice.target_name,
  });
}

/** `rh`'s notice, when it is one this client can say. */
function parseNotice(value: unknown): ReportNotice | null {
  if (value === null || typeof value !== "object") return null;
  const notice = value as Record<string, unknown>;
  return typeof notice.id === "string" &&
    typeof notice.target_name === "string" &&
    typeof notice.created_at === "string" &&
    typeof notice.target_kind === "string" &&
    Object.hasOwn(NOTICE_TEXT, notice.target_kind)
    ? (notice as ReportNotice)
    : null;
}

/** What `fl` and `rh` change in the cache; other frames pass by. */
export function applyReportFrame(
  client: QueryClient,
  stamp: ScopeStamp,
  frame: AccountFrame,
): void {
  const { userId, generation } = stamp;
  if (
    frame.op === "fl" &&
    typeof frame.s === "string" &&
    typeof frame.n === "number"
  ) {
    client.setQueryData(
      reportKeys.flagCount(userId, generation, frame.s),
      frame.n,
    );
    void client.invalidateQueries({
      queryKey: reportKeys.flags(userId, generation, frame.s),
      exact: true,
    });
    return;
  }
  if (frame.op !== "rh") return;
  const notice = parseNotice(frame.n);
  if (!notice) return;
  const key = reportKeys.notices(userId, generation);
  const notices = client.getQueryData<ReportNotice[]>(key);
  if (notices?.some((other) => other.id === notice.id)) return;
  // Not read yet: the first read brings it along.
  if (notices) client.setQueryData(key, [notice, ...notices]);
  notify(noticeText(notice));
}

/** Frames, and a fresh read of the notices after a reconnect, which may
 * have missed an `rh`. */
export function attachReportFrames(
  client: QueryClient,
  stamp: ScopeStamp,
  gateway: Pick<Gateway, "onAccount" | "onCaughtUp">,
): () => void {
  const offAccount = gateway.onAccount((frame) =>
    applyReportFrame(client, stamp, frame),
  );
  const offCaughtUp = gateway.onCaughtUp(
    () =>
      void client.invalidateQueries({
        queryKey: reportKeys.notices(stamp.userId, stamp.generation),
      }),
  );
  return () => {
    offAccount();
    offCaughtUp();
  };
}

/** Mounted once in the app shell. */
export function useReportBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    return attachReportFrames(client, { userId, generation }, getGateway());
  }, [client, userId, generation]);
}
