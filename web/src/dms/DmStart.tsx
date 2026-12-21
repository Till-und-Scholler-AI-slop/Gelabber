// The start of a DM (GEL-289): how the viewer stands to the person, the
// fitting action, "Profil" and "Blockieren"; in an empty conversation one
// click sends a 👋.

import { useRef } from "react";

import { useSession } from "../auth/session.ts";
import { BlockButton } from "../blocks/BlockButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { anniversaryYears } from "../friends/anniversary.ts";
import {
  useAcceptFriend,
  useDeclineFriend,
  useFriends,
  useSendFriendRequest,
  useWithdrawFriend,
} from "../friends/queries.ts";
import type { FriendList } from "../friends/types.ts";
import { useT } from "../i18n/catalog.ts";
import { blocks as blocksCatalog } from "../i18n/catalogs/blocks.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { formatDate } from "../i18n/format.ts";
import { useSendMessage } from "../messages/queries.ts";
import type { DirectMessage } from "./types.ts";

/** `unknown` until the friend list has loaded. */
type DmRelation =
  | { kind: "deleted" }
  | { kind: "blocked" }
  | { kind: "friend"; since: string }
  | { kind: "incoming" }
  | { kind: "outgoing" }
  | { kind: "none" }
  | { kind: "unknown" };

function dmRelation(dm: DirectMessage, list?: FriendList): DmRelation {
  if (dm.peer.deleted) return { kind: "deleted" };
  if (dm.blocked) return { kind: "blocked" };
  if (!list) return { kind: "unknown" };
  const peer = dm.peer.id;
  const friend = list.friends.find((f) => f.user.id === peer);
  if (friend) return { kind: "friend", since: friend.since };
  if (list.incoming.some((r) => r.user.id === peer))
    return { kind: "incoming" };
  if (list.outgoing.some((r) => r.user.id === peer))
    return { kind: "outgoing" };
  return { kind: "none" };
}

/** The viewer may write here: not blocked, no request waits on them, and
 * an own request has messages left. */
const mayWave = (dm: DirectMessage) =>
  !dm.peer.deleted &&
  !dm.blocked &&
  (!dm.request || (!dm.request.incoming && dm.request.remaining > 0));

export function DmStart({
  dm,
  empty,
  onProfile,
}: {
  dm: DirectMessage;
  /** The conversation has no message, pending ones included. */
  empty: boolean;
  onProfile: () => void;
}) {
  const t = useT(chat);
  const tb = useT(blocksCatalog);
  const { data: list } = useFriends();
  const relation = dmRelation(dm, list);
  if (relation.kind === "deleted") return null;
  const name = dm.peer.name;
  const years =
    relation.kind === "friend"
      ? anniversaryYears(relation.since, new Date())
      : null;
  const line =
    relation.kind === "blocked"
      ? tb("composer.blocked", { name })
      : relation.kind === "friend"
        ? t("dmStart.friends", { date: formatDate(relation.since) })
        : relation.kind === "incoming"
          ? t("dmStart.incoming", { name })
          : relation.kind === "outgoing"
            ? t("dmStart.outgoing")
            : null;
  return (
    <>
      {years !== null ? (
        <p>{t("dmStart.anniversary", { count: years })}</p>
      ) : null}
      {line !== null ? <p>{line}</p> : null}
      <div className="lr-history-start__actions">
        <FriendActions relation={relation} peerId={dm.peer.id} />
        <Button size="sm" aria-haspopup="dialog" onClick={onProfile}>
          {t("dmStart.profile")}
        </Button>
        <BlockButton userId={dm.peer.id} name={name} />
      </div>
      {empty && mayWave(dm) ? (
        <div className="lr-history-start__actions">
          <WaveButton channelId={dm.id} />
        </div>
      ) : null}
    </>
  );
}

function FriendActions({
  relation,
  peerId,
}: {
  relation: DmRelation;
  peerId: string;
}) {
  const t = useT(friendsCatalog);
  const send = useSendFriendRequest();
  const accept = useAcceptFriend();
  const decline = useDeclineFriend();
  const withdraw = useWithdrawFriend();
  const busy =
    send.isPending ||
    accept.isPending ||
    decline.isPending ||
    withdraw.isPending;
  switch (relation.kind) {
    case "incoming":
      return (
        <>
          <Button
            size="sm"
            disabled={busy}
            onClick={() => accept.mutate(peerId)}
          >
            {t("action.accept")}
          </Button>
          <Button
            size="sm"
            disabled={busy}
            onClick={() => decline.mutate(peerId)}
          >
            {t("action.decline")}
          </Button>
        </>
      );
    case "outgoing":
      return (
        <Button
          size="sm"
          disabled={busy}
          onClick={() => withdraw.mutate(peerId)}
        >
          {t("action.withdraw")}
        </Button>
      );
    case "none":
      return (
        <Button
          size="sm"
          disabled={busy}
          onClick={() => send.mutate({ user_id: peerId })}
        >
          {t("card.add")}
        </Button>
      );
    default:
      return null;
  }
}

/** Sends "👋" as the composer sends a message. Locked from the click until
 * the send settles, so a double click sends one; the pending row then ends
 * the empty conversation and with it this button. */
function WaveButton({ channelId }: { channelId: string }) {
  const t = useT(chat);
  const user = useSession((s) => s.user);
  const send = useSendMessage(channelId, {
    id: user?.id ?? "",
    name: user?.name ?? "",
    avatar_url: user?.avatar_url ?? null,
  });
  const sending = useRef(false);
  return (
    <Button
      size="sm"
      disabled={!user || send.isPending}
      onClick={() => {
        if (sending.current) return;
        sending.current = true;
        send.mutate(
          { content: "👋" },
          {
            onSettled: () => {
              sending.current = false;
            },
          },
        );
      }}
    >
      {t("dmStart.wave")}
    </Button>
  );
}
