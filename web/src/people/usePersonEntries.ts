// The person menu's entries for one person where it opened (GEL-313): what
// `personMenuEntries` needs to know, read from the caches, and what each
// entry does. Questions and dialogs are drawn by hosts in the app shell, so
// an entry keeps working after the menu that offered it closed.

import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";

import { stampHolds, takeStamp, useUserId } from "../auth/scope.ts";
import {
  confirmBlock,
  useBlock,
  useBlockedIds,
  useUnblock,
} from "../blocks/queries.ts";
import { findCachedDm, useOpenDm } from "../dms/queries.ts";
import {
  confirmRemoveFriend,
  relationTo,
  useAcceptFriend,
  useFriends,
  useRemoveFriend,
  useSendFriendRequest,
  useWithdrawFriend,
} from "../friends/queries.ts";
import { openReport } from "../reports/reportTarget.ts";
import { canReceive } from "../pages/serverSettingsSections.ts";
import { useLiftTimeout, useResetNickname } from "../servers/queries.ts";
import { mayModerate } from "../servers/roles.ts";
import { useActiveTimeout } from "../servers/timeout.ts";
import type { ServerDetail } from "../servers/types.ts";
import { displayName } from "./displayName.ts";
import { useNicknames, useRemoveNickname } from "./nicknames.ts";
import {
  personMenuEntries,
  type PersonEntry,
  type PersonSurface,
} from "./personMenuEntries.ts";
import { askModeration, askNickname, requestMention } from "./requests.ts";

/** Whom the menu is for: their account's name, as mentions and reports
 * carry it. */
export type MenuPerson = {
  id: string;
  name: string;
  deleted?: boolean;
  bot?: boolean;
  webhook?: boolean;
};

/** Where the menu opened, and what it offers there. */
export type PersonPlace = {
  surface: PersonSurface;
  /** The server it opened in: its moderation, for those who may. */
  server?: ServerDetail | null;
  /** The open server channel the viewer may write in: "Erwähnen" puts
   * them into its composer. */
  mentionIn?: string | null;
  openProfile: () => void;
};

export function usePersonEntries(
  person: MenuPerson,
  place: PersonPlace,
): PersonEntry[] {
  const me = useUserId();
  const client = useQueryClient();
  const navigate = useNavigate();
  const { data: friendList } = useFriends();
  const blocked = useBlockedIds().has(person.id);
  const nicknames = useNicknames();
  const nickname = nicknames.get(person.id);
  const shown = displayName(person, nicknames);
  const openDm = useOpenDm();
  const send = useSendFriendRequest();
  const accept = useAcceptFriend();
  const withdraw = useWithdrawFriend();
  const remove = useRemoveFriend();
  const block = useBlock();
  const unblock = useUnblock();
  const forget = useRemoveNickname();
  const { server } = place;
  const member = server?.members.find((m) => m.user_id === person.id);
  const lift = useLiftTimeout(server?.id ?? "");
  const resetNickname = useResetNickname(server?.id ?? "");
  const timedOut = useActiveTimeout(member?.timeout_until) !== null;
  const relation = relationTo(friendList, me, person.id);
  const moderated =
    server && member && mayModerate(server, me, member) ? member : null;

  const receiver =
    server?.role === "owner" && member && canReceive(server, member)
      ? member
      : null;

  return personMenuEntries(
    {
      person: {
        ...person,
        deleted: person.deleted === true,
        bot: Boolean(person.bot ?? member?.bot),
      },
      self: person.id === me,
      relation: relation === "self" ? undefined : relation,
      blocked,
      nickname: nickname !== undefined,
      surface: place.surface,
      canWrite: Boolean(place.mentionIn),
      moderation: moderated
        ? { timedOut, nicknamed: Boolean(moderated.nickname) }
        : null,
      canReceive: receiver !== null,
    },
    {
      profile: place.openProfile,
      message: () => {
        const stamp = takeStamp();
        const go = (id: string) => {
          if (stampHolds(stamp))
            void navigate({ to: "/d/$channelId", params: { channelId: id } });
        };
        const cached = findCachedDm(client, me, person.id);
        if (cached) go(cached.id);
        // Errors say so in the mutation's own toast.
        else void openDm.mutateAsync(person.id).then((dm) => go(dm.id), noop);
      },
      mention: () => {
        if (place.mentionIn)
          requestMention(place.mentionIn, {
            id: person.id,
            name: person.name,
          });
      },
      addFriend: () => send.mutate({ user_id: person.id }),
      acceptFriend: () => accept.mutate(person.id),
      withdrawRequest: () => withdraw.mutate(person.id),
      removeFriend: () =>
        void confirmRemoveFriend(shown).then((ok) => {
          if (ok) remove.mutate(person.id);
        }),
      setNickname: () =>
        askNickname({
          id: person.id,
          name: person.name,
          nickname: nickname ?? "",
        }),
      removeNickname: () => forget.mutate(person.id),
      block: () =>
        void confirmBlock(shown).then((ok) => {
          if (ok) block.mutate({ id: person.id, name: shown });
        }),
      unblock: () => unblock.mutate({ id: person.id, name: shown }),
      report: () =>
        openReport({
          kind: "account",
          id: person.id,
          name: person.name,
          server: server?.id,
        }),
      liftTimeout: () => lift.mutate(person.id),
      resetNickname: () => resetNickname.mutate(person.id),
      transfer: () => {
        if (server && receiver)
          askModeration({ server, member: receiver, action: "transfer" });
      },
      timeout: () => moderate("timeout"),
      kick: () => moderate("kick"),
      ban: () => moderate("ban"),
    },
  );

  function moderate(action: "timeout" | "kick" | "ban") {
    if (server && moderated)
      askModeration({ server, member: moderated, action });
  }
}

function noop() {}
