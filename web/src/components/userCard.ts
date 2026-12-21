import { useSession } from "../auth/store.ts";
import { useNicknames } from "../people/nicknames.ts";
import { useUserProfile } from "../profile/queries.ts";
import type { CardPerson } from "./ProfileCard.tsx";
import { withCard } from "./profileStyle.ts";

/** Someone's card outside a server: what is known at once, filled in from
 * `GET /api/users/{id}` while `active`. */
export function useUserCard(
  userId: string,
  known: CardPerson,
  active: boolean,
) {
  const query = useUserProfile(userId, active);
  const person = withCard(known, query.data, userId);
  const self = useSession((state) => state.user?.id) === userId;
  // The viewer's nickname for them (GEL-313).
  const nicknames = useNicknames();
  const nickname = self ? undefined : nicknames.get(userId);
  return { query, person, self, nickname, shown: nickname ?? person.name };
}
