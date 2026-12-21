import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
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
