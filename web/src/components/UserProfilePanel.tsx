import { serverNow } from "../api/client.ts";
import { BlockButton } from "../blocks/BlockButton.tsx";
import { useBlockedIds } from "../blocks/queries.ts";
import { FriendButton } from "../friends/FriendButton.tsx";
import { NicknameActions } from "../people/NicknameActions.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { members } from "../i18n/catalogs/members.ts";
import { badgesOf } from "../profile/badges.ts";
import { ReportButton } from "../reports/ReportButton.tsx";
import { personCall } from "../voice/activeCalls.ts";
import { useCallServers } from "../voice/useCallServers.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { GhostButton } from "./Modal.tsx";
import { ProfileCardView, type CardPerson } from "./ProfileCard.tsx";
import { ProfilePlace } from "./ProfilePlace.tsx";
import { ProfileDate, ProfileShared } from "./ProfileShared.tsx";
import { useUserCard } from "./userCard.ts";
import { Button } from "./ui/Button.tsx";

/**
 * The body of a DM peer's profile: card, voice place and actions. The
 * profile dialog shows it, and the profile column next to a direct message
 * (GEL-324). `onClose`: the dialog's, with its "Schließen" button.
 */
export function UserProfilePanel({
  userId,
  known,
  presence,
  active,
  onClose,
}: {
  userId: string;
  known: CardPerson;
  presence?: PresenceStatus | undefined;
  /** Shown now: only then is the card fetched. */
  active: boolean;
  onClose?: () => void;
}) {
  const { query, person, self, nickname, shown } = useUserCard(
    userId,
    known,
    active,
  );
  const card = query.data;
  const blocked = useBlockedIds().has(userId);
  const place = personCall(
    useCallServers(active && !blocked ? userId : null),
    userId,
  );
  const t = useT(members);
  const tc = useT(common);
  return (
    <div className="member-profile">
      <ProfileCardView
        id={userId}
        person={person}
        shownName={nickname}
        presence={presence}
        badges={badgesOf(card ?? {}, serverNow())}
        onLeave={onClose}
      />
      {query.isError && !card ? (
        <Button
          size="sm"
          pending={query.isFetching}
          pendingLabel={tc("loading")}
          onClick={() => void query.refetch()}
        >
          {tc("tryAgain")}
        </Button>
      ) : null}
      {card ? (
        <dl className="member-profile__details">
          <ProfileDate label={t("profile.created")} at={card.created_at} />
          <ProfileDate
            label={t("profile.friendsSince")}
            at={card.friends_since}
          />
        </dl>
      ) : null}
      {place ? (
        <ProfilePlace userId={userId} place={place} named onLeave={onClose} />
      ) : null}
      <ProfileShared card={card} onLeave={onClose} />
      <div className="member-profile__actions">
        {self ? null : (
          <>
            {person.bot ? null : (
              <FriendButton
                userId={userId}
                name={shown}
                canFriend={card?.can_friend}
              />
            )}
            <NicknameActions userId={userId} name={person.name} />
            <BlockButton userId={userId} name={shown} />
            {person.bot ? null : (
              <ReportButton userId={userId} name={person.name} />
            )}
          </>
        )}
        {onClose ? (
          <GhostButton onClick={onClose}>{tc("close")}</GhostButton>
        ) : null}
      </div>
    </div>
  );
}
