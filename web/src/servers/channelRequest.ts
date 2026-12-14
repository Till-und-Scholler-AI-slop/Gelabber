// The requests the category and channel dialogs send
// (components/ServerDialogs.tsx).

import {
  accessOf,
  accessRoleIds,
  sameAccess,
  sendAccessOf,
  type AccessSelection,
} from "./roles.ts";
import type {
  Category,
  Channel,
  ChannelKind,
  CreateCategoryInput,
  CreateChannelInput,
  ServerRole,
  UpdateCategoryInput,
  UpdateChannelInput,
} from "./types.ts";

/** A selection without the roles deleted since the dialog opened. */
function liveAccess(
  selection: AccessSelection,
  roles: readonly Pick<ServerRole, "id">[],
): AccessSelection {
  if (selection === null) return null;
  const live = new Set(roles.map((role) => role.id));
  return selection.filter((id) => live.has(id));
}

/** The ids a role list sends: only when it changed, since `[]` would open
 * a list whose roles were all deleted. Roles deleted while the dialog was
 * open drop out; when every chosen role is gone, the ids go along so the
 * server refuses rather than the list opening. */
function listIds(
  initialSelection: AccessSelection,
  selection: AccessSelection,
  roles: readonly Pick<ServerRole, "id">[],
): string[] | undefined {
  const initial = liveAccess(initialSelection, roles);
  const live = liveAccess(selection, roles);
  const gone =
    live !== null &&
    live.length === 0 &&
    selection !== null &&
    selection.length > 0 &&
    !sameAccess(initial, live);
  return gone ? [...selection] : accessRoleIds(initial, live);
}

/** The ids a role list of a new channel sends: always, since in a category
 * a list left out takes the category's (GEL-95). "Alle Mitglieder" sends
 * `[]`. Only roles deleted since the dialog opened: they go along so the
 * server refuses. `[]`, a category list whose roles are all gone, stays out
 * so the channel takes that list. */
function newListIds(
  selection: AccessSelection,
  roles: readonly Pick<ServerRole, "id">[],
): string[] | undefined {
  if (selection === null) return [];
  const live = liveAccess(selection, roles) ?? [];
  if (live.length > 0) return live;
  return selection.length > 0 ? [...selection] : undefined;
}

/** What the channel form's submit sends: a patch of the channel, or the
 * new channel, with who sees it (`role_ids`) and who writes or speaks in
 * it (`send_role_ids`, GEL-92) where they changed. */
export function channelRequest(
  editing: Pick<Channel, "id"> | null,
  form: {
    name: string;
    kind: ChannelKind;
    categoryId: string;
    initialAccess: AccessSelection;
    access: AccessSelection;
    initialSend: AccessSelection;
    send: AccessSelection;
    /** The server's roles now. */
    roles: readonly Pick<ServerRole, "id">[];
  },
):
  | { mode: "edit"; id: string; patch: UpdateChannelInput }
  | { mode: "create"; input: CreateChannelInput } {
  const category_id = form.categoryId || null;
  if (editing)
    return {
      mode: "edit",
      id: editing.id,
      patch: {
        name: form.name,
        category_id,
        role_ids: listIds(form.initialAccess, form.access, form.roles),
        send_role_ids: listIds(form.initialSend, form.send, form.roles),
      },
    };
  return {
    mode: "create",
    input: {
      name: form.name,
      kind: form.kind,
      category_id,
      role_ids: newListIds(form.access, form.roles),
      send_role_ids: newListIds(form.send, form.roles),
    },
  };
}

/** What the category form's submit sends (GEL-95): the new category, or a
 * patch of the changed fields with the channels to give its role lists;
 * `null` when nothing changed. */
export function categoryRequest(
  editing: Pick<Category, "id" | "name"> | null,
  form: {
    name: string;
    initialAccess: AccessSelection;
    access: AccessSelection;
    initialSend: AccessSelection;
    send: AccessSelection;
    /** The server's roles now. */
    roles: readonly Pick<ServerRole, "id">[];
    /** "Auch auf … übertragen": the channels, when it is checked. */
    channelIds: readonly string[];
  },
):
  | {
      mode: "edit";
      id: string;
      patch: UpdateCategoryInput;
      channelIds: string[];
    }
  | { mode: "create"; input: CreateCategoryInput }
  | null {
  const role_ids = listIds(form.initialAccess, form.access, form.roles);
  const send_role_ids = listIds(form.initialSend, form.send, form.roles);
  if (!editing)
    return {
      mode: "create",
      input: { name: form.name, role_ids, send_role_ids },
    };
  const patch: UpdateCategoryInput = {};
  if (form.name.trim() !== editing.name) patch.name = form.name;
  if (role_ids) patch.role_ids = role_ids;
  if (send_role_ids) patch.send_role_ids = send_role_ids;
  if (Object.keys(patch).length === 0 && form.channelIds.length === 0)
    return null;
  return {
    mode: "edit",
    id: editing.id,
    patch,
    channelIds: [...form.channelIds],
  };
}

/** The channels of the category whose access "Auch auf {n} Kanäle
 * übertragen" would change (GEL-95): those that differ from the form in who
 * sees them or in who writes or speaks, regardless of roles deleted since. */
export function channelsToAlign(
  channels: readonly Channel[],
  categoryId: string,
  form: {
    access: AccessSelection;
    send: AccessSelection;
    roles: readonly Pick<ServerRole, "id">[];
  },
): Channel[] {
  const access = liveAccess(form.access, form.roles);
  const send = liveAccess(form.send, form.roles);
  return channels.filter(
    (ch) =>
      ch.category_id === categoryId &&
      (!sameAccess(liveAccess(accessOf(ch), form.roles), access) ||
        !sameAccess(liveAccess(sendAccessOf(ch), form.roles), send)),
  );
}
