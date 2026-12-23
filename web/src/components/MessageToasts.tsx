import { useNavigate } from "@tanstack/react-router";
import { useShallow } from "zustand/react/shallow";

import {
  requestPath,
  requestText,
  type RequestNotice,
} from "../friends/notices.ts";
import { useAcceptDmRequest, useAcceptFriend } from "../friends/queries.ts";
import {
  JOIN_REQUESTS_FRAGMENT,
  OWN_REQUESTS_PATH,
} from "../messages/notify.ts";
import { useMessageToasts, type MessageToast } from "../messages/toasts.ts";
import { askForVoiceChat } from "./voiceChatState.ts";
import { joinCall } from "../voice/joinChannel.ts";
import { useVoice } from "../voice/session.ts";
import { currentCall, joinToWatch, watchLabel } from "../voice/watchLive.ts";
import { Avatar } from "./Avatar.tsx";
import { CloseIcon } from "./Icons.tsx";
import { RingNotices } from "./RingNotices.tsx";
import { Button } from "./ui/Button.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { usePresenceList } from "./ui/usePresence.ts";
import { T, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { friends } from "../i18n/catalogs/friends.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import "./ui/ui.css";

const toastKey = (toast: MessageToast) => toast.id;

export function MessageToasts() {
  const t = useT(chat);
  const tc = useT(common);
  // A voice chat's preview shows over its stage instead (VoiceChat.tsx).
  const toasts = useMessageToasts(
    useShallow((state) => state.toasts.filter((toast) => !toast.stage)),
  );
  const dismiss = useMessageToasts((state) => state.dismiss);
  const hold = useMessageToasts((state) => state.hold);
  const release = useMessageToasts((state) => state.release);
  const navigate = useNavigate();
  const call = useVoice(currentCall);
  // One that is opened, closed or runs out slides away before it goes.
  const { entries, ref } = usePresenceList(toasts, toastKey);

  return (
    <div aria-live="polite" className="gel-message-toasts">
      <RingNotices />
      {entries.map(({ key, item: toast, state }) => {
        const where =
          toast.count > 1
            ? t("toast.newCount", {
                where: toast.channelLabel,
                count: toast.count,
              })
            : toast.channelLabel;
        const live = toast.live;
        // Reactions (GEL-231) and reminders (GEL-120) open the conversation
        // at the message.
        const search = { m: toast.about?.message };
        const open = () =>
          void navigate({
            to: "/s/$serverId/c/$channelId",
            params: {
              serverId: toast.serverId,
              channelId: toast.channelId,
            },
            search,
          });
        return (
          <div
            key={key}
            ref={ref(key)}
            data-state={state}
            // In the colours of a message that mentions me in the chat
            // (GEL-217).
            data-mentioned={toast.mentioned ? "" : undefined}
            inert={state === "closed"}
            className="ui-message-toast"
            onPointerEnter={() => hold(toast.id, "hover")}
            onPointerLeave={() => release(toast.id, "hover")}
            onFocus={() => hold(toast.id, "focus")}
            onBlur={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget))
                release(toast.id, "focus");
            }}
          >
            {toast.hidden ? null : (
              <Avatar
                id={toast.authorId ?? null}
                name={toast.about?.by ?? toast.author}
                url={toast.authorAvatar ?? null}
                decorative
              />
            )}
            {toast.request ? (
              <RequestToastBody
                id={toast.id}
                label={toast.channelLabel}
                request={toast.request}
                dismiss={() => dismiss(toast.id)}
              />
            ) : toast.event ? (
              <EventToastBody
                id={toast.id}
                label={toast.channelLabel}
                text={toast.preview}
                serverId={toast.serverId}
                event={toast.event}
                dismiss={() => dismiss(toast.id)}
              />
            ) : toast.joinRequests ? (
              <NoticeBody
                id={toast.id}
                label={toast.channelLabel}
                text={toast.preview}
                onOpen={() => {
                  dismiss(toast.id);
                  if (toast.joinRequests === "own") {
                    void navigate({ to: OWN_REQUESTS_PATH });
                    return;
                  }
                  void navigate({
                    to: "/s/$serverId/settings",
                    params: { serverId: toast.serverId },
                    hash: JOIN_REQUESTS_FRAGMENT,
                  });
                }}
              />
            ) : (
              <button
                type="button"
                className="ui-message-toast__open"
                aria-label={
                  live
                    ? t("toast.openLiveLabel", {
                        where,
                        preview: toast.preview,
                      })
                    : t(
                        toast.mentioned
                          ? "toast.openMentionedLabel"
                          : "toast.openLabel",
                        { where, author: toast.author, preview: toast.preview },
                      )
                }
                onClick={() => {
                  dismiss(toast.id);
                  if (toast.operator) {
                    void navigate({ to: "/d/operator" });
                    return;
                  }
                  if (toast.dm) {
                    void navigate({
                      to: "/d/$channelId",
                      params: { channelId: toast.channelId },
                      search,
                    });
                    return;
                  }
                  if (toast.voiceChat) askForVoiceChat(toast.channelId);
                  open();
                }}
              >
                <span className="ui-message-toast__where">{where}</span>
                <span className="ui-message-toast__who">
                  {toast.author}
                  {toast.mentioned ? (
                    <small> {t("toast.mentionedYou")}</small>
                  ) : null}
                </span>
                {live ? (
                  // The name stands once, above: here only where.
                  <span className="ui-message-toast__preview ui-message-toast__live">
                    <T
                      catalog={chat}
                      k="toast.live"
                      params={{ voice: live.voice }}
                      tags={{ b: (text) => <b>{text}</b> }}
                    />
                  </span>
                ) : (
                  <span className="ui-message-toast__preview">
                    {toast.preview}
                  </span>
                )}
              </button>
            )}
            {live ? (
              <Button
                size="sm"
                className="ui-message-toast__action"
                onClick={() => {
                  dismiss(toast.id);
                  open();
                  joinToWatch({
                    serverId: toast.serverId,
                    channelId: toast.channelId,
                    channelName: live.voice,
                    people: [live.userId],
                  });
                }}
              >
                {watchLabel(call, toast.serverId, toast.channelId)}
              </Button>
            ) : null}
            <IconButton
              size="xs"
              label={tc("close")}
              className="ui-message-toast__close"
              icon={<CloseIcon size={14} />}
              onClick={() => dismiss(toast.id)}
            />
          </div>
        );
      })}
    </div>
  );
}

/** A friend or message request, or the acceptance of one (GEL-242): what
 * happened, and buttons to accept it (one that came in) and to view it. */
function RequestToastBody({
  id,
  label,
  request,
  dismiss,
}: {
  id: number;
  label: string;
  request: RequestNotice;
  dismiss: () => void;
}) {
  const navigate = useNavigate();
  const acceptFriend = useAcceptFriend();
  const acceptMessage = useAcceptDmRequest();
  return (
    <NoticeBody
      id={id}
      label={label}
      text={requestText(request)}
      onAccept={
        request.event === "incoming"
          ? () => {
              dismiss();
              if (request.kind === "friend")
                acceptFriend.mutate(request.user.id);
              else acceptMessage.mutate(request.channelId);
            }
          : undefined
      }
      onOpen={() => {
        dismiss();
        void navigate({ to: requestPath(request) });
      }}
    />
  );
}

/** News of an event the user is going to (GEL-280): at its start the way
 * into the voice channel, else to the overview. */
function EventToastBody({
  id,
  label,
  text,
  serverId,
  event,
  dismiss,
}: {
  id: number;
  label: string;
  text: string;
  serverId: string;
  event: NonNullable<MessageToast["event"]>;
  dismiss: () => void;
}) {
  const t = useT(voice);
  const navigate = useNavigate();
  const { news, channelId } = event;
  const here = useVoice(currentCall) === `${serverId}/${channelId}`;
  const params = { serverId, channelId };
  const open = () => {
    dismiss();
    void (news === "started"
      ? navigate({ to: "/s/$serverId/c/$channelId", params })
      : navigate({ to: "/s/$serverId", params: { serverId } }));
  };
  return (
    <NoticeBody
      id={id}
      label={label}
      text={text}
      acceptLabel={t("ring.join")}
      onAccept={
        news === "started" && !here
          ? () => {
              open();
              joinCall({ serverId, channelId, channelName: event.voice });
            }
          : undefined
      }
      onOpen={open}
    />
  );
}

/** A notice that is no message: what happened, and buttons to accept it,
 * where that is possible, and to view it. */
function NoticeBody({
  id,
  label,
  text,
  acceptLabel,
  onAccept,
  onOpen,
}: {
  id: number;
  label: string;
  text: string;
  /** What `onAccept` does, unless it accepts a request. */
  acceptLabel?: string;
  onAccept?: () => void;
  onOpen: () => void;
}) {
  const t = useT(friends);
  // The buttons' names say what they do; this says what to.
  const textId = `request-toast-${id}`;
  return (
    <div className="ui-message-toast__body">
      <span className="ui-message-toast__where">{label}</span>
      <span id={textId} className="ui-message-toast__request">
        {text}
      </span>
      <div className="ui-message-toast__actions">
        {onAccept ? (
          <Button
            size="sm"
            variant="primary"
            aria-describedby={textId}
            onClick={onAccept}
          >
            {acceptLabel ?? t("action.accept")}
          </Button>
        ) : null}
        <Button size="sm" aria-describedby={textId} onClick={onOpen}>
          {t("requests.open")}
        </Button>
      </div>
    </div>
  );
}
