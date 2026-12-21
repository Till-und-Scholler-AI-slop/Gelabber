// Group conversations (GEL-311): creating, renaming, adding friends,
// leaving, and reading one again when the gateway says it changed.

import {
  useMutation,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";

import { stampHolds, takeStamp, type ScopeStamp } from "../auth/scope.ts";
import { confirmAction } from "../components/confirm.ts";
import { notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import * as remote from "./api.ts";
import { useConversationName } from "./group.ts";
import { useLastDm } from "./lastDm.ts";
import { isGoneError } from "./open.ts";
import { cacheOpenedDm, dmKeys, forgetDm } from "./queries.ts";
import type { Group } from "./types.ts";

/** A new group of the signed-in user and `userIds`; it joins the list at
 *  once. The caller shows a failure where the friends were picked. */
export function useCreateGroup() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      userIds,
      name,
    }: {
      userIds: readonly string[];
      name: string | null;
    }) => remote.createGroup(userIds, name),
    onMutate: () => takeStamp(),
    onSuccess: (group, _input, stamp) => cacheOpenedDm(client, stamp, group),
  });
}

/** Names a group or, with `null`, takes its name away. Any member may. */
export function useRenameGroup() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, name }: { id: string; name: string | null }) =>
      remote.renameGroup(id, name),
    onMutate: () => takeStamp(),
    onSuccess: (group, _input, stamp) => cacheOpenedDm(client, stamp, group),
  });
}

/** Adds friends to a group, up to ten members. */
export function useAddGroupMembers() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, userIds }: { id: string; userIds: readonly string[] }) =>
      remote.addGroupMembers(id, userIds),
    onMutate: () => takeStamp(),
    onSuccess: (group, _input, stamp) => cacheOpenedDm(client, stamp, group),
  });
}

/**
 * Asks first, then leaves the group: it leaves the list, and the view when
 * `open`. One's own messages stay with the others.
 */
export function useLeaveGroup(): (
  group: Group,
  open: boolean,
) => Promise<void> {
  const client = useQueryClient();
  const navigate = useNavigate();
  const forgetLast = useLastDm((state) => state.forget);
  const nameOf = useConversationName();
  return async (group, open) => {
    const confirmed = await confirmAction({
      title: translate(dms, "group.leaveTitle", { name: nameOf(group) }),
      message: translate(dms, "group.leaveMessage"),
      confirmLabel: translate(dms, "group.leave"),
      tone: "danger",
    });
    if (!confirmed) return;
    const stamp = takeStamp();
    if (!stamp) return;
    try {
      await remote.leaveGroup(group.id);
    } catch (error) {
      if (stampHolds(stamp))
        notifyError(error, translate(dms, "group.notLeft"));
      return;
    }
    if (!stampHolds(stamp)) return;
    await dropGroup(client, stamp, group.id, open, () =>
      navigate({ to: "/d", replace: true }),
    );
    forgetLast(stamp.userId, group.id);
  };
}

/**
 * Takes a group the viewer is no longer in out of the list. While it is on
 * screen its detail stays until `leave` has left the view, so the page does
 * not read it again and fail.
 */
export async function dropGroup(
  client: QueryClient,
  stamp: ScopeStamp,
  id: string,
  open: boolean,
  leave: () => Promise<void>,
): Promise<void> {
  if (open) {
    forgetDm(client, stamp.userId, id, { keepDetail: true });
    await leave();
    if (!stampHolds(stamp)) return;
  }
  forgetDm(client, stamp.userId, id);
}

/**
 * The gateway's `group` frame (GEL-311): group `id` was created, renamed,
 * someone joined or left. The list is read again, and the group itself:
 * "gone" when it answers 404 (the viewer left it, on this device or
 * another), "kept" when it is still theirs, "failed" otherwise.
 */
export async function refreshGroup(
  client: QueryClient,
  stamp: ScopeStamp,
  id: string,
): Promise<"kept" | "gone" | "failed"> {
  try {
    const group = await remote.getDm(id);
    if (!stampHolds(stamp)) return "failed";
    cacheOpenedDm(client, stamp, group);
    return "kept";
  } catch (error) {
    if (!stampHolds(stamp)) return "failed";
    return isGoneError(error) ? "gone" : "failed";
  } finally {
    if (stampHolds(stamp))
      void client.invalidateQueries({
        queryKey: dmKeys.list(stamp.userId, stamp.generation),
        exact: true,
      });
  }
}

/**
 * Applies a `group` frame: reads the group again and, when the viewer is
 * no longer in it, takes it out of the list and leaves its view if
 * `viewing` says it is on screen.
 */
export async function applyGroupFrame(
  client: QueryClient,
  stamp: ScopeStamp,
  id: string,
  view: { viewing: () => boolean; leave: () => Promise<void> },
): Promise<void> {
  if ((await refreshGroup(client, stamp, id)) !== "gone") return;
  await dropGroup(client, stamp, id, view.viewing(), view.leave);
  if (stampHolds(stamp)) useLastDm.getState().forget(stamp.userId, id);
}
