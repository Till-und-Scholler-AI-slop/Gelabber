// What a profile says about the viewer and the person (GEL-102): since when
// they are friends, and the servers and friends both have. The API leaves
// out what the viewer may not see.

import { Link } from "@tanstack/react-router";
import type { CSSProperties, ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import type { MutualServer, PublicProfile, SharedList } from "../auth/types.ts";
import type { FriendPerson } from "../friends/types.ts";
import { useT } from "../i18n/catalog.ts";
import { members } from "../i18n/catalogs/members.ts";
import { formatDate } from "../i18n/format.ts";
import { nameStyle } from "../people/nameStyle.ts";
import { useNicknames } from "../people/nicknames.ts";
import { openProfile } from "../people/requests.ts";
import {
  lastChannelsFor,
  railChannel,
  useLastChannel,
} from "../servers/lastChannel.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { Avatar } from "./Avatar.tsx";
import { tileInitials, tileTint } from "./initials.ts";
import { ServerIconFace } from "./ServerIcon.tsx";
import { StyledName } from "./StyledName.tsx";

/** A row of `.member-profile__details` with a date; none without one. */
export function ProfileDate({
  label,
  at,
}: {
  label: string;
  at: string | null | undefined;
}) {
  const date = at ? new Date(at) : null;
  if (!date || Number.isNaN(date.getTime())) return null;
  return (
    <div>
      <dt>{label}</dt>
      <dd>{formatDate(date, { dateStyle: "medium" })}</dd>
    </div>
  );
}

/** "Gemeinsame Server" and "Gemeinsame Freunde". `onLeave` closes the
 * dialog the profile is in. */
export function ProfileShared({
  card,
  onLeave,
}: {
  card: PublicProfile | undefined;
  onLeave?: (() => void) | undefined;
}) {
  const t = useT(members);
  return (
    <>
      <SharedSection
        title={t("profile.mutualServers")}
        list={card?.mutual_servers}
      >
        {(server) => <ServerEntry server={server} onLeave={onLeave} />}
      </SharedSection>
      <SharedSection
        title={t("profile.mutualFriends")}
        list={card?.mutual_friends}
      >
        {(friend) => <FriendEntry friend={friend} onLeave={onLeave} />}
      </SharedSection>
    </>
  );
}

function SharedSection<T extends { id: string }>({
  title,
  list,
  children,
}: {
  title: string;
  /** Absent from a v0.28 server (remove in v0.30). */
  list: SharedList<T> | undefined;
  children: (item: T) => ReactNode;
}) {
  const t = useT(members);
  if (!list || list.items.length === 0) return null;
  return (
    <section className="profile-shared">
      <h4>{title}</h4>
      <ul aria-label={title}>
        {list.items.map((item) => (
          <li key={item.id}>{children(item)}</li>
        ))}
      </ul>
      {list.more > 0 ? (
        <p>{t("profile.mutualMore", { count: list.more })}</p>
      ) : null}
    </section>
  );
}

function ServerEntry({
  server,
  onLeave,
}: {
  server: MutualServer;
  onLeave: (() => void) | undefined;
}) {
  const userId = useUserId();
  const last = useLastChannel(
    (s) => lastChannelsFor(s.byUser, userId)[server.id],
  );
  const inVoice = useVoiceRoster(
    (s) => Object.keys(s.byServer[server.id] ?? {}).length > 0,
  );
  const channelId = railChannel(last, inVoice);
  return (
    <Link
      className="profile-shared__entry"
      to={channelId ? "/s/$serverId/c/$channelId" : "/s/$serverId"}
      params={
        channelId ? { serverId: server.id, channelId } : { serverId: server.id }
      }
      onClick={onLeave}
    >
      <span
        className="profile-shared__server"
        style={{ "--server-tile": tileTint(server.id) } as CSSProperties}
        aria-hidden="true"
      >
        <ServerIconFace
          url={server.icon_url}
          fallback={tileInitials(server.name)}
        />
      </span>
      <span className="profile-shared__name">{server.name}</span>
    </Link>
  );
}

function FriendEntry({
  friend,
  onLeave,
}: {
  friend: FriendPerson;
  onLeave: (() => void) | undefined;
}) {
  const name = useNicknames().get(friend.id) ?? friend.name;
  return (
    <button
      type="button"
      className="profile-shared__entry"
      aria-haspopup="dialog"
      onClick={() => {
        onLeave?.();
        openProfile(friend);
      }}
    >
      <Avatar
        id={friend.id}
        name={friend.name}
        url={friend.avatar_url}
        decorative
      />
      <StyledName className="profile-shared__name" style={nameStyle(friend)}>
        {name}
      </StyledName>
    </button>
  );
}
