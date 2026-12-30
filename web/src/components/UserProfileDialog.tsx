import { useEffect } from "react";

import { useBlockedIds } from "../blocks/queries.ts";
import { useFriends } from "../friends/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import { closeProfile, useProfileTarget } from "../people/requests.ts";
import { personCall } from "../voice/activeCalls.ts";
import { useCallServers } from "../voice/useCallServers.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { PersonActions, PersonHead, PersonProfile } from "./PersonProfile.tsx";
import type { CardPerson } from "./ProfileCard.tsx";
import { ProfilePlace } from "./ProfilePlace.tsx";
import { useUserCard } from "./userCard.ts";
import { UserProfilePanel } from "./UserProfilePanel.tsx";

/**
 * Someone's profile card outside a server (DM peers). Shows what is known
 * at once and fills in the rest from `GET /api/users/{id}`.
 */
export function UserProfileDialog({
  userId,
  known,
  presence,
  open,
  onClose,
}: {
  userId: string;
  known: CardPerson;
  presence?: PresenceStatus | undefined;
  open: boolean;
  onClose: () => void;
}) {
  const { query, person, nickname, shown } = useUserCard(userId, known, open);
  const t = useT(members);
  const blocked = useBlockedIds().has(userId);
  const place = personCall(
    useCallServers(open && !blocked ? userId : null),
    userId,
  );
  return (
    <PersonProfile
      open={open}
      title={t("profile.title", { name: shown })}
      onClose={onClose}
      card={(showWhole) => (
        <PersonHead
          id={userId}
          person={person}
          shownName={nickname}
          presence={presence}
          onLeave={onClose}
        >
          {place ? (
            <ProfilePlace
              userId={userId}
              place={place}
              named
              onLeave={onClose}
            />
          ) : null}
          <PersonActions
            person={{ id: userId, name: person.name, bot: person.bot }}
            card={query.data}
            reading={query.isFetching}
            showWhole={showWhole}
            onLeave={onClose}
          />
        </PersonHead>
      )}
      whole={
        <UserProfilePanel
          userId={userId}
          known={known}
          presence={presence}
          active={open}
          onClose={onClose}
        />
      }
    />
  );
}

/** Shows the friend picked in another profile (GEL-102). Mounted once in
 * the app shell: that profile closes meanwhile. */
export function ProfileHost() {
  const target = useProfileTarget((state) => state.target);
  useEffect(() => closeProfile, []);
  const friends = useFriends().data?.friends;
  if (!target) return null;
  return (
    <UserProfileDialog
      key={target.id}
      userId={target.id}
      known={target}
      presence={
        friends?.find(({ user }) => user.id === target.id)?.status ?? "x"
      }
      open
      onClose={closeProfile}
    />
  );
}
