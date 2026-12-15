// "Als diese Rolle ansehen" (GEL-110): an owner or manager looks at a
// server as a member holding only "Alle Mitglieder" and the chosen roles
// would. Client only: the preview is a lens over the user's own server
// detail, and no request acts as anyone else. Held in memory, never
// persisted; it ends with "Beenden", on an account change
// (auth/release.ts), and when its server or role goes.

import { useCallback } from "react";
import { create } from "zustand";

import { useUserId } from "../auth/scope.ts";
import {
  BASE_ROLE,
  effectivePermissions,
  rolesInOrder,
  seesChannel,
} from "./roles.ts";
import { channelOrder } from "./rows.ts";
import type { Channel, Permission, ServerDetail } from "./types.ts";

/** A preview of `server` as a member with `roles`; none is "Alle
 * Mitglieder" alone. */
export type Preview = { server: string; roles: string[] };

export const useRolePreview = create<{ preview: Preview | null }>(() => ({
  preview: null,
}));

export function startPreview(preview: Preview): void {
  useRolePreview.setState({ preview });
}

/** Ends the preview: any, or only one of `serverId`. */
export function endPreview(serverId?: string): void {
  const { preview } = useRolePreview.getState();
  if (preview && (serverId === undefined || preview.server === serverId))
    useRolePreview.setState({ preview: null });
}

/** The preview of `serverId`, while one runs. */
export function usePreview(serverId: string | undefined): Preview | null {
  return useRolePreview((state) =>
    state.preview && state.preview.server === serverId ? state.preview : null,
  );
}

/** Whether `serverId` is previewed now, outside React: nothing joins or
 * sends there. */
export function previewing(serverId: string | null | undefined): boolean {
  const { preview } = useRolePreview.getState();
  return preview !== null && preview.server === serverId;
}

/** The flags that only open management tools. A preview leaves them out,
 * so nothing in it can change the server; `administrator` stays, since the
 * talk rule reads it. */
const MANAGEMENT: ReadonlySet<Permission> = new Set([
  "manage_server",
  "manage_channels",
  "manage_messages",
  "moderate_members",
  "create_invites",
]);

/** The member a preview stands for: nobody in particular, so a channel
 * opened to single members never opens to them. */
const NOBODY = "";

/**
 * The detail the API would send a member holding `roles`, by the rules of
 * `visible_to` in `backend/api/src/servers/mod.rs` and of `Membership` in
 * `membership.rs`: their flags without the management ones, the channels
 * they see, and the categories that hold one of them or none hidden and
 * that they see themselves. The signed-in user `me`'s own row holds
 * `roles`, so `talksIn` answers for the preview; other rows stay.
 */
export function previewDetail(
  detail: ServerDetail,
  roles: readonly string[],
  me: string,
): ServerDetail {
  const role_ids = rolesInOrder(detail)
    .filter((role) => roles.includes(role.id))
    .map((role) => role.id);
  const person = { user_id: NOBODY, role: "member" as const, role_ids };
  const sees = (access: Parameters<typeof seesChannel>[1]) =>
    seesChannel(person, access, detail);
  const channels = detail.channels.filter((channel) => sees(channel));
  const hidden = detail.channels.filter((channel) => !sees(channel));
  const holds = (list: Channel[], id: string) =>
    list.some((channel) => channel.category_id === id);
  return {
    ...detail,
    role: "member",
    permissions: effectivePermissions(person, detail).filter(
      (flag) => !MANAGEMENT.has(flag),
    ),
    channels,
    categories: detail.categories.filter(
      (category) =>
        holds(channels, category.id) ||
        (!holds(hidden, category.id) &&
          sees({
            limited: category.limited ?? false,
            role_ids: category.role_ids ?? [],
          })),
    ),
    members: detail.members.map((member) =>
      member.user_id === me ? { ...member, role: "member", role_ids } : member,
    ),
  };
}

const lensed = new WeakMap<
  ServerDetail,
  { preview: Preview; me: string; detail: ServerDetail }
>();

/** `detail` as `preview` shows it, or as it is where the preview is of
 * another server or none runs. The same input gives the same object, so a
 * query's `select` and `useSyncExternalStore` see no change. */
export function asPreviewed(
  detail: ServerDetail,
  preview: Preview | null,
  me: string,
): ServerDetail {
  if (!preview || preview.server !== detail.id) return detail;
  const hit = lensed.get(detail);
  if (hit && hit.preview === preview && hit.me === me) return hit.detail;
  const out = previewDetail(detail, preview.roles, me);
  lensed.set(detail, { preview, me, detail: out });
  return out;
}

/** The lens for the signed-in user's reads of a server's detail. */
export function usePreviewLens(): (detail: ServerDetail) => ServerDetail {
  const preview = useRolePreview((state) => state.preview);
  const me = useUserId();
  return useCallback(
    (detail: ServerDetail) => asPreviewed(detail, preview, me),
    [preview, me],
  );
}

/** What a role opens, in the sidebar's order: `sees` the channels it
 * unlocks beyond "Alle Mitglieder" (for "Alle Mitglieder" those it sees),
 * `writes` and `speaks` the limited text and voice channels it may write
 * or speak in. */
export type RoleReach = {
  sees: Channel[];
  writes: Channel[];
  speaks: Channel[];
};

/** The reach of a custom role or of "Alle Mitglieder" (`BASE_ROLE`), as
 * its preview shows the server. */
export function roleReach(detail: ServerDetail, role: string): RoleReach {
  const base = channelOrder(previewDetail(detail, [], NOBODY));
  if (role === BASE_ROLE) return { sees: base, writes: [], speaks: [] };
  const view = channelOrder(previewDetail(detail, [role], NOBODY));
  const open = new Set(base.map((channel) => channel.id));
  const admin =
    detail.roles
      .find((r) => r.id === role)
      ?.permissions.includes("administrator") ?? false;
  const talks = view.filter(
    (channel) =>
      channel.send_limited &&
      (admin || (channel.send_role_ids ?? []).includes(role)),
  );
  return {
    sees: view.filter((channel) => !open.has(channel.id)),
    writes: talks.filter((channel) => channel.kind === "text"),
    speaks: talks.filter((channel) => channel.kind === "voice"),
  };
}
