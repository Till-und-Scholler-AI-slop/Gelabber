// The requests the category and channel dialogs send
// (components/ServerDialogs.tsx).

import {
  accessOf,
  sameAccess,
  sendAccessOf,
  type AccessSelection,
} from "./roles.ts";
import { storedName } from "./rules.ts";
import type {
  Category,
  Channel,
  ChannelKind,
  CreateCategoryInput,
  CreateChannelInput,
  Member,
  ServerRole,
  UpdateCategoryInput,
  UpdateChannelInput,
} from "./types.ts";

/** What of the server is still there; without `members`, members are
 * kept as they are. */
type Live = {
  roles: readonly Pick<ServerRole, "id">[];
  members?: readonly Pick<Member, "user_id">[];
};

/** A selection without the roles deleted and members gone since the dialog
 * opened; the flag stays, so a list never opens because what it named is
 * gone. */
function liveAccess(selection: AccessSelection, server: Live): AccessSelection {
  if (selection === null) return null;
  const roles = new Set(server.roles.map((role) => role.id));
  const members =
    server.members && new Set(server.members.map((member) => member.user_id));
  return {
    roles: selection.roles.filter((id) => roles.has(id)),
    members: members
      ? selection.members.filter((id) => members.has(id))
      : [...selection.members],
  };
}

type SentList = { limited: boolean; roles: string[]; members: string[] };

/** A list as it is sent, with every field, so the server takes the flag as
 * given (GEL-99). */
function sent(selection: AccessSelection, server: Live): SentList {
  const live = liveAccess(selection, server);
  return {
    limited: live !== null,
    roles: live?.roles ?? [],
    members: live?.members ?? [],
  };
}

/** A list as it is sent when it changed; nothing when it did not. */
function changed(
  initial: AccessSelection,
  selection: AccessSelection,
  server: Live,
): SentList | undefined {
  return sameAccess(initial, selection) ? undefined : sent(selection, server);
}

/** What a changed name sends. A starter channel or category stops being one
 * with it, also where the name typed is the one the server stored in its
 * creator's language (GEL-115). */
const renamed = (
  row: Pick<Channel, "starter_key">,
  name: string,
): Pick<UpdateChannelInput, "name" | "starter_key"> => ({
  name,
  ...(row.starter_key && { starter_key: "" }),
});

/** What the channel form's submit sends: a patch of the channel, or the
 * new channel, with who sees it (`limited`, `role_ids`, `member_ids`) and
 * who writes or speaks in it (`send_limited`, `send_role_ids`, GEL-92)
 * where they changed. A new channel sends both as the dialog shows them,
 * which start as its category's (GEL-95). */
export function channelRequest(
  editing: Pick<
    Channel,
    "id" | "name" | "kind" | "starter_key" | "require_tag"
  > | null,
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
    /** The server's members now. */
    members: readonly Pick<Member, "user_id">[];
    /** A voice channel's settings (GEL-158): those that changed, or a new
     * channel's. */
    voice?: Pick<UpdateChannelInput, "user_limit" | "audio_quality"> | null;
    /** The topic (GEL-186) where it changed, empty for none. */
    topic?: string;
    /** The content warning (GEL-264) where it changed, empty for none. */
    contentWarning?: UpdateChannelInput["content_warning"];
    /** A forum's (GEL-272). */
    requireTag?: boolean;
  },
):
  | { mode: "edit"; id: string; patch: UpdateChannelInput }
  | { mode: "create"; input: CreateChannelInput } {
  const list = (initial: AccessSelection, selection: AccessSelection) =>
    editing ? changed(initial, selection, form) : sent(selection, form);
  const see = list(form.initialAccess, form.access);
  const talk = list(form.initialSend, form.send);
  const fields = {
    ...(see && {
      limited: see.limited,
      role_ids: see.roles,
      member_ids: see.members,
    }),
    ...(talk && { send_limited: talk.limited, send_role_ids: talk.roles }),
    ...(form.topic !== undefined && { topic: form.topic }),
    ...(form.contentWarning !== undefined && {
      content_warning: form.contentWarning,
    }),
  };
  const category_id = form.categoryId || null;
  if (editing)
    return {
      mode: "edit",
      id: editing.id,
      patch: {
        // The name shown for a starter channel is not the stored one.
        ...(editing.starter_key &&
        storedName(form.name, editing.kind) === editing.name
          ? {}
          : renamed(editing, form.name)),
        category_id,
        ...fields,
        ...form.voice,
        ...(form.requireTag !== undefined &&
          form.requireTag !== (editing.require_tag === true) && {
            require_tag: form.requireTag,
          }),
      },
    };
  return {
    mode: "create",
    input: {
      name: form.name,
      kind: form.kind,
      category_id,
      ...fields,
      ...form.voice,
    },
  };
}

/** What the category form's submit sends (GEL-95): the new category, or a
 * patch of the changed fields with the channels to give its role lists;
 * `null` when nothing changed. A list goes only when it changed, with its
 * flag and roles (GEL-99); a category has no single members. */
export function categoryRequest(
  editing: Pick<Category, "id" | "name" | "starter_key"> | null,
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
  const see = changed(form.initialAccess, form.access, form);
  const talk = changed(form.initialSend, form.send, form);
  const fields = {
    ...(see && { limited: see.limited, role_ids: see.roles }),
    ...(talk && { send_limited: talk.limited, send_role_ids: talk.roles }),
  };
  if (!editing)
    return { mode: "create", input: { name: form.name, ...fields } };
  const patch: UpdateCategoryInput = {
    ...fields,
    ...(form.name.trim() !== editing.name && renamed(editing, form.name)),
  };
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
 * sees them, single members included (GEL-99), or in who writes or speaks,
 * regardless of roles deleted since. */
export function channelsToAlign(
  channels: readonly Channel[],
  categoryId: string,
  form: {
    access: AccessSelection;
    send: AccessSelection;
    roles: readonly Pick<ServerRole, "id">[];
  },
): Channel[] {
  const live = (selection: AccessSelection) => liveAccess(selection, form);
  const access = live(form.access);
  const send = live(form.send);
  return channels.filter(
    (ch) =>
      ch.category_id === categoryId &&
      (!sameAccess(live(accessOf(ch)), access) ||
        !sameAccess(live(sendAccessOf(ch)), send)),
  );
}
