// `/share` (GEL-348): what another app shared to the installed app, and the
// conversation it goes to. Its composer takes the text and files; nothing is
// sent from here.

import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useEffectEvent, useMemo, useState } from "react";

import { uploadQuotaQuery } from "../account/uploadQuotaQuery.ts";
import { useUserId } from "../auth/scope.ts";
import { Modal } from "../components/Modal.tsx";
import { Picker, type PickerOption } from "../components/Picker.tsx";
import { EntryIcon } from "../components/QuickSwitcher.tsx";
import { rankEntries } from "../components/quickSwitch.ts";
import { notifyError } from "../components/toasts.ts";
import { useWritableConversations } from "../components/useWritableConversations.ts";
import { MainSkeleton } from "../components/ui/Skeleton.tsx";
import { askForVoiceChat } from "../components/voiceChatState.ts";
import { useDms } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { pwa } from "../i18n/catalogs/pwa.ts";
import { fitFiles } from "../messages/attachmentFit.ts";
import { useAttachmentLimits } from "../messages/attachmentLimits.ts";
import type { Conversation } from "../messages/forward.ts";
import { formatSize } from "../messages/rules.ts";
import { useServers } from "../servers/queries.ts";
import { NO_RECENT_PLACES, useRecentPlaces } from "../servers/recentPlaces.ts";
import { giveShare, useLanding } from "./landing.ts";
import { dropShare, SHARE_FOR_MS, waitingShare, type Share } from "./store.ts";
import "./share.css";

/** `failed`: the worker could not store the share. */
export function SharePage({ failed = false }: { failed?: boolean }) {
  const t = useT(pwa);
  const userId = useUserId();
  const navigate = useNavigate();
  const [share, setShare] = useState<Share | null>(null);

  const leave = useEffectEvent((problem: "share.failed" | "share.gone") => {
    notifyError(new Error(t(problem)));
    void navigate({ to: "/", replace: true });
  });
  useEffect(() => {
    if (!userId) return;
    let live = true;
    void (failed ? Promise.resolve(null) : waitingShare(userId)).then(
      (found) => {
        if (!live) return;
        if (found) setShare(found);
        else leave(failed ? "share.failed" : "share.gone");
      },
    );
    return () => {
      live = false;
    };
  }, [userId, failed]);

  useEffect(() => {
    if (!share) return;
    const timer = setTimeout(
      () => leave("share.gone"),
      share.at + SHARE_FOR_MS - Date.now(),
    );
    return () => {
      clearTimeout(timer);
      // Leaving without a pick calls it off, also with the back button. A
      // remount leaves the page where it is.
      setTimeout(() => {
        const given = useLanding.getState().given;
        if (location.pathname !== "/share" && given?.at !== share.at)
          void dropShare(share);
      });
    };
  }, [share]);

  const pick = (to: Conversation) => {
    if (!share) return;
    const { target } = to;
    const { channelId } = target;
    giveShare(share, userId, channelId);
    void (
      target.kind === "dm"
        ? navigate({
            to: "/d/$channelId",
            params: { channelId },
            replace: true,
          })
        : navigate({
            to: "/s/$serverId/c/$channelId",
            params: { serverId: target.serverId, channelId },
            replace: true,
          })
    ).then(() => {
      if (to.kind === "voice") askForVoiceChat(channelId);
    });
  };

  return (
    <>
      <MainSkeleton kind="overview" />
      <Modal
        open={share !== null}
        onClose={() => void navigate({ to: "/", replace: true })}
        title={t("share.title")}
      >
        {share ? <SharePicker share={share} onPick={pick} /> : null}
      </Modal>
    </>
  );
}

function SharePicker({
  share,
  onPick,
}: {
  share: Share;
  onPick: (to: Conversation) => void;
}) {
  const t = useT(pwa);
  const userId = useUserId();
  const [query, setQuery] = useState("");
  const { text } = share;
  const limits = useAttachmentLimits(userId);
  // Until then a file may be judged by the wrong limit.
  const { isLoading: limitsLoading } = useQuery(uploadQuotaQuery(userId));
  const { kept, notes } = useMemo(
    () => fitFiles([], share.files, limits),
    [share, limits],
  );
  // Files alone go only where files may be sent; a message request takes
  // text alone.
  const conversations = useWritableConversations({
    files: text === "",
    textOnly: text !== "",
  });
  const servers = useServers();
  const dms = useDms();
  const recent = useRecentPlaces((s) => s.byUser[userId] ?? NO_RECENT_PLACES);
  const opened = recent.flatMap(
    (id) => conversations.find(({ target }) => target.channelId === id) ?? [],
  );
  const options = rankEntries(
    [...new Set([...opened, ...conversations])],
    query,
  ).map((entry): PickerOption<Conversation> => ({
    id: entry.id,
    value: entry,
    label: entry.kind === "text" ? `#${entry.label}` : entry.label,
    detail: entry.detail,
    icon: <EntryIcon entry={entry} />,
  }));
  return (
    <div className="share-picker">
      {text ? <p className="share-text">{text}</p> : null}
      {kept.length > 0 ? (
        <ul className="share-files" aria-label={t("share.files")}>
          {kept.map((file, index) => (
            <li key={index}>
              <span>{file.name}</span> {formatSize(file.size)}
            </li>
          ))}
        </ul>
      ) : null}
      {notes.length > 0 && !limitsLoading ? (
        <ul className="share-refused" role="alert">
          {notes.map((note) => (
            <li key={note} className="ui-field-error">
              {note}
            </li>
          ))}
        </ul>
      ) : null}
      {text || kept.length > 0 ? (
        <Picker
          label={t("share.search")}
          placeholder={t("share.searchPlaceholder")}
          hint={t("share.hint")}
          query={query}
          onQuery={setQuery}
          options={options}
          onPick={(option) => onPick(option.value)}
          busy={limitsLoading}
          empty={
            servers.isLoading || dms.isLoading
              ? t("share.loading")
              : query.trim()
                ? t("share.empty", { query: query.trim() })
                : t("share.none")
          }
        />
      ) : null}
    </div>
  );
}
