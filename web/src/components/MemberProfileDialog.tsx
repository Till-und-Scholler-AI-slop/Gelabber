import { serverNow } from "../api/client.ts";
import { BlockButton } from "../blocks/BlockButton.tsx";
import { useBlockedIds } from "../blocks/queries.ts";
import { ReportButton } from "../reports/ReportButton.tsx";
import { FriendButton } from "../friends/FriendButton.tsx";
import { NicknameActions } from "../people/NicknameActions.tsx";
import { nameStyle } from "../people/nameStyle.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useRef } from "react";
import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { findCachedDm, useOpenDm } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { members } from "../i18n/catalogs/members.ts";
import { useMemberMessages } from "../messages/useMemberMessages.ts";
import { badgesOf } from "../profile/badges.ts";
import { useUserProfile } from "../profile/queries.ts";
import { can } from "../servers/permissions.ts";
import { rolesOf } from "../servers/roles.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useVoiceRoster, voiceOf } from "../voice/roster.ts";
import { useVoice } from "../voice/session.ts";
import { presenceOf, usePresenceStore } from "../ws/live.ts";
import { ChatIcon } from "./Icons.tsx";
import { MemberActions } from "./MemberActions.tsx";
import { MemberRolePicker, RoleChips } from "./MemberRoles.tsx";
import { GhostButton, Modal } from "./Modal.tsx";
import { ProfileCardView, type CardPerson } from "./ProfileCard.tsx";
import { ProfilePlace } from "./ProfilePlace.tsx";
import { ProfileDate, ProfileShared } from "./ProfileShared.tsx";
import { inServer, withCard } from "./profileStyle.ts";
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
  const blocked = useBlockedIds().has(memberId ?? "");
  const showPerson = useShownPerson();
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
  const channel =
    room && !blocked
      ? server.channels.find((c) => c.id === room.channelId)
      : undefined;
  const self = member?.user_id === me;
  const sessionUser = useSession((s) => s.user);
  // Your own card comes from the session, which every save updates at once.
  // It is read all the same: for what you show here (GEL-94), and for
  // whether an operator shows the badge (GEL-106).
  const { data } = useUserProfile(memberId, Boolean(member), server.id);
  const card = data?.id === memberId ? data : undefined;
  const person: CardPerson | null = member
    ? self && sessionUser
      ? sessionUser
      : withCard(member, card, member.user_id)
    : null;
  const created = (self ? sessionUser : card)?.created_at;
  const here =
    member && person && inServer(person, member, card?.server_profile);
  // As the viewer sees them here: by their nickname for them (GEL-313),
  // else theirs in the server (GEL-91); the card names the account too.
  const shown = showPerson({
    id: memberId ?? "",
    name: person?.name ?? t("profile.someone"),
  }).name;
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
      title={self ? t("profile.own") : t("profile.title", { name: shown })}
      onClose={close}
    >
      {member && person ? (
        <div className="member-profile">
          <ProfileCardView
            id={member.user_id}
            person={here ?? person}
            serverProfile={Boolean(here)}
            shownName={shown !== person.name ? shown : undefined}
            nameStyle={nameStyle(
              // The session has no tag; your member row does.
              {
                ...person,
                role_ids: member.role_ids,
                ...(self ? { tag: member.tag } : {}),
              },
              server,
            )}
            presence={presence}
            badges={badgesOf(
              {
                created_at: created,
                operator: card?.operator,
                owner: member.role === "owner",
                deactivated: person.deactivated,
              },
              serverNow(),
            )}
            onLeave={close}
          />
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
            <ProfileDate label={t("profile.since")} at={member.joined_at} />
            {rolesOf(member, server).length > 0 ? (
              <div className="member-profile__roles">
                <dt>{t("profile.roles")}</dt>
                <dd>
                  <RoleChips server={server} roleIds={member.role_ids} />
                </dd>
              </div>
            ) : null}
            <ProfileDate label={t("profile.created")} at={created} />
            <ProfileDate
              label={t("profile.friendsSince")}
              at={card?.friends_since}
            />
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
            <ProfilePlace
              userId={member.user_id}
              place={{ server, channel, live }}
              onLeave={close}
            />
          ) : null}
          {!self && room && room.channelId === myRoom ? (
            <UserVolumeControl userId={member.user_id} name={member.name} />
          ) : null}
          <ProfileShared card={card} onLeave={close} />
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
            ) : member.bot || card?.can_message === false ? null : (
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
            {self ? null : (
              <>
                {member.bot ? null : (
                  <FriendButton
                    userId={member.user_id}
                    name={shown}
                    canFriend={card?.can_friend}
                  />
                )}
                <NicknameActions userId={member.user_id} name={member.name} />
                <BlockButton userId={member.user_id} name={shown} />
                {member.bot ? null : (
                  <ReportButton
                    userId={member.user_id}
                    name={member.name}
                    server={server.id}
                  />
                )}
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
