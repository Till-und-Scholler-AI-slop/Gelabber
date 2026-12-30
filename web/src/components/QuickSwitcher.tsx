// Strg/⌘+K: jump to any server, channel, person or setting by typing part
// of its name. With nothing typed it lists what is unread first, then the
// places opened last.

import { useNavigate } from "@tanstack/react-router";
import { useId, useMemo, useState, type CSSProperties } from "react";

import { useUserId } from "../auth/scope.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { dmCandidates } from "../dms/people.ts";
import { useDms } from "../dms/queries.ts";
import { useMessagePerson } from "../dms/useMessagePerson.ts";
import { useFeedbackStatus } from "../feedback/queries.ts";
import { useFriends } from "../friends/queries.ts";
import type { Friend } from "../friends/types.ts";
import { UnreadBadge } from "../messages/UnreadBadge.tsx";
import { useBadges } from "../messages/useBadge.ts";
import { openJoinDialog } from "../servers/joinDialog.ts";
import {
  lastChannelsFor,
  railChannel,
  useLastChannel,
} from "../servers/lastChannel.ts";
import { openForeignInvite } from "../servers/inviteCode.ts";
import { NO_RECENT_PLACES, useRecentPlaces } from "../servers/recentPlaces.ts";
import { useServerDetails, useServers } from "../servers/queries.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { callSheetKeys } from "../voice/shortcuts.ts";
import { usePresenceStore } from "../ws/live.ts";
import type { PresenceStatus } from "../ws/protocol.ts";
import { CheckCheckIcon, ExternalIcon, GearIcon, LinkIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { Picker, type PickerOption } from "./Picker.tsx";
import { PresenceAvatar } from "./PresenceAvatar.tsx";
import {
  entryPresence,
  personEntries,
  settingEntries,
  switchEntries,
  switcherResults,
  type SwitchEntry,
  type SwitchTarget,
} from "./quickSwitch.ts";
import { useNicknames } from "../people/nicknames.ts";
import { isMac } from "./shellShortcuts.ts";
import { shortcutGroups } from "./shortcutSheet.ts";
import { tileInitials, tileTint } from "./initials.ts";
import { ServerIconFace } from "./ServerIcon.tsx";
import { useMarkEverythingRead } from "./confirmedActions.ts";
import { notifyError } from "./toasts.ts";
import "./shell.css";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { ChannelIcon } from "./ChannelIcon.tsx";
import { useReadState } from "../messages/readState.ts";

export function QuickSwitcher({
  open,
  onClose,
  current,
}: {
  open: boolean;
  onClose: () => void;
  /** The conversation or server overview open now, left out of the list. */
  current: string | undefined;
}) {
  const t = useT(shell);
  return (
    <Modal open={open} onClose={onClose} title={t("switcher.title")} search>
      {open ? <SwitcherBody onClose={onClose} current={current} /> : null}
    </Modal>
  );
}

const NO_FRIENDS: readonly Friend[] = [];

function SwitcherBody({
  onClose,
  current,
}: {
  onClose: () => void;
  current: string | undefined;
}) {
  const t = useT(shell);
  const navigate = useNavigate();
  const userId = useUserId();
  const [query, setQuery] = useState("");
  const { data: servers } = useServers();
  const details = useServerDetails((servers ?? []).map((server) => server.id));
  const { data: dms } = useDms();
  const badges = useBadges();
  const { data: reads } = useReadState();
  const everything = useMarkEverythingRead();
  const byUser = useLastChannel((s) => s.byUser);
  const recent = useRecentPlaces((s) => s.byUser[userId] ?? NO_RECENT_PLACES);
  const nicknames = useNicknames();
  const { data: friendList } = useFriends();
  const blocked = useBlockedIds();
  const feedback = useFeedbackStatus().data?.enabled === true;
  const writeTo = useMessagePerson(onClose);
  const friends = friendList?.friends ?? NO_FRIENDS;
  const people = useMemo(
    () =>
      dmCandidates(
        details,
        dms ?? [],
        userId,
        friends.map((friend) => friend.user),
      ),
    [details, dms, userId, friends],
  );
  const places = useMemo(
    () =>
      switchEntries({
        servers: servers ?? [],
        details,
        dms: dms ?? [],
        badges,
        current,
        unread: everything.unread,
        viewer: userId,
        nicknames,
        people,
        reads,
      }),
    [
      servers,
      details,
      dms,
      badges,
      current,
      everything.unread,
      userId,
      nicknames,
      people,
      reads,
    ],
  );
  const persons = useMemo(
    () => personEntries({ people, friends, blocked, nicknames }),
    [people, friends, blocked, nicknames],
  );
  const options = switcherResults(
    [...places, ...persons, ...settingEntries(feedback)],
    query,
    recent,
    window.location.origin,
  ).map((entry): PickerOption<SwitchTarget> => ({
    id: entry.id,
    value: entry.target,
    label: entry.kind === "text" ? `#${entry.label}` : entry.label,
    detail: entry.detail,
    icon: <EntryIcon entry={entry} />,
    trailing: <EntryBadge entry={entry} current={current} />,
  }));

  const go = (target: SwitchTarget) => {
    // Stays open until the conversation is there, or the reason why not.
    if (target.kind === "person") {
      writeTo.message(target.userId);
      return;
    }
    onClose();
    if (target.kind === "setting") {
      const { area, section } = target;
      void navigate({
        to: "/settings/$area",
        params: { area },
        hash: section,
        state: section ? { sectionAsked: Date.now() } : undefined,
        // The place open now is no second step of the history.
        replace:
          location.pathname === `/settings/${area}` &&
          location.hash === (section ? `#${section}` : ""),
      });
      return;
    }
    if (target.kind === "markEverythingRead") {
      void everything
        .markRead()
        .catch((error) => notifyError(error, t("rowMenu.notMarkedRead")));
      return;
    }
    if (target.kind === "invite") {
      openJoinDialog(target.code);
      return;
    }
    if (target.kind === "template") {
      void navigate({ to: "/template/$code", params: { code: target.code } });
      return;
    }
    if (target.kind === "foreignInvite") {
      openForeignInvite(target.invite);
      return;
    }
    if (target.kind === "dm") {
      void navigate({
        to: "/d/$channelId",
        params: { channelId: target.channelId },
      });
      return;
    }
    const channelId =
      target.kind === "channel"
        ? target.channelId
        : railChannel(
            lastChannelsFor(byUser, userId)[target.serverId],
            Object.keys(
              useVoiceRoster.getState().byServer[target.serverId] ?? {},
            ).length > 0,
          );
    void (channelId
      ? navigate({
          to: "/s/$serverId/c/$channelId",
          params: { serverId: target.serverId, channelId },
        })
      : navigate({
          to: "/s/$serverId",
          params: { serverId: target.serverId },
        }));
  };

  return (
    <Picker
      label={t("switcher.label")}
      placeholder={t("switcher.placeholder")}
      filters={[
        { sign: "#", label: t("switcher.onlyChannels") },
        { sign: "!", label: t("switcher.onlyVoice") },
        { sign: "*", label: t("switcher.onlyServers") },
        { sign: "@", label: t("switcher.onlyPeople") },
      ]}
      query={query}
      onQuery={setQuery}
      options={options}
      busy={writeTo.pending}
      onPick={(option) => go(option.value)}
      empty={t("switcher.empty", { query: query.trim() })}
    />
  );
}

export function EntryIcon({ entry }: { entry: SwitchEntry }) {
  const status = usePresenceStore((state) =>
    entryPresence(state.byServer, entry),
  );
  return <SwitchIcon entry={entry} status={status} />;
}

/** An entry's picture; a person's carries their presence (GEL-164). */
export function SwitchIcon({
  entry,
  status,
}: {
  entry: SwitchEntry;
  status: PresenceStatus | null;
}) {
  if (entry.kind === "action") return <CheckCheckIcon size={18} />;
  if (entry.kind === "invite") return <LinkIcon size={18} />;
  if (entry.kind === "external") return <ExternalIcon size={18} />;
  if (entry.kind === "setting") return <GearIcon size={18} />;
  if (entry.kind === "dm" || entry.kind === "person")
    return (
      <PresenceAvatar
        id={entry.peerId ?? null}
        name={entry.label}
        url={entry.avatar ?? null}
        status={status ?? "x"}
        decorative
      />
    );
  if (entry.kind === "server" && entry.target.kind === "server")
    return (
      <span
        className="shell-picker-tile"
        style={
          { "--server-tile": tileTint(entry.target.serverId) } as CSSProperties
        }
      >
        <ServerIconFace
          url={entry.avatar}
          fallback={tileInitials(entry.label)}
        />
      </span>
    );
  return (
    <ChannelIcon
      kind={
        entry.kind === "voice" ||
        entry.kind === "forum" ||
        entry.kind === "media"
          ? entry.kind
          : entry.kind === "post"
            ? "forum"
            : "text"
      }
      size={18}
    />
  );
}

/** What is unread in an entry; a voice channel's is that of its chat
 * (GEL-211), as its row in the channel list shows it, and a server's leaves
 * out the open conversation. */
export function EntryBadge({
  entry,
  current,
}: {
  entry: SwitchEntry;
  current?: string;
}) {
  const target = entry.target;
  if (target.kind === "server")
    return (
      <UnreadBadge
        serverId={target.serverId}
        except={current === undefined ? undefined : new Set([current])}
        className="shell-picker-badge"
      />
    );
  if (!("channelId" in target)) return null;
  return (
    <UnreadBadge channelId={target.channelId} className="shell-picker-badge" />
  );
}

/** Strg/⌘+/: every shortcut of the workspace, then those of a call. */
export function ShortcutSheet({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(shell);
  const ids = useId();
  // The call's keys, push-to-talk's only while it is on.
  const shortcuts = useMediaSettings((s) => s.shortcuts);
  const pushToTalkOn = useMediaSettings((s) => s.voiceInput === "ptt");
  const mac = isMac();
  return (
    <Modal open={open} onClose={onClose} title={t("shortcuts.title")}>
      {shortcutGroups(mac, callSheetKeys(shortcuts, pushToTalkOn, mac)).map(
        (group) => (
          <section
            key={group.id}
            className="shortcut-group"
            aria-labelledby={`${ids}-${group.id}`}
          >
            <h3 id={`${ids}-${group.id}`} className="shortcut-group-title">
              {group.title}
            </h3>
            <dl className="shortcut-list">
              {group.shortcuts.map((shortcut) => (
                <div key={`${shortcut.keys.join("+")} ${shortcut.label}`}>
                  <dt>
                    {shortcut.keys.map((key) => (
                      <kbd key={key}>{key}</kbd>
                    ))}
                  </dt>
                  <dd>{shortcut.label}</dd>
                </div>
              ))}
            </dl>
          </section>
        ),
      )}
    </Modal>
  );
}
