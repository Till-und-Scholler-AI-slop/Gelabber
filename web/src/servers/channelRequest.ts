// The request "Kanal erstellen" and "Kanal bearbeiten" send
// (components/ServerDialogs.tsx).

import { accessRoleIds, sameAccess, type AccessSelection } from "./roles.ts";
import type {
  Channel,
  ChannelKind,
  CreateChannelInput,
  ServerRole,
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
  const role_ids = listIds(form.initialAccess, form.access, form.roles);
  const send_role_ids = listIds(form.initialSend, form.send, form.roles);
  const category_id = form.categoryId || null;
  if (editing)
    return {
      mode: "edit",
      id: editing.id,
      patch: { name: form.name, category_id, role_ids, send_role_ids },
    };
  return {
    mode: "create",
    input: {
      name: form.name,
      kind: form.kind,
      category_id,
      role_ids,
      send_role_ids,
    },
  };
}
