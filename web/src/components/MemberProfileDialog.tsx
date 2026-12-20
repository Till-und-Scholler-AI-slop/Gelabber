import { BlockButton } from "../blocks/BlockButton.tsx";
import { ReportButton } from "../reports/ReportButton.tsx";
import { FriendButton } from "../friends/FriendButton.tsx";
import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useRef } from "react";
import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { findCachedDm, useOpenDm } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { members } from "../i18n/catalogs/members.ts";
import { formatDate } from "../i18n/format.ts";
import { useMemberMessages } from "../messages/useMemberMessages.ts";
import { useUserProfile } from "../profile/queries.ts";
import { can } from "../servers/permissions.ts";
import { rolesOf } from "../servers/roles.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useVoiceRoster, voiceOf } from "../voice/roster.ts";
import { useVoice } from "../voice/session.ts";
import { useWatchLive } from "../voice/useWatchLive.ts";
import { presenceOf, usePresenceStore } from "../ws/live.ts";
import { ChatIcon, LiveIcon, SpeakerIcon } from "./Icons.tsx";
import { MemberActions } from "./MemberActions.tsx";
import { MemberRoleChips, MemberRolePicker } from "./MemberRoles.tsx";
import { GhostButton, Modal } from "./Modal.tsx";
import { ProfileCardView, type CardPerson } from "./ProfileCard.tsx";
import { withCard } from "./profileStyle.ts";
import { Button } from "./ui/Button.tsx";
import { UserVolumeControl } from "./UserVolumeControl.tsx";

export function MemberProfileDialog({
  server,
  memberId,
  onClose,
}: {
  server: ServerDetail;
  memberId: string | null;
  onClose: () => void;
}) {
  const t = useT(members);
  const tc = useT(common);
  const me = useSession((s) => s.user?.id);
  const member = server.members.find((person) => person.user_id === memberId);
  const presence = usePresenceStore((s) =>
    presenceOf(s.byServer, server.id, memberId ?? ""),
  );
  const room = useVoiceRoster((s) =>
    voiceOf(s.byServer, server.id, memberId ?? ""),
  );
  const live = useVoiceRoster((s) =>
    Boolean(room && s.live[server.id]?.[room.channelId]?.[memberId ?? ""]),
  );
  const offer = useWatchLive(server, {
    userId: memberId ?? "",
    channelId: room?.channelId ?? null,
    live,
  });
  // Whose volume you can set: someone you are in a voice room with.
  const myRoom = useVoice((s) =>
    s.status === "joined" && s.serverId === server.id ? s.channelId : null,
  );
  const client = useQueryClient();
  const navigate = useNavigate();
  const openDm = useOpenDm();
  const showMessages = useMemberMessages(server);
  const request = useRef(0);
  useEffect(
    () => () => {
      request.current += 1;
    },
    [memberId],
  );
  const close = () => {
    request.current += 1;
    onClose();
  };
  const message = () => {
    if (!member || !me || member.user_id === me) return;
    const stamp = takeStamp();
    const current = ++request.current;
    const go = (id: string) => {
      if (!stampHolds(stamp) || current !== request.current) return;
      close();
      void navigate({ to: "/d/$channelId", params: { channelId: id } });
    };
    const cached = findCachedDm(client, me, member.user_id);
    if (cached) go(cached.id);
    else openDm.mutate(member.user_id, { onSuccess: (dm) => go(dm.id) });
  };
  const channel = room
    ? server.channels.find((c) => c.id === room.channelId)
    : undefined;
  const joinedAt = member ? new Date(member.joined_at) : null;
  const self = member?.user_id === me;
  const sessionUser = useSession((s) => s.user);
  // Your own card comes from the session, which every save updates at once.
  const { data: card } = useUserProfile(memberId, Boolean(member) && !self);
  const person: CardPerson | null = member
    ? self && sessionUser
      ? sessionUser
      : withCard(member, card, member.user_id)
    : null;
  const createdAt = self
    ? sessionUser?.created_at
    : card?.id === memberId
      ? card?.created_at
      : undefined;
  const created = createdAt ? new Date(createdAt) : null;
  const manageRoles = () => {
    close();
    void navigate({
      to: "/s/$serverId/settings",
      params: { serverId: server.id },
      hash: "server-settings-rollen",
    });
  };

  return (
    <Modal
      open={Boolean(member)}
      title={
        self
          ? t("profile.own")
          : t("profile.title", {
              name: member?.name ?? t("profile.someone"),
            })
      }
      onClose={close}
    >
      {member && person ? (
        <div className="member-profile">
          <ProfileCardView person={person} presence={presence} />
          <dl className="member-profile__details">
            <div>
              <dt>{t("profile.server")}</dt>
              <dd>{server.name}</dd>
            </div>
            <div>
              <dt>{t("profile.membership")}</dt>
              <dd>
                {member.role === "owner"
                  ? t("profile.owner")
                  : t("profile.member")}
              </dd>
            </div>
            {joinedAt && !Number.isNaN(joinedAt.getTime()) ? (
              <div>
                <dt>{t("profile.since")}</dt>
                <dd>{formatDate(joinedAt, { dateStyle: "medium" })}</dd>
              </div>
            ) : null}
            {rolesOf(member, server).length > 0 ? (
              <div className="member-profile__roles">
                <dt>{t("profile.roles")}</dt>
                <dd>
                  <MemberRoleChips server={server} member={member} />
                </dd>
              </div>
            ) : null}
            {created && !Number.isNaN(created.getTime()) ? (
              <div>
                <dt>{t("profile.created")}</dt>
                <dd>{formatDate(created, { dateStyle: "medium" })}</dd>
              </div>
            ) : null}
          </dl>
          {member.role !== "owner" && can(server, "manage_server") ? (
            <div className="member-profile__edit-roles">
              <MemberRolePicker
                server={server}
                member={member}
                onManage={manageRoles}
                trigger="button"
              />
            </div>
          ) : null}
          {channel ? (
            <div className="member-profile__place">
              <Link
                className="member-profile__room"
                to="/s/$serverId/c/$channelId"
                params={{ serverId: server.id, channelId: channel.id }}
                onClick={close}
              >
                {live ? <LiveIcon size={20} /> : <SpeakerIcon size={20} />}
                {t(live ? "profile.liveIn" : "profile.inRoom", {
                  channel: channel.name,
                })}
              </Link>
              {offer ? (
                <Button
                  size="sm"
                  onClick={() => {
                    close();
                    offer.watch();
                  }}
                >
                  {offer.label}
                </Button>
              ) : null}
            </div>
          ) : null}
          {!self && room && room.channelId === myRoom ? (
            <UserVolumeControl userId={member.user_id} name={member.name} />
          ) : null}
          <div className="member-profile__actions">
            {self ? (
              <Link
                className="lr-primary"
                to="/settings/$area"
                params={{ area: "profile" }}
                onClick={close}
              >
                {t("profile.edit")}
              </Link>
            ) : (
              <button
                type="button"
                className="lr-primary"
                onClick={message}
                disabled={openDm.isPending}
              >
                <ChatIcon size={19} />
                {openDm.isPending ? t("profile.opening") : t("profile.message")}
              </button>
            )}
            {showMessages ? (
              <Button
                onClick={() => {
                  close();
                  showMessages(member);
                }}
              >
                {t("profile.messages", { name: member.name })}
              </Button>
            ) : null}
            {self ? null : <FriendButton userId={member.user_id} />}
            {self ? null : (
              <>
                <BlockButton userId={member.user_id} name={member.name} />
                <ReportButton userId={member.user_id} name={member.name} />
              </>
            )}
            <GhostButton onClick={close}>{tc("close")}</GhostButton>
          </div>
          <MemberActions server={server} member={member} />
        </div>
      ) : null}
    </Modal>
  );
}
