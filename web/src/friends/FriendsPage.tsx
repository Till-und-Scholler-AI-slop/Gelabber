// `/d/friends` (#563): the friend list (all · pending), adding a friend by
// username or code, and the signed-in user's own code. The tab comes from
// the address.

import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useId, useState, type FormEvent, type ReactNode } from "react";

import { ApiError } from "../api/client.ts";
import { fieldMessage, fieldMessages } from "../auth/rules.ts";
import { stampHolds, takeStamp, useUserId } from "../auth/scope.ts";
import { normaliseUsername, validateUsername } from "../auth/username.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { confirmAction } from "../components/confirm.ts";
import { PlusIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { PresenceAvatar } from "../components/PresenceAvatar.tsx";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { Input } from "../components/ui/Input.tsx";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { findCachedDm, useOpenDm } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { members as membersCatalog } from "../i18n/catalogs/members.ts";
import {
  activeCalls,
  personCall,
  type CallServer,
  type PersonCall,
} from "../voice/activeCalls.ts";
import { useVoice } from "../voice/session.ts";
import { useCallServers } from "../voice/useCallServers.ts";
import { currentCall } from "../voice/watchLive.ts";
import { ActiveCalls } from "./ActiveCalls.tsx";
import { FriendCodeCard } from "./FriendCodeCard.tsx";
import {
  useAcceptFriend,
  useDeclineFriend,
  useFriends,
  useRemoveFriend,
  useSendFriendRequest,
  useWithdrawFriend,
} from "./queries.ts";
import type { Friend, FriendPerson, FriendRequest } from "./types.ts";
import type { FriendsTab } from "./search.ts";
import "./friends.css";

export function FriendsPage({ tab = "all" }: { tab?: FriendsTab }) {
  const t = useT(friendsCatalog);
  const navigate = useNavigate();
  const { data, isPending, isError, isFetching, refetch } = useFriends({
    live: true,
  });
  const calls = useCallServers(tab === "all" ? "anyone" : null);
  const pendingCount = data ? data.incoming.length : 0;
  const show = (next: FriendsTab) =>
    void navigate({
      to: "/d/friends",
      search: next === "all" ? {} : { tab: next },
      replace: true,
    });

  return (
    <div className="friends-page">
      <header className="friends-page__header">
        <h1>{t("page.title")}</h1>
        <ChipGroup<FriendsTab>
          label={t("tabs.label")}
          value={tab}
          onChange={show}
          options={[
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
      </header>
      <div className="friends-page__body">
        {tab === "all" ? (
          <RunningCalls servers={calls} friends={data?.friends} />
        ) : null}
        {tab === "add" ? (
          <>
            <AddFriend />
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
        ) : tab === "all" ? (
          <FriendRows
            friends={data.friends}
            calls={calls}
            onAdd={() => show("add")}
          />
        ) : (
          <PendingRows incoming={data.incoming} outgoing={data.outgoing} />
        )}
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
  friends,
  calls,
  onAdd,
}: {
  friends: Friend[];
  calls: readonly CallServer[];
  onAdd: () => void;
}) {
  const t = useT(friendsCatalog);
  if (friends.length === 0)
    return (
      <div className="friends-empty">
        <p>{t("list.empty")}</p>
        <Button icon={<PlusIcon size={16} />} onClick={onAdd}>
          {t("add.open")}
        </Button>
      </div>
    );
  return (
    <ul className="friend-list" aria-label={t("tab.all")}>
      {friends.map((friend) => (
        <FriendRow
          key={friend.user.id}
          friend={friend}
          place={personCall(calls, friend.user.id)}
        />
      ))}
    </ul>
  );
}

function FriendRow({
  friend,
  place,
}: {
  friend: Friend;
  place: PersonCall | null;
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
    const ok = await confirmAction({
      title: t("action.removeConfirm", { name: user.name }),
      message: t("action.removeHint"),
      confirmLabel: t("action.remove"),
      tone: "danger",
    });
    if (ok) remove.mutate(user.id);
  };
  return (
    <li className="friend-row">
      <PresenceAvatar name={user.name} url={user.avatar_url} status={status} />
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
        {place ? (
          <>
            {" · "}
            {tm(place.live ? "profile.liveIn" : "profile.inRoom", {
              channel: place.channel.name,
            })}
            {" · "}
            {place.server.name}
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
}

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
      <span>{user.name}</span>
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

function AddFriend() {
  const t = useT(friendsCatalog);
  const id = useId();
  const [target, setTarget] = useState("");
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
    </form>
  );
}
