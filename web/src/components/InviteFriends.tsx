// The friends in the invite dialog (GEL-123): "Senden" posts the link on
// screen into the direct message with one of them.

import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";

import { takeStamp } from "../auth/scope.ts";
import { friendsShown } from "../friends/list.ts";
import { useFriends } from "../friends/queries.ts";
import type { Friend } from "../friends/types.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { randomUuid } from "../lib/uuid.ts";
import { sendInvite } from "../messages/sendInvite.ts";
import { nameStyle } from "../people/nameStyle.ts";
import { useRawServer } from "../servers/queries.ts";
import { Avatar } from "./Avatar.tsx";
import { SearchIcon } from "./Icons.tsx";
import { LoadError } from "./LoadError.tsx";
import { StyledName } from "./StyledName.tsx";
import { notifyError } from "./toasts.ts";
import { Button } from "./ui/Button.tsx";
import { Input } from "./ui/Input.tsx";

/** More friends than this get a search field. */
const SEARCH_ABOVE = 8;

/** The link's way to one friend; none before the first "Senden". */
type Delivery = { link: string; nonce: string } & (
  { state: "sending" | "sent" } | { state: "failed"; reason: string }
);

export function InviteFriends({
  serverId,
  link,
  onSend,
}: {
  serverId: string;
  /** The link on screen; `null` while another one is being made. */
  link: string | null;
  /** The link is about to go out to someone. */
  onSend: () => void;
}) {
  const t = useT(servers);
  const tf = useT(friendsCatalog);
  const client = useQueryClient();
  const headingId = useId();
  const friends = useFriends();
  const server = useRawServer(serverId);
  const [query, setQuery] = useState("");
  const [deliveries, setDeliveries] = useState<
    Readonly<Record<string, Delivery>>
  >({});
  // Closed while it sends: the link still goes, and a toast says if not.
  const closed = useRef(false);
  useEffect(() => {
    closed.current = false;
    return () => {
      closed.current = true;
    };
  }, []);

  if (friends.isError && !friends.data)
    return (
      <LoadError
        message={tf("list.loadFailed")}
        pending={friends.isFetching}
        onRetry={() => void friends.refetch()}
      />
    );
  // Nobody is offered an invite to a server they may be in already.
  if (!friends.data || server.isPending) return null;
  const listed = friends.data.friends.filter((friend) => !friend.deactivated);
  if (listed.length === 0) return null;

  const members = new Set(server.data?.members.map((m) => m.user_id));
  const searchable = listed.length > SEARCH_ABOVE;
  const rows = searchable ? friendsShown(listed, "all", query) : listed;

  const send = async ({ user }: Friend) => {
    if (link === null) return;
    onSend();
    const before = deliveries[user.id];
    const delivery = {
      link,
      // A new link is a new message.
      nonce: before?.link === link ? before.nonce : randomUuid(),
    };
    const put = (next: Delivery) =>
      setDeliveries((all) => ({ ...all, [user.id]: next }));
    put({ ...delivery, state: "sending" });
    const reason = await sendInvite(
      client,
      takeStamp(),
      user.id,
      link,
      delivery.nonce,
    );
    put(
      reason === null
        ? { ...delivery, state: "sent" }
        : { ...delivery, state: "failed", reason },
    );
    if (reason !== null && closed.current)
      notifyError(
        new Error(reason),
        translate(servers, "invite.notSentTo", { name: user.name }),
      );
  };

  return (
    <section className="invite-friends" aria-labelledby={headingId}>
      <h3 id={headingId} className="invite-panel__caps">
        {t("invite.friends")}
      </h3>
      {searchable ? (
        <div className="invite-friends__search">
          <SearchIcon size={16} aria-hidden="true" />
          <Input
            type="search"
            aria-label={tf("search.label")}
            placeholder={tf("search.label")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </div>
      ) : null}
      {rows.length === 0 ? (
        <p role="status" className="invite-panel__terms">
          {tf("search.none", { query: query.trim() })}
        </p>
      ) : (
        <ul className="invite-friends__list" aria-labelledby={headingId}>
          {rows.map((friend) => (
            <FriendRow
              key={friend.user.id}
              friend={friend}
              member={members.has(friend.user.id)}
              delivery={deliveries[friend.user.id]}
              ready={link !== null}
              onSend={() => void send(friend)}
            />
          ))}
        </ul>
      )}
    </section>
  );
}

function FriendRow({
  friend: { user },
  member,
  delivery,
  ready,
  onSend,
}: {
  friend: Friend;
  member: boolean;
  delivery: Delivery | undefined;
  ready: boolean;
  onSend: () => void;
}) {
  const t = useT(servers);
  const tc = useT(chat);
  return (
    <li className="invite-friends__row">
      <Avatar
        id={user.id}
        name={user.name}
        url={user.avatar_url}
        size="sm"
        decorative
      />
      <span className="invite-friends__name">
        <StyledName style={nameStyle(user)}>{user.name}</StyledName>
        {delivery?.state === "failed" && !member ? (
          <span role="alert" className="ui-field-error">
            {delivery.reason}
          </span>
        ) : (
          <span className="invite-friends__username">@{user.username}</span>
        )}
      </span>
      {member ? (
        <span className="invite-friends__state">{t("invite.member")}</span>
      ) : delivery?.state === "sent" ? (
        <Sent />
      ) : (
        <Button
          size="sm"
          aria-label={t("invite.sendTo", { name: user.name })}
          disabled={!ready}
          pending={delivery?.state === "sending"}
          pendingLabel={tc("row.sending")}
          onClick={onSend}
        >
          {t("invite.send")}
        </Button>
      )}
    </li>
  );
}

/** Takes the place of the pressed button, and its focus with it. */
function Sent() {
  const t = useT(servers);
  const text = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (document.activeElement === document.body)
      text.current?.focus({ preventScroll: true });
  }, []);
  return (
    <span
      ref={text}
      role="status"
      tabIndex={-1}
      className="invite-friends__state"
    >
      {t("invite.sent")}
    </span>
  );
}
