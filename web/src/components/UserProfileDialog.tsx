import { useEffect } from "react";

import { useFriends } from "../friends/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import { closeProfile, useProfileTarget } from "../people/requests.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { Modal } from "./Modal.tsx";
import type { CardPerson } from "./ProfileCard.tsx";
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
  const { shown } = useUserCard(userId, known, open);
  const t = useT(members);
  return (
    <Modal
      open={open}
      title={t("profile.title", { name: shown })}
      onClose={onClose}
    >
      <UserProfilePanel
        userId={userId}
        known={known}
        presence={presence}
        active={open}
        onClose={onClose}
      />
    </Modal>
  );
}

/** Shows the friend picked in another profile (GEL-102). Mounted once in
 * the app shell: that profile closes meanwhile. */
export function ProfileHost() {
  const target = useProfileTarget((state) => state.target);
  // Not carried over to the next account signed in.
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
