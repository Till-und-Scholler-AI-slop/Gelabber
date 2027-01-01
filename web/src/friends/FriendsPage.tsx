// `/d/friends`, "Leute" (#563): who asks to be friends or to write, the
// running calls, and the friends, online first. Adding a friend is a dialog
// over it; a friend link opens it with its code in the field (GEL-285).

import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { memo, useId, useState, type MouseEvent, type ReactNode } from "react";

import { stampHolds, takeStamp, useUserId } from "../auth/scope.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import {
  ChatIcon,
  MoreIcon,
  PhoneIcon,
  PlusIcon,
  SearchIcon,
} from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { Modal } from "../components/Modal.tsx";
import { MoreButton } from "../components/MoreButton.tsx";
import { PresenceAvatar } from "../components/PresenceAvatar.tsx";
import { latePicture } from "../components/latePicture.ts";
import { rowMenuKeys, useRowMenu } from "../components/rowMenuTrigger.ts";
import { StyledName } from "../components/StyledName.tsx";
import { Button } from "../components/ui/Button.tsx";
import { EmptyPage } from "../components/ui/EmptyPage.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import { findCachedDm, useOpenDm } from "../dms/queries.ts";
import type { DirectMessage } from "../dms/types.ts";
import { useT } from "../i18n/catalog.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { members as membersCatalog } from "../i18n/catalogs/members.ts";
import { voice as voiceCatalog } from "../i18n/catalogs/voice.ts";
import { nameStyle } from "../people/nameStyle.ts";
import { PersonRowMenu } from "../people/PersonRowMenu.tsx";
import { statusLine } from "../profile/status.ts";
import {
  activeCalls,
  personCall,
  type CallServer,
} from "../voice/activeCalls.ts";
import { joinCall } from "../voice/joinChannel.ts";
import { useVoice } from "../voice/session.ts";
import { useCallServers } from "../voice/useCallServers.ts";
import { currentCall } from "../voice/watchLive.ts";
import { ActiveCalls } from "./ActiveCalls.tsx";
import { AddFriend } from "./AddFriend.tsx";
import { FriendCodeCard } from "./FriendCodeCard.tsx";
import { friendsMatching, isOnline } from "./list.ts";
import { RequestRow } from "./MessageRequests.tsx";
import {
  useAcceptFriend,
  useDeclineFriend,
  useDmRequests,
  useFriends,
  useWithdrawFriend,
} from "./queries.ts";
import type { FriendsSearch } from "./search.ts";
import type { Friend, FriendPerson, FriendRequest } from "./types.ts";
import "./friends.css";

export function FriendsPage({ tab, code }: FriendsSearch) {
  const t = useT(friendsCatalog);
  const navigate = useNavigate();
  const list = useFriends({ live: true });
  const requests = useDmRequests();
  const [query, setQuery] = useState("");
  const [sent, setSent] = useState(false);
  const calls = useRunningCalls(list.data?.friends);
  const showAdd = (open: boolean) =>
    void navigate({
      to: "/d/friends",
      search: open ? { tab: "add" } : {},
      replace: true,
    });

  const { data } = list;
  const asking = (data?.incoming.length ?? 0) + (requests.data?.length ?? 0);
  const alone =
    data?.friends.length === 0 &&
    !requests.isPending &&
    !requests.isError &&
    asking === 0 &&
    calls.running.length === 0;
  const add = (
    <Button
      size={alone ? "md" : "sm"}
      variant={alone ? "primary" : "secondary"}
      icon={<PlusIcon size={16} />}
      onClick={() => showAdd(true)}
    >
      {t("add.open")}
    </Button>
  );

  return (
    <div className="friends-page">
      <header className="friends-page__header">
        <h1>{t("page.title")}</h1>
        {alone ? null : add}
        <MoreButton
          label={t("page.more")}
          entries={[
            {
              kind: "item",
              label: t("sent.title"),
              onSelect: () => setSent(true),
            },
            {
              kind: "item",
              label: t("blocked.link"),
              onSelect: () =>
                void navigate({
                  to: "/settings/$area",
                  params: { area: "privacy" },
                  hash: "blocked",
                }),
            },
          ]}
        />
      </header>
      {alone ? (
        <EmptyPage title={t("list.empty")}>{add}</EmptyPage>
      ) : (
        <div className="friends-page__body">
          {data && data.friends.length > 0 ? (
            <div className="friends-search">
              <SearchIcon size={16} aria-hidden="true" />
              <Input
                type="search"
                aria-label={t("search.label")}
                placeholder={t("search.label")}
                value={query}
                onChange={(event) => setQuery(event.target.value)}
              />
            </div>
          ) : null}
          {requests.isError && !requests.data ? (
            <LoadError
              message={t("requests.loadFailed")}
              pending={requests.isFetching}
              onRetry={() => void requests.refetch()}
            />
          ) : null}
          {/* A search is for one of the friends. */}
          {query.trim() ? null : (
            <>
              {asking > 0 ? (
                <Group title={t("group.requests")}>
                  {data?.incoming.map((request) => (
                    <FriendRequestRow key={request.user.id} request={request} />
                  ))}
                  {requests.data?.map((request) => (
                    <RequestRow key={request.id} request={request} />
                  ))}
                </Group>
              ) : null}
              <ActiveCalls calls={calls.running} />
            </>
          )}
          {data ? (
            <FriendGroups
              friends={data.friends}
              calls={calls.servers}
              query={query}
            />
          ) : list.isError ? (
            <LoadError
              message={t("list.loadFailed")}
              pending={list.isFetching}
              onRetry={() => void list.refetch()}
            />
          ) : (
            <MainSkeleton kind="list" />
          )}
        </div>
      )}
      <Modal
        open={tab === "add"}
        onClose={() => showAdd(false)}
        title={t("add.title")}
      >
        {tab === "add" ? (
          <>
            <AddFriend key={code} code={code} />
            <FriendCodeCard />
          </>
        ) : null}
      </Modal>
      <Modal open={sent} onClose={() => setSent(false)} title={t("sent.title")}>
        {sent ? <SentRequests outgoing={data?.outgoing ?? []} /> : null}
      </Modal>
    </div>
  );
}

function useRunningCalls(friends: readonly Friend[] | undefined) {
  const servers = useCallServers("anyone");
  const id = useUserId();
  const blocked = useBlockedIds();
  const call = useVoice(currentCall);
  return {
    servers,
    running: activeCalls(servers, {
      id,
      friends: new Set(friends?.map((friend) => friend.user.id)),
      blocked,
      call,
    }),
  };
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id}>
      <h2 id={id} className="friends-section-title">
        {title}
      </h2>
      <ul className="friend-list" aria-labelledby={id}>
        {children}
      </ul>
    </section>
  );
}

function FriendGroups({
  friends,
  calls,
  query,
}: {
  friends: readonly Friend[];
  calls: readonly CallServer[];
  query: string;
}) {
  const t = useT(friendsCatalog);
  const [profile, setProfile] = useState<Friend | null>(null);
  const rows = friendsMatching(friends, query);
  const typed = query.trim();
  const groups = [
    { title: t("status.online"), rows: rows.filter(isOnline) },
    { title: t("group.offline"), rows: rows.filter((f) => !isOnline(f)) },
  ];
  if (typed && rows.length === 0)
    return (
      <p className="friends-none" role="status">
        {t("search.none", { query: typed })}
      </p>
    );
  return (
    <>
      {groups.map((group, groupIndex) =>
        group.rows.length === 0 ? null : (
          <Group key={group.title} title={group.title}>
            {group.rows.map((friend, index) => {
              const place = personCall(calls, friend.user.id);
              return (
                <FriendRow
                  key={friend.user.id}
                  friend={friend}
                  channel={place?.channel.name}
                  server={place?.server.name}
                  live={place?.live}
                  // Below the friends online come those offline.
                  lazyPicture={latePicture(
                    groupIndex === 0 ? index : groups[0]!.rows.length + index,
                  )}
                  onProfile={setProfile}
                />
              );
            })}
          </Group>
        ),
      )}
      {profile ? (
        <UserProfileDialog
          userId={profile.user.id}
          known={{
            name: profile.user.name,
            avatar_url: profile.user.avatar_url,
          }}
          presence={profile.status ?? "x"}
          open
          onClose={() => setProfile(null)}
        />
      ) : null}
    </>
  );
}

/** `channel`, `server`, `live`: the call they are in, as plain values, so
 * that a row is drawn again only when what it shows changes. */
const FriendRow = memo(function FriendRow({
  friend,
  channel,
  server,
  live,
  lazyPicture,
  onProfile,
}: {
  friend: Friend;
  channel: string | undefined;
  server: string | undefined;
  live: boolean | undefined;
  lazyPicture: boolean;
  onProfile: (friend: Friend) => void;
}) {
  const t = useT(friendsCatalog);
  const tm = useT(membersCatalog);
  const tv = useT(voiceCatalog);
  const client = useQueryClient();
  const navigate = useNavigate();
  const me = useUserId();
  const openDm = useOpenDm();
  const menu = useRowMenu();
  const { user } = friend;
  /** Their conversation, opened first if there is none yet. */
  const withDm = (then: (dm: DirectMessage) => void) => {
    const stamp = takeStamp();
    const cached = findCachedDm(client, me, user.id);
    if (cached) then(cached);
    else
      openDm.mutate(user.id, {
        onSuccess: (dm) => {
          if (stampHolds(stamp)) then(dm);
        },
      });
  };
  const show = (dm: DirectMessage) =>
    void navigate({ to: "/d/$channelId", params: { channelId: dm.id } });
  const message = () => withDm(show);
  const call = () =>
    withDm((dm) => {
      show(dm);
      if (dm.callable)
        joinCall({
          serverId: dm.id,
          channelId: dm.id,
          channelName: user.name,
          ring: true,
        });
    });
  // The row opens the conversation, like "Nachricht", which keyboards and
  // screen readers use; its buttons do what they say.
  const rowClick = (event: MouseEvent<HTMLLIElement>) => {
    if (openDm.isPending) return;
    if ((event.target as Element).closest("button, a")) return;
    message();
  };
  const said =
    channel === undefined
      ? [
          friend.status === "d"
            ? t("status.dnd")
            : friend.status === "i"
              ? t("status.idle")
              : null,
          statusLine(friend),
        ]
      : [tm(live ? "profile.liveIn" : "profile.inRoom", { channel }), server];
  return (
    <li
      className="friend-row is-clickable"
      onClick={rowClick}
      {...rowMenuKeys(menu.show)}
    >
      <button
        type="button"
        className="friend-row__avatar"
        aria-haspopup="dialog"
        aria-label={t("action.profile", { name: user.name })}
        title={t("action.profile", { name: user.name })}
        onClick={() => onProfile(friend)}
      >
        <PresenceAvatar
          id={user.id}
          name={user.name}
          url={user.avatar_url}
          status={friend.status ?? "x"}
          decoration={friend.avatar_decoration}
          accent={friend.accent_color}
          lazy={lazyPicture}
        />
      </button>
      <PersonName user={user}>{said.filter(Boolean).join(", ")}</PersonName>
      <span className="friend-row__actions">
        <IconButton
          size="sm"
          icon={<ChatIcon size={18} />}
          label={t("action.messageTo", { name: user.name })}
          disabled={openDm.isPending}
          onClick={message}
        />
        <IconButton
          size="sm"
          icon={<PhoneIcon size={18} />}
          label={`${tv("call.start")}: ${user.name}`}
          disabled={openDm.isPending}
          onClick={call}
        />
        <IconButton
          size="sm"
          icon={<MoreIcon size={18} />}
          label={t("action.more", { name: user.name })}
          aria-haspopup="menu"
          aria-expanded={menu.open}
          onClick={(event) => menu.show(event.currentTarget)}
        />
      </span>
      {menu.open ? (
        <PersonRowMenu
          person={user}
          place={{ surface: "dm-row", openProfile: () => onProfile(friend) }}
          anchor={menu.anchor}
          onClose={menu.close}
        />
      ) : null}
    </li>
  );
});

/** A row's name beside "@lena", over what else is said of the person. */
function PersonName({
  user,
  children,
}: {
  user: FriendPerson;
  children?: ReactNode;
}) {
  return (
    <span className="friend-row__name">
      <span>
        <StyledName style={nameStyle(user)}>{user.name}</StyledName>{" "}
        <small className="friend-row__handle">@{user.username}</small>
      </span>
      {children ? <span className="friend-row__detail">{children}</span> : null}
    </span>
  );
}

function FriendRequestRow({ request: { user } }: { request: FriendRequest }) {
  const t = useT(friendsCatalog);
  const accept = useAcceptFriend();
  const decline = useDeclineFriend();
  return (
    <li className="friend-row">
      <PresenceAvatar
        id={user.id}
        name={user.name}
        url={user.avatar_url}
        status="x"
      />
      <PersonName user={user}>{t("request.wantsFriend")}</PersonName>
      <span className="friend-row__actions">
        <Button
          size="sm"
          disabled={accept.isPending}
          onClick={() => accept.mutate(user.id)}
        >
          {t("action.accept")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={decline.isPending}
          onClick={() => decline.mutate(user.id)}
        >
          {t("action.decline")}
        </Button>
      </span>
    </li>
  );
}

function SentRequests({ outgoing }: { outgoing: readonly FriendRequest[] }) {
  const t = useT(friendsCatalog);
  const withdraw = useWithdrawFriend();
  if (outgoing.length === 0)
    return <p className="friends-none">{t("sent.empty")}</p>;
  return (
    <ul className="friend-list">
      {outgoing.map(({ user }) => (
        <li key={user.id} className="friend-row">
          <PresenceAvatar
            id={user.id}
            name={user.name}
            url={user.avatar_url}
            status="x"
          />
          <PersonName user={user} />
          <span className="friend-row__actions">
            <Button
              size="sm"
              variant="ghost"
              disabled={withdraw.isPending}
              onClick={() => withdraw.mutate(user.id)}
            >
              {t("action.withdraw")}
            </Button>
          </span>
        </li>
      ))}
    </ul>
  );
}
