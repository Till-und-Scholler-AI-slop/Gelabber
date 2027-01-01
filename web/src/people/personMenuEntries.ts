// What the person menu offers (GEL-313), as data: the same list wherever a
// person is (a message's author or avatar, an @mention, the member list, a
// conversation, a voice card). The native app lists the same entries
// (desktop `person_menu_entries`).
import type { LeafEntry } from "../components/rowMenuEntries.ts";
import type { Relation as FriendRelation } from "../friends/types.ts";
import { translate } from "../i18n/catalog.ts";
import { blocks } from "../i18n/catalogs/blocks.ts";
import { friends } from "../i18n/catalogs/friends.ts";
import { members } from "../i18n/catalogs/members.ts";
import { people } from "../i18n/catalogs/people.ts";
import { reports } from "../i18n/catalogs/reports.ts";

/** How the viewer stands to someone else, as friends. */
export type Relation = Exclude<FriendRelation, "self">;

/** Where the menu opened. */
export type PersonSurface =
  "server-channel" | "dm" | "member-list" | "dm-row" | "voice" | "conversation";

/** Where a server's moderation applies. */
const SERVER_SURFACES: ReadonlySet<PersonSurface> = new Set([
  "server-channel",
  "member-list",
  "voice",
]);

export type PersonMenuContext = {
  person: { id: string; name: string; deleted: boolean; bot: boolean };
  /** The person is the viewer. */
  self: boolean;
  /** Unknown until the friend list is in: no friendship entry then. */
  relation: Relation | undefined;
  /** The viewer blocks them. */
  blocked: boolean;
  /** The viewer gave them a nickname. */
  nickname: boolean;
  surface: PersonSurface;
  /** The viewer may write in the open server channel: "Erwähnen". */
  canWrite: boolean;
  /** Set where the viewer may moderate them in this server (the member
   * profile's rights): whether a timeout runs now. */
  moderation: { timedOut: boolean; nicknamed?: boolean } | null;
  /** The viewer may hand the server to them. */
  canReceive?: boolean;
};

export type PersonMenuActions = {
  profile: () => void;
  message: () => void;
  mention: () => void;
  addFriend: () => void;
  acceptFriend: () => void;
  withdrawRequest: () => void;
  /** Asks first. */
  removeFriend: () => void;
  setNickname: () => void;
  removeNickname: () => void;
  /** Asks first. */
  block: () => void;
  unblock: () => void;
  report: () => void;
  liftTimeout: () => void;
  resetNickname: () => void;
  /** Asks first. */
  transfer: () => void;
  timeout: () => void;
  kick: () => void;
  ban: () => void;
};

export type PersonAct = keyof PersonMenuActions;

export type PersonEntry =
  | (Extract<LeafEntry, { kind: "item" }> & { act: PersonAct })
  | Extract<LeafEntry, { kind: "separator" }>;

/**
 * The person menu's entries, in order: profile, message, mention,
 * friendship, nickname, block, report, then moderation after a separator.
 * The viewer's own person has only "Profil"; a deleted account has no menu.
 * A bot (GEL-292) takes no messages or friend requests, its server answers
 * for it, and it is deleted in the settings, not kicked or banned.
 */
export function personMenuEntries(
  context: PersonMenuContext,
  actions: PersonMenuActions,
): PersonEntry[] {
  const { person, relation, blocked, surface } = context;
  if (person.deleted) return [];
  const item = (label: string, act: PersonAct, danger = false) =>
    ({
      kind: "item",
      act,
      label,
      onSelect: actions[act],
      ...(danger ? { danger } : {}),
    }) as const;
  const entries: PersonEntry[] = [
    item(translate(people, "menu.profile"), "profile"),
  ];
  if (context.self) return entries;
  if (!blocked && !person.bot)
    entries.push(item(translate(friends, "action.message"), "message"));
  if (surface === "server-channel" && context.canWrite)
    entries.push(item(translate(people, "menu.mention"), "mention"));
  if (!blocked && !person.bot && relation !== undefined)
    entries.push(
      relation === "none"
        ? item(translate(friends, "card.add"), "addFriend")
        : relation === "incoming"
          ? item(translate(friends, "card.incoming"), "acceptFriend")
          : relation === "outgoing"
            ? item(translate(people, "menu.withdraw"), "withdrawRequest")
            : item(
                translate(people, "menu.removeFriend"),
                "removeFriend",
                true,
              ),
    );
  if (relation === "friend" && !blocked)
    entries.push(item(translate(people, "menu.setNickname"), "setNickname"));
  if (context.nickname)
    entries.push(
      item(translate(people, "menu.removeNickname"), "removeNickname"),
    );
  entries.push(
    blocked
      ? item(translate(blocks, "action.unblock"), "unblock")
      : item(translate(blocks, "action.block"), "block", true),
  );
  if (!person.bot)
    entries.push(item(translate(reports, "action.report"), "report"));
  const inServer = SERVER_SURFACES.has(surface);
  const transfer = item(translate(members, "moderation.transfer"), "transfer");
  const moderation = inServer ? context.moderation : null;
  if (!moderation && inServer && context.canReceive)
    entries.push({ kind: "separator" }, transfer);
  if (moderation) {
    entries.push({ kind: "separator" });
    if (moderation.timedOut)
      entries.push(
        item(translate(members, "moderation.timeoutLift"), "liftTimeout"),
      );
    if (moderation.nicknamed)
      entries.push(
        item(translate(members, "moderation.nicknameReset"), "resetNickname"),
      );
    entries.push(
      item(translate(members, "moderation.timeout"), "timeout", true),
    );
    if (context.canReceive) entries.push(transfer);
    if (person.bot) return entries;
    entries.push(
      item(translate(members, "moderation.kick"), "kick", true),
      item(translate(members, "moderation.ban"), "ban", true),
    );
  }
  return entries;
}
