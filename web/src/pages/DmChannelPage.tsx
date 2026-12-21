// `/d/$channelId`: same message pane as a text channel, peer in the header.

import { useNavigate, useParams } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { useGonePlace } from "../components/gonePlace.ts";
import { personName } from "../components/personName.ts";
import { useDisplayName } from "../people/nicknames.ts";
import { PanePersonPlace, type PanePlace } from "../people/panePlace.ts";
import { usePersonMenu } from "../people/usePersonMenu.tsx";
import { DetailsTitle } from "../components/DetailsTitle.tsx";
import { MessagePane } from "../components/MessagePane.tsx";
import { OpenProfile } from "../components/messagePaneContext.ts";
import { NoAccess } from "../components/NoAccess.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { PresenceAvatar } from "../components/PresenceAvatar.tsx";
import { TypingBar } from "../components/TypingBar.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import { useLastDm } from "../dms/lastDm.ts";
import { isGoneError } from "../dms/open.ts";
import { DmStart } from "../dms/DmStart.tsx";
import { forgetDm, useDm, useDms, useReopenClosedDm } from "../dms/queries.ts";
import type { DirectMessage } from "../dms/types.ts";
import { presenceOf, usePresenceStore } from "../ws/live.ts";
import { useTypingInput } from "../ws/useLive.ts";
import { notify } from "../components/toasts.ts";
import { usePlaceTitle } from "../messages/unreadIndicators.ts";
import { ClosedBar } from "../blocks/ClosedBar.tsx";
import { RequestBar } from "../friends/RequestsPage.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { dms as dmsCatalog } from "../i18n/catalogs/dms.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { conversationPath } from "../messages/appLinks.ts";
import type { WideSearch } from "../messages/MessageSearch.tsx";

const NO_DMS: readonly DirectMessage[] = [];
const DM_PLACE: PanePlace = { surface: "dm", server: null, mentionIn: null };

export function DmChannelPage() {
  const t = useT(dmsCatalog);
  const { channelId } = useParams({ from: "/workspace/d/$channelId" });
  const client = useQueryClient();
  const navigate = useNavigate();
  const userId = useUserId();
  const { data: dm, error, isFetching, refetch } = useDm(channelId);
  // The list already knows the peer: the conversation opens before its own
  // detail arrives.
  const { data: dms, isError: listFailed } = useDms();
  const shown = dm ?? dms?.find((row) => row.id === channelId);
  const remember = useLastDm((s) => s.remember);
  const forgetLast = useLastDm((s) => s.forget);
  const goneError = isGoneError(error);
  const gone = useGonePlace(
    channelId,
    goneError,
    shown !== undefined,
    dms !== undefined || listFailed,
  );

  useEffect(() => {
    if (dm && userId) remember(userId, dm.id);
  }, [dm, remember, userId]);
  useReopenClosedDm(dm);

  useEffect(() => {
    if (gone !== "lost") return;
    // Same as a vanished server: drop the list row + last-DM, leave, then
    // drop the detail so this still-mounted query does not refetch.
    if (!userId) return;
    // Say why the conversation closed: its peer deleted their account (#519).
    notify(translate(dmsCatalog, "conversation.gone"));
    forgetDm(client, userId, channelId, { keepDetail: true });
    forgetLast(userId, channelId);
    void navigate({ to: "/d", replace: true }).then(() =>
      forgetDm(client, userId, channelId),
    );
  }, [gone, client, channelId, forgetLast, navigate, userId]);

  // A link to a conversation the viewer is not part of.
  if (gone === "noAccess") return <NoAccess />;
  if (goneError) return null;
  // A failed background refetch keeps the conversation that is shown.
  if (error && !shown) {
    return (
      <div className="flex flex-1 items-center justify-center p-8 text-center text-lr-muted">
        <LoadError
          message={t("conversation.loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      </div>
    );
  }
  if (!shown) return <MainSkeleton kind="chat" />;

  return <DmChat dm={shown} dms={dms ?? NO_DMS} />;
}

function DmChat({
  dm,
  dms,
}: {
  dm: DirectMessage;
  dms: readonly DirectMessage[];
}) {
  const t = useT(dmsCatalog);
  const tf = useT(friendsCatalog);
  const typing = useTypingInput(dm.id, dm.id, true);
  // A deleted peer (GEL-291): the conversation stays readable, without a
  // profile and taking nothing new.
  const gone = dm.peer.deleted === true;
  // One's own request took its last message (#563): the composer waits for
  // the answer and keeps its draft (GEL-318).
  const outgoing = dm.request && !dm.request.incoming ? dm.request : undefined;
  const requestFull = outgoing !== undefined && outgoing.remaining <= 0;
  // The viewer's nickname for the peer, if any (GEL-313).
  const name = useDisplayName()(dm.peer);
  const members = [{ user_id: dm.peer.id, name }];
  const status = usePresenceStore((s) =>
    presenceOf(s.byServer, dm.id, dm.peer.id),
  );
  // The peer's, or one's own from "View reactions" (GEL-100).
  const [profile, setProfile] = useState<string | null>(null);
  const me = useSession((s) => s.user);
  const own = profile !== null && profile === me?.id;
  const person = own ? me : dm.peer;
  usePlaceTitle(name);
  const peerMenu = usePersonMenu(dm.peer, {
    surface: "conversation",
    openProfile: () => setProfile(dm.peer.id),
  });
  const mentionable = useMemo(
    () => [
      ...(gone
        ? []
        : [
            {
              id: dm.peer.id,
              name: dm.peer.name,
              avatar_url: dm.peer.avatar_url,
            },
          ]),
      ...(me
        ? [
            {
              id: me.id,
              name: me.name,
              username: me.username,
              avatar_url: me.avatar_url,
            },
          ]
        : []),
    ],
    [gone, dm.peer.id, dm.peer.name, dm.peer.avatar_url, me],
  );
  const navigate = useNavigate();
  const wideSearch: WideSearch = {
    scope: { in: "dms" },
    place: (message) =>
      `@${personName(
        dms.find((row) => row.id === message.channel_id)?.peer ??
          message.author,
      )}`,
    open: (message) =>
      void navigate({
        to: "/d/$channelId",
        params: { channelId: message.channel_id },
        search: { m: message.id },
      }),
    members: [
      ...mentionable,
      ...dms.flatMap(({ peer }) =>
        peer.deleted || peer.id === dm.peer.id
          ? []
          : [{ id: peer.id, name: peer.name, avatar_url: peer.avatar_url }],
      ),
    ],
  };
  const avatar = (
    <PresenceAvatar
      name={dm.peer.name}
      url={dm.peer.avatar_url}
      status={status}
    />
  );

  return (
    <div className="flex min-h-0 flex-1 overflow-hidden">
      <div className="lr-channel-content flex min-w-0 flex-1 flex-col overflow-hidden">
        <div className="relative min-h-0 flex-1">
          <div
            data-testid="message-pane"
            className="absolute inset-0 flex min-h-0 flex-col"
          >
            <OpenProfile.Provider value={setProfile}>
              <PanePersonPlace.Provider value={DM_PLACE}>
                <MessagePane
                  key={dm.id}
                  title={
                    <>
                      {gone ? (
                        <div className="dm-peer-button">{avatar}</div>
                      ) : (
                        <button
                          type="button"
                          className="dm-peer-button"
                          aria-haspopup="dialog"
                          aria-label={t("conversation.profileOf", { name })}
                          title={t("conversation.profileOf", { name })}
                          onClick={() => setProfile(dm.peer.id)}
                          {...peerMenu.trigger}
                        >
                          {avatar}
                        </button>
                      )}
                      <h1>
                        <DetailsTitle name={name} />
                      </h1>
                      {peerMenu.menu}
                    </>
                  }
                  channelId={dm.id}
                  channelName={name}
                  path={conversationPath({ dmId: dm.id })}
                  canSend={
                    !dm.request?.incoming &&
                    !dm.blocked &&
                    !gone &&
                    !requestFull
                  }
                  readOnlyNote={
                    requestFull
                      ? tf("bar.outgoingFull", { name: dm.peer.name })
                      : undefined
                  }
                  canReact={!dm.request?.incoming && !dm.blocked && !gone}
                  canPin={!dm.request?.incoming && !dm.blocked && !gone}
                  canSendFiles={!dm.request && !gone}
                  textOnly={dm.request !== undefined}
                  composer={
                    gone ? (
                      <p
                        className="request-bar request-bar--note"
                        role="status"
                      >
                        {t("conversation.peerDeleted")}
                      </p>
                    ) : dm.blocked ? (
                      <ClosedBar peerId={dm.peer.id} peerName={dm.peer.name} />
                    ) : dm.request?.incoming ? (
                      <RequestBar
                        channelId={dm.id}
                        peerId={dm.peer.id}
                        peerName={dm.peer.name}
                        incoming
                        remaining={dm.request.remaining}
                      />
                    ) : undefined
                  }
                  mention="@"
                  members={mentionable}
                  peer={dm.peer}
                  start={(empty) => (
                    <DmStart
                      dm={dm}
                      empty={empty}
                      onProfile={() => setProfile(dm.peer.id)}
                    />
                  )}
                  wideSearch={wideSearch}
                  notify={{
                    scope: "channel",
                    id: dm.id,
                    name,
                    dm: true,
                  }}
                  footer={
                    <>
                      {outgoing && !requestFull ? (
                        <RequestBar
                          channelId={dm.id}
                          peerId={dm.peer.id}
                          peerName={dm.peer.name}
                          incoming={false}
                          remaining={outgoing.remaining}
                        />
                      ) : null}
                      <TypingBar channelId={dm.id} members={members} />
                    </>
                  }
                  onDraftChange={typing.onChange}
                  onDraftStop={typing.stop}
                />
              </PanePersonPlace.Provider>
            </OpenProfile.Provider>
          </div>
        </div>
      </div>
      {gone && !own ? null : (
        <UserProfileDialog
          userId={person.id}
          known={{ name: person.name, avatar_url: person.avatar_url }}
          presence={own ? undefined : status}
          open={profile !== null}
          onClose={() => setProfile(null)}
        />
      )}
    </div>
  );
}
