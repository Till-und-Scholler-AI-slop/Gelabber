// A profile card's friend button (#563): add, the request already sent,
// accept theirs, or "Befreundet". None for someone the user blocks
// (GEL-316): the block ended any friendship and lifting it does not bring
// one back. "Befreundet" and "Anfrage gesendet" open a menu that ends the
// friendship or withdraws the request (GEL-313). No "Freund hinzufügen"
// when their settings would refuse the request (GEL-320).

import { useRef, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { RowMenu } from "../components/RowMenu.tsx";
import { Button } from "../components/ui/Button.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { people } from "../i18n/catalogs/people.ts";
import {
  confirmRemoveFriend,
  relationTo,
  useAcceptFriend,
  useFriends,
  useRemoveFriend,
  useSendFriendRequest,
  useWithdrawFriend,
} from "./queries.ts";

export function FriendButton({
  userId,
  name,
  canFriend,
}: {
  userId: string;
  /** As the viewer sees it, for the removal's question. */
  name: string;
  /** Their profile's `can_friend`; unknown while it loads. */
  canFriend: boolean | undefined;
}) {
  const t = useT(friendsCatalog);
  const me = useUserId();
  const { data } = useFriends();
  const send = useSendFriendRequest();
  const accept = useAcceptFriend();
  const withdraw = useWithdrawFriend();
  const remove = useRemoveFriend();
  const blocked = useBlockedIds().has(userId);
  const anchor = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState(false);
  const relation = relationTo(data, me, userId);
  if (blocked || relation === undefined || relation === "self") return null;
  const busy =
    send.isPending ||
    accept.isPending ||
    withdraw.isPending ||
    remove.isPending;
  switch (relation) {
    case "friend":
    case "outgoing":
      return (
        <>
          <Button
            ref={anchor}
            size="sm"
            variant="ghost"
            disabled={busy}
            aria-haspopup="menu"
            aria-expanded={menu}
            onClick={() => setMenu((open) => !open)}
          >
            {t(relation === "friend" ? "card.friends" : "card.pending")}
          </Button>
          <RowMenu
            open={menu}
            onClose={() => setMenu(false)}
            anchor={anchor}
            label={translate(people, "friend.menuLabel", { name })}
            entries={[
              relation === "friend"
                ? {
                    kind: "item",
                    label: translate(people, "menu.removeFriend"),
                    danger: true,
                    onSelect: () =>
                      void confirmRemoveFriend(name).then((ok) => {
                        if (ok) remove.mutate(userId);
                      }),
                  }
                : {
                    kind: "item",
                    label: translate(people, "menu.withdraw"),
                    onSelect: () => withdraw.mutate(userId),
                  },
            ]}
          />
        </>
      );
    case "incoming":
      return (
        <Button size="sm" disabled={busy} onClick={() => accept.mutate(userId)}>
          {t("card.incoming")}
        </Button>
      );
    case "none":
      if (canFriend === false) return null;
      return (
        <Button
          size="sm"
          disabled={busy}
          onClick={() => send.mutate({ user_id: userId })}
        >
          {t("card.add")}
        </Button>
      );
  }
}
