import { useSession } from "../auth/store.ts";
import { BlockButton } from "../blocks/BlockButton.tsx";
import { useBlockedIds } from "../blocks/queries.ts";
import { FriendButton } from "../friends/FriendButton.tsx";
import { NicknameActions } from "../people/NicknameActions.tsx";
import { useNicknames } from "../people/nicknames.ts";
import { useUserProfile } from "../profile/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { members } from "../i18n/catalogs/members.ts";
import { ReportButton } from "../reports/ReportButton.tsx";
import { personCall } from "../voice/activeCalls.ts";
import { useCallServers } from "../voice/useCallServers.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { GhostButton, Modal } from "./Modal.tsx";
import { ProfileCardView, type CardPerson } from "./ProfileCard.tsx";
import { ProfilePlace } from "./ProfilePlace.tsx";
import { withCard } from "./profileStyle.ts";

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
  const { data: card } = useUserProfile(userId, open);
  const person = withCard(known, card, userId);
  const self = useSession((state) => state.user?.id) === userId;
  const blocked = useBlockedIds().has(userId);
  const place = personCall(
    useCallServers(open && !blocked ? userId : null),
    userId,
  );
  // The viewer's nickname for them (GEL-313).
  const nickname = useNicknames().get(userId);
  const shown = self ? person.name : (nickname ?? person.name);
  const t = useT(members);
  const tc = useT(common);
  return (
    <Modal
      open={open}
      title={t("profile.title", { name: shown })}
      onClose={onClose}
    >
      <div className="member-profile">
        <ProfileCardView
          person={person}
          nickname={self ? undefined : nickname}
          presence={presence}
        />
        {place ? (
          <ProfilePlace userId={userId} place={place} named onLeave={onClose} />
        ) : null}
        <div className="member-profile__actions">
          {self ? null : (
            <>
              <FriendButton
                userId={userId}
                name={shown}
                canFriend={card?.can_friend}
              />
              <NicknameActions userId={userId} name={person.name} />
              <BlockButton userId={userId} name={shown} />
              <ReportButton userId={userId} name={person.name} />
            </>
          )}
          <GhostButton onClick={onClose}>{tc("close")}</GhostButton>
        </div>
      </div>
    </Modal>
  );
}
