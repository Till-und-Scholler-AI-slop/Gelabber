// "Spitzname festlegen" and "Spitzname entfernen" on someone's profile
// (GEL-313): setting one is for friends, removing one is always possible,
// also after the friendship ended.

import { useUserId } from "../auth/scope.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { Button } from "../components/ui/Button.tsx";
import { relationTo, useFriends } from "../friends/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { people } from "../i18n/catalogs/people.ts";
import { useNicknames, useRemoveNickname } from "./nicknames.ts";
import { askNickname } from "./requests.ts";

export function NicknameActions({
  userId,
  name,
}: {
  userId: string;
  /** The account's name, which the dialog names them by. */
  name: string;
}) {
  const t = useT(people);
  const me = useUserId();
  const { data } = useFriends();
  const blocked = useBlockedIds().has(userId);
  const nickname = useNicknames().get(userId);
  const remove = useRemoveNickname();
  const friend = !blocked && relationTo(data, me, userId) === "friend";
  return (
    <>
      {friend ? (
        <Button
          size="sm"
          variant="ghost"
          onClick={() =>
            askNickname({ id: userId, name, nickname: nickname ?? "" })
          }
        >
          {t("menu.setNickname")}
        </Button>
      ) : null}
      {nickname !== undefined ? (
        <Button
          size="sm"
          variant="ghost"
          disabled={remove.isPending}
          onClick={() => remove.mutate(userId)}
        >
          {t("menu.removeNickname")}
        </Button>
      ) : null}
    </>
  );
}
