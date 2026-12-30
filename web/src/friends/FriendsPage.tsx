// `/d/friends` (#563): the friend list (online · all · pending), adding a
// friend by username or code, and the signed-in user's own code. The tab
// comes from the address; without one the page picks "Online" or "Alle"
// once the list is in, and a friend link fills in its code (GEL-285).

import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  memo,
  useEffect,
  useId,
  useState,
  type FormEvent,
  type MouseEvent,
  type ReactNode,
} from "react";

import { ApiError } from "../api/client.ts";
import { fieldMessage, fieldMessages } from "../auth/rules.ts";
import { stampHolds, takeStamp, useUserId } from "../auth/scope.ts";
import { normaliseUsername, validateUsername } from "../auth/username.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { PlusIcon, SearchIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { PresenceAvatar } from "../components/PresenceAvatar.tsx";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { Strip } from "../components/ui/Strip.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { Input } from "../components/ui/Input.tsx";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import { findCachedDm, useOpenDm } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { auth as authCatalog } from "../i18n/catalogs/auth.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { members as membersCatalog } from "../i18n/catalogs/members.ts";
import { desktopAppLink } from "../pwa/desktopApp.ts";
import { useInstallation } from "../pwa/install.ts";
import {
  activeCalls,
  personCall,
  type CallServer,
} from "../voice/activeCalls.ts";
import { useVoice } from "../voice/session.ts";
import { useCallServers } from "../voice/useCallServers.ts";
import { currentCall } from "../voice/watchLive.ts";
import { StyledName } from "../components/StyledName.tsx";
import { nameStyle } from "../people/nameStyle.ts";
import { ActiveCalls } from "./ActiveCalls.tsx";
import { friendLinkPath, type FriendCode } from "./code.ts";
import { FriendCodeCard } from "./FriendCodeCard.tsx";
import { statusLine } from "../profile/status.ts";
import { defaultTab, friendsShown } from "./list.ts";
import {
  confirmRemoveFriend,
  useAcceptFriend,
  useDeclineFriend,
  useFriends,
  useRemoveFriend,
  useSendFriendRequest,
  useWithdrawFriend,
} from "./queries.ts";
import type { Friend, FriendPerson, FriendRequest } from "./types.ts";
import type { FriendsSearch, FriendsTab } from "./search.ts";
import "./friends.css";

export function FriendsPage({ tab, code }: FriendsSearch) {
  const t = useT(friendsCatalog);
  const navigate = useNavigate();
  const { data, isPending, isError, isFetching, refetch } = useFriends({
    live: true,
  });
  // Chosen once: from then on the address holds it, so the tab does not
  // change when someone comes online or goes offline.
  const shown = tab ?? (data ? defaultTab(data.friends) : undefined);
  const listed = shown === "online" || shown === "all" ? shown : null;
  // Kept while switching between Online and Alle, not after leaving.
  const [query, setQuery] = useState("");
  const calls = useCallServers(listed ? "anyone" : null);
  const pendingCount = data ? data.incoming.length : 0;
  const show = (next: FriendsTab) =>
    void navigate({
      to: "/d/friends",
      search: { tab: next },
      replace: true,
    });
  useEffect(() => {
    if (!tab && shown)
      void navigate({
        to: "/d/friends",
        search: { tab: shown },
        replace: true,
      });
  }, [tab, shown, navigate]);

  return (
    <div className="friends-page">
      <header className="friends-page__header">
        <h1>{t("page.title")}</h1>
        <Strip<FriendsTab>
          label={t("tabs.label")}
          value={shown ?? null}
          onChange={show}
          options={[
            { value: "online", label: t("tab.online") },
            { value: "all", label: t("tab.all") },
            {
              value: "pending",
              label:
                pendingCount > 0
                  ? `${t("tab.pending")} (${pendingCount})`
                  : t("tab.pending"),
            },
            { value: "add", label: t("tab.add") },
          ]}
        />
        <Link
          to="/settings/$area"
          params={{ area: "privacy" }}
          hash="blocked"
          className="friends-page__blocked"
        >
          {t("blocked.link")}
        </Link>
      </header>
      <div className="friends-page__body">
        {listed ? (
          <RunningCalls servers={calls} friends={data?.friends} />
        ) : null}
        {shown === "add" ? (
          <>
            <AddFriend key={code} code={code} />
            <FriendCodeCard />
          </>
        ) : isPending && !isError ? (
          <MainSkeleton kind="list" />
        ) : isError || !data ? (
          <LoadError
            message={t("list.loadFailed")}
            pending={isFetching}
            onRetry={() => void refetch()}
          />
        ) : shown === "pending" ? (
          <PendingRows incoming={data.incoming} outgoing={data.outgoing} />
        ) : listed ? (
          <FriendRows
            tab={listed}
            friends={data.friends}
            calls={calls}
            query={query}
            onQuery={setQuery}
            onAdd={() => show("add")}
          />
        ) : null}
      </div>
    </div>
  );
}

function RunningCalls({
  servers,
  friends,
}: {
  servers: readonly CallServer[];
  friends: readonly Friend[] | undefined;
}) {
  const id = useUserId();
  const blocked = useBlockedIds();
  const call = useVoice(currentCall);
  const calls = activeCalls(servers, {
    id,
    friends: new Set(friends?.map((friend) => friend.user.id)),
    blocked,
    call,
  });
  return <ActiveCalls calls={calls} />;
}

function FriendRows({
  tab,
  friends,
  calls,
  query,
  onQuery,
  onAdd,
}: {
  tab: "online" | "all";
  friends: Friend[];
  calls: readonly CallServer[];
  query: string;
  onQuery: (query: string) => void;
  onAdd: () => void;
}) {
  const t = useT(friendsCatalog);
  const [profile, setProfile] = useState<Friend | null>(null);
  if (friends.length === 0)
    return (
      <div className="friends-empty">
        <p>{t("list.empty")}</p>
        <Button icon={<PlusIcon size={16} />} onClick={onAdd}>
          {t("add.open")}
        </Button>
      </div>
    );
  const rows = friendsShown(friends, tab, query);
  const typed = query.trim();
  return (
    <>
      <div className="friends-search">
        <SearchIcon size={16} aria-hidden="true" />
        <Input
          type="search"
          aria-label={t("search.label")}
          placeholder={t("search.label")}
          value={query}
          onChange={(event) => onQuery(event.target.value)}
        />
      </div>
      {rows.length === 0 ? (
        <p className="friends-empty" role="status">
          {typed ? t("search.none", { query: typed }) : t("list.nobodyOnline")}
        </p>
      ) : (
        <ul
          className="friend-list"
          aria-label={tab === "online" ? t("tab.online") : t("tab.all")}
        >
          {rows.map((friend) => {
            const place = personCall(calls, friend.user.id);
            return (
              <FriendRow
                key={friend.user.id}
                friend={friend}
                channel={place?.channel.name}
                server={place?.server.name}
                live={place?.live}
                onProfile={setProfile}
              />
            );
          })}
        </ul>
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
  onProfile,
}: {
  friend: Friend;
  channel: string | undefined;
  server: string | undefined;
  live: boolean | undefined;
  onProfile: (friend: Friend) => void;
}) {
  const t = useT(friendsCatalog);
  const tm = useT(membersCatalog);
  const client = useQueryClient();
  const navigate = useNavigate();
  const me = useUserId();
  const openDm = useOpenDm();
  const remove = useRemoveFriend();
  const { user } = friend;
  const status = friend.status ?? "x";
  const message = () => {
    const stamp = takeStamp();
    const go = (id: string) => {
      if (stampHolds(stamp))
        void navigate({ to: "/d/$channelId", params: { channelId: id } });
    };
    const cached = findCachedDm(client, me, user.id);
    if (cached) go(cached.id);
    else openDm.mutate(user.id, { onSuccess: (dm) => go(dm.id) });
  };
  const unfriend = async () => {
    if (await confirmRemoveFriend(user.name)) remove.mutate(user.id);
  };
  // The row opens the conversation, like "Nachricht", which keyboards and
  // screen readers use; its buttons do what they say.
  const rowClick = (event: MouseEvent<HTMLLIElement>) => {
    if (openDm.isPending) return;
    if ((event.target as Element).closest("button, a")) return;
    message();
  };
  return (
    <li className="friend-row is-clickable" onClick={rowClick}>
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
          status={status}
          decoration={friend.avatar_decoration}
          accent={friend.accent_color}
        />
      </button>
      <PersonName user={user}>
        {friend.status ? (
          <>
            {" · "}
            {friend.status === "o"
              ? t("status.online")
              : friend.status === "d"
                ? t("status.dnd")
                : t("status.idle")}
          </>
        ) : null}
        {statusLine(friend) ? (
          <>
            {" · "}
            {statusLine(friend)}
          </>
        ) : null}
        {channel !== undefined ? (
          <>
            {" · "}
            {tm(live ? "profile.liveIn" : "profile.inRoom", { channel })}
            {" · "}
            {server}
          </>
        ) : null}
      </PersonName>
      <span className="friend-row__actions">
        <Button size="sm" disabled={openDm.isPending} onClick={message}>
          {t("action.message")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={remove.isPending}
          onClick={() => void unfriend()}
        >
          {t("action.remove")}
        </Button>
      </span>
    </li>
  );
});

/** A row's name over "@lena", with what else is said of the person. */
function PersonName({
  user,
  children,
}: {
  user: FriendPerson;
  children?: ReactNode;
}) {
  return (
    <span className="friend-row__name">
      <StyledName style={nameStyle(user)}>{user.name}</StyledName>
      <span className="friend-row__detail">
        @{user.username}
        {children}
      </span>
    </span>
  );
}

function PendingRows({
  incoming,
  outgoing,
}: {
  incoming: FriendRequest[];
  outgoing: FriendRequest[];
}) {
  const t = useT(friendsCatalog);
  const accept = useAcceptFriend();
  const decline = useDeclineFriend();
  const withdraw = useWithdrawFriend();
  if (incoming.length === 0 && outgoing.length === 0)
    return <p className="friends-empty">{t("pending.empty")}</p>;
  return (
    <>
      {incoming.length > 0 ? (
        <section aria-labelledby="friends-incoming">
          <h2 id="friends-incoming" className="friends-section-title">
            {t("pending.incoming")}
          </h2>
          <ul className="friend-list">
            {incoming.map((request) => (
              <li key={request.user.id} className="friend-row">
                <PresenceAvatar
                  id={request.user.id}
                  name={request.user.name}
                  url={request.user.avatar_url}
                  status="x"
                />
                <PersonName user={request.user} />
                <span className="friend-row__actions">
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={accept.isPending}
                    onClick={() => accept.mutate(request.user.id)}
                  >
                    {t("action.accept")}
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={decline.isPending}
                    onClick={() => decline.mutate(request.user.id)}
                  >
                    {t("action.decline")}
                  </Button>
                </span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {outgoing.length > 0 ? (
        <section aria-labelledby="friends-outgoing">
          <h2 id="friends-outgoing" className="friends-section-title">
            {t("pending.outgoing")}
          </h2>
          <ul className="friend-list">
            {outgoing.map((request) => (
              <li key={request.user.id} className="friend-row">
                <PresenceAvatar
                  id={request.user.id}
                  name={request.user.name}
                  url={request.user.avatar_url}
                  status="x"
                />
                <PersonName user={request.user} />
                <span className="friend-row__actions">
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={withdraw.isPending}
                    onClick={() => withdraw.mutate(request.user.id)}
                  >
                    {t("action.withdraw")}
                  </Button>
                </span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </>
  );
}

/** The API's fields whose errors "Hinzufügen" shows at its one input. */
const TARGET_FIELDS = ["username", "code"] as const;

/** `code`: from a friend link; it waits in the field to be sent. */
function AddFriend({ code }: { code: FriendCode | undefined }) {
  const t = useT(friendsCatalog);
  const ta = useT(authCatalog);
  const id = useId();
  const navigate = useNavigate();
  const desktop = useInstallation((state) => state.desktop);
  const [target, setTarget] = useState<string>(code ?? "");
  const [error, setError] = useState<string | null>(null);
  const send = useSendFriendRequest(TARGET_FIELDS);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    const typed = target.trim();
    if (!typed) return;
    // A dash or a space is in no username. A code typed without its dash
    // goes as a username; the API reads it as a code too.
    const byCode = /[-\s]/.test(typed);
    const problem = byCode ? null : validateUsername(typed);
    setError(problem && fieldMessage("username", problem));
    if (problem) return;
    send.mutate(
      byCode ? { code: typed } : { username: normaliseUsername(typed) },
      {
        onSuccess: (answer) => {
          setTarget("");
          // Sent: a reload must not fill the link's code in again.
          if (code)
            void navigate({
              to: "/d/friends",
              search: { tab: "add" },
              replace: true,
            });
          notify(
            answer.status === "friends"
              ? t("add.friends", { name: answer.peer.name })
              : t("add.sent", { name: answer.peer.name }),
          );
        },
        onError: (err) => {
          if (!(err instanceof ApiError)) return;
          const messages = fieldMessages(err.fields);
          setError(messages.username ?? messages.code ?? null);
        },
      },
    );
  };
  return (
    <form className="friend-add" onSubmit={submit} noValidate>
      <h2>{t("add.title")}</h2>
      <FormField
        id={id}
        label={t("add.label")}
        hint={t("add.hint")}
        error={error}
      >
        <div className="friend-add__row">
          <Input
            id={id}
            value={target}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            placeholder="@lena" // i18n-ok: the shape of a username
            invalid={Boolean(error)}
            onChange={(event) => {
              setTarget(event.target.value);
              setError(null);
            }}
          />
          <Button
            type="submit"
            variant="primary"
            disabled={send.isPending || !target.trim()}
          >
            {t("add.submit")}
          </Button>
        </div>
      </FormField>
      {code && desktop ? (
        // The app sends only after its own click, like this page.
        <a
          href={desktopAppLink(location.host, friendLinkPath(code))}
          className={buttonClass({ variant: "ghost", size: "sm" })}
        >
          {ta("invite.openInDesktopApp")}
        </a>
      ) : null}
    </form>
  );
}
