// `/d/$channelId` for a group conversation (GEL-311): the message pane of
// a DM, the group's members in the header, and no call.

import { useMemo, useState } from "react";

import { useSession } from "../auth/session.ts";
import { DetailsTitle } from "../components/DetailsTitle.tsx";
import { GroupAvatar } from "../components/GroupAvatar.tsx";
import { PlusIcon, UsersIcon } from "../components/Icons.tsx";
import { MessagePane } from "../components/MessagePane.tsx";
import {
  AuthorFrames,
  AuthorStyles,
  OpenProfile,
} from "../components/messagePaneContext.ts";
import { avatarFrames } from "../components/profileStyle.ts";
import { TypingBar } from "../components/TypingBar.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import { AddFriendsDialog, GroupDialog } from "../dms/GroupDialogs.tsx";
import { useConversationName } from "../dms/group.ts";
import type { Conversation, Group } from "../dms/types.ts";
import { useDmsWideSearch } from "../dms/wideSearch.ts";
import { useT } from "../i18n/catalog.ts";
import { dms as dmsCatalog } from "../i18n/catalogs/dms.ts";
import { conversationPath } from "../messages/appLinks.ts";
import { usePlaceTitle } from "../messages/unreadIndicators.ts";
import { useOwnServerTag } from "../discover/serverTag.ts";
import { personalStyles } from "../people/nameStyle.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { PanePersonPlace } from "../people/panePlace.ts";
import { useTypingInput } from "../ws/useLive.ts";

export function GroupChat({
  group,
  dms,
}: {
  group: Group;
  dms: readonly Conversation[];
}) {
  const t = useT(dmsCatalog);
  const me = useSession((s) => s.user);
  const viewer = me?.id ?? "";
  const name = useConversationName()(group);
  const shown = useShownPerson();
  const typing = useTypingInput(group.id, group.id, true);
  const [dialog, setDialog] = useState<"group" | "add" | null>(null);
  // A member's card, from their name in a message or the member list.
  const [profile, setProfile] = useState<string | null>(null);
  usePlaceTitle(name);
  const place = useMemo(
    () => ({ surface: "dm" as const, server: null, mentionIn: group.id }),
    [group.id],
  );
  // Mentions name members only (GEL-311); a deleted account takes none.
  const mentionable = useMemo(
    () =>
      group.members.flatMap((member) =>
        member.deleted
          ? []
          : member.id === me?.id
            ? [
                {
                  id: me.id,
                  name: me.name,
                  username: me.username,
                  avatar_url: me.avatar_url,
                },
              ]
            : [
                {
                  id: member.id,
                  name: member.name,
                  avatar_url: member.avatar_url,
                },
              ],
      ),
    [group.members, me],
  );
  const typists = group.members.map((member) => ({
    user_id: member.id,
    name: shown(member).name,
  }));
  const wideSearch = useDmsWideSearch(dms, mentionable);
  const shownProfile =
    profile === null
      ? undefined
      : (group.members.find((member) => member.id === profile) ??
        (me?.id === profile ? me : undefined));

  // Names take their own style here (GEL-82).
  const ownTag = useOwnServerTag();
  const authorStyles = useMemo(
    () =>
      personalStyles([
        ...group.members.filter((member) => member.id !== me?.id),
        ...(me ? [{ ...me, tag: ownTag }] : []),
      ]),
    [group.members, me, ownTag],
  );
  const authorFrames = useMemo(
    () =>
      avatarFrames(
        [...group.members, ...(me ? [me] : [])].map((one) => [one.id, one]),
      ),
    [group.members, me],
  );

  return (
    <div className="flex min-h-0 flex-1 overflow-hidden">
      <div className="lr-channel-content flex min-w-0 flex-1 flex-col overflow-hidden">
        <div className="relative min-h-0 flex-1">
          <div
            data-testid="message-pane"
            className="absolute inset-0 flex min-h-0 flex-col"
          >
            <AuthorStyles.Provider value={authorStyles}>
              <AuthorFrames.Provider value={authorFrames}>
                <OpenProfile.Provider value={setProfile}>
                  <PanePersonPlace.Provider value={place}>
                    <MessagePane
                      key={group.id}
                      title={
                        <>
                          <button
                            type="button"
                            className="dm-peer-button"
                            aria-haspopup="dialog"
                            aria-label={t("group.membersTitle")}
                            title={t("group.membersTitle")}
                            onClick={() => setDialog("group")}
                          >
                            <GroupAvatar group={group} viewer={viewer} />
                          </button>
                          <h1>
                            <DetailsTitle name={name} />
                          </h1>
                        </>
                      }
                      actions={
                        <>
                          <button
                            type="button"
                            className="lr-header-icon"
                            aria-haspopup="dialog"
                            aria-label={t("group.add")}
                            title={t("group.add")}
                            onClick={() => setDialog("add")}
                          >
                            <PlusIcon size={16} />
                          </button>
                          <button
                            type="button"
                            className="lr-header-icon"
                            aria-haspopup="dialog"
                            aria-label={t("group.membersTitle")}
                            title={t("group.membersTitle")}
                            onClick={() => setDialog("group")}
                          >
                            <UsersIcon size={16} />
                          </button>
                        </>
                      }
                      channelId={group.id}
                      channelName={name}
                      path={conversationPath({ dmId: group.id })}
                      canSend
                      canReact
                      canPin
                      canSendFiles
                      mention=""
                      members={mentionable}
                      start={() => <p>{t("group.startHint")}</p>}
                      wideSearch={wideSearch}
                      notify={{
                        scope: "channel",
                        id: group.id,
                        name,
                        dm: true,
                      }}
                      footer={
                        <TypingBar channelId={group.id} members={typists} />
                      }
                      onDraftChange={typing.onChange}
                      onDraftStop={typing.stop}
                    />
                  </PanePersonPlace.Provider>
                </OpenProfile.Provider>
              </AuthorFrames.Provider>
            </AuthorStyles.Provider>
          </div>
        </div>
      </div>
      <GroupDialog
        group={group}
        open={dialog === "group"}
        onClose={() => setDialog(null)}
        onAdd={() => setDialog("add")}
        onProfile={(id) => {
          setDialog(null);
          setProfile(id);
        }}
      />
      <AddFriendsDialog
        group={group}
        open={dialog === "add"}
        onClose={() => setDialog(null)}
      />
      {shownProfile && !("deleted" in shownProfile && shownProfile.deleted) ? (
        <UserProfileDialog
          userId={shownProfile.id}
          known={{
            name: shownProfile.name,
            avatar_url: shownProfile.avatar_url,
          }}
          open
          onClose={() => setProfile(null)}
        />
      ) : null}
    </div>
  );
}
