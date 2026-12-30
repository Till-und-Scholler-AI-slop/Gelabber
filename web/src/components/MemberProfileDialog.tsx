import { serverNow } from "../api/client.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { nameStyle } from "../people/nameStyle.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { useNavigate } from "@tanstack/react-router";
import { useSession } from "../auth/session.ts";
import { useT } from "../i18n/catalog.ts";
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
import { MemberRolePicker, RoleChips } from "./MemberRoles.tsx";
import { PersonActions, PersonHead, PersonProfile } from "./PersonProfile.tsx";
import type { MenuEntry } from "./rowMenuEntries.ts";
import { ProfileCardView, type CardPerson } from "./ProfileCard.tsx";
import { ProfilePlace } from "./ProfilePlace.tsx";
import { ProfileDate, ProfileShared } from "./ProfileShared.tsx";
import { inServer, withCard } from "./profileStyle.ts";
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
  const navigate = useNavigate();
  const showMessages = useMemberMessages(server);
  const channel =
    room && !blocked
      ? server.channels.find((c) => c.id === room.channelId)
      : undefined;
  const self = member?.user_id === me;
  const sessionUser = useSession((s) => s.user);
  // Your own card comes from the session, which every save updates at once.
  // It is read all the same: for what you show here (GEL-94), and for
  // whether an operator shows the badge (GEL-106).
  const { data, isFetching } = useUserProfile(
    memberId,
    Boolean(member),
    server.id,
  );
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
    onClose();
    void navigate({
      to: "/s/$serverId/settings",
      params: { serverId: server.id },
      hash: "server-settings-rollen",
    });
  };

  const extra: MenuEntry[] =
    member && showMessages
      ? [
          {
            kind: "item",
            label: t("profile.messages", { name: member.name }),
            onSelect: () => {
              onClose();
              showMessages(member);
            },
          },
        ]
      : [];
  const style =
    member && person
      ? nameStyle(
          // The session has no tag; your member row does.
          {
            ...person,
            role_ids: member.role_ids,
            ...(self ? { tag: member.tag } : {}),
          },
          server,
        )
      : undefined;
  const place =
    member && channel ? (
      <ProfilePlace
        userId={member.user_id}
        place={{ server, channel, live }}
        onLeave={onClose}
      />
    ) : null;
  const volume =
    member && !self && room && room.channelId === myRoom ? (
      <UserVolumeControl userId={member.user_id} name={member.name} />
    ) : null;
  const actions = (showWhole?: () => void) =>
    member ? (
      <PersonActions
        person={{ id: member.user_id, name: member.name, bot: member.bot }}
        card={card}
        reading={isFetching}
        server={server}
        {...(showWhole ? { showWhole } : {})}
        extra={extra}
        onLeave={onClose}
      />
    ) : null;

  return (
    <PersonProfile
      open={Boolean(member)}
      title={self ? t("profile.own") : t("profile.title", { name: shown })}
      onClose={onClose}
      card={(showWhole) =>
        member && person ? (
          <PersonHead
            id={member.user_id}
            person={here ?? person}
            shownName={shown !== person.name ? shown : undefined}
            nameStyle={style}
            presence={presence}
            onLeave={onClose}
          >
            {place}
            {volume}
            {actions(showWhole)}
          </PersonHead>
        ) : null
      }
      whole={
        member && person ? (
          <div className="member-profile">
            <ProfileCardView
              id={member.user_id}
              person={here ?? person}
              serverProfile={Boolean(here)}
              shownName={shown !== person.name ? shown : undefined}
              nameStyle={style}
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
              onLeave={onClose}
            />
            {actions()}
            {place}
            {volume}
            <dl className="member-profile__details">
              {rolesOf(member, server).length > 0 ? (
                <div className="member-profile__roles">
                  <dt>{t("profile.roles")}</dt>
                  <dd>
                    <RoleChips server={server} roleIds={member.role_ids} />
                  </dd>
                </div>
              ) : null}
              <ProfileDate label={t("profile.since")} at={member.joined_at} />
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
            <ProfileShared card={card} onLeave={onClose} />
          </div>
        ) : null
      }
    />
  );
}
