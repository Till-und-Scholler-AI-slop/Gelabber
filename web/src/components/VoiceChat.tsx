// The chat of a voice channel (GEL-211): the header button that opens it,
// its column beside the stage with a draggable edge, and the short preview
// of a new message over the stage while it is closed. Where the page has no
// room for both, the chat takes the stage's place.

import { useId, useRef, useState, type ReactNode } from "react";

import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { UnreadBadge } from "../messages/UnreadBadge.tsx";
import { Avatar } from "./Avatar.tsx";
import { ChatIcon, CloseIcon, SpeakerIcon } from "./Icons.tsx";
import { MemberPanelToggle } from "./MemberPanel.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import "./ui/ui.css";
import { useVoiceChat, type VoiceChatView } from "./useVoiceChat.ts";
import {
  CHAT_MIN,
  chatDragWidth,
  chatEdgeKey,
  dismissChatPreview,
  setVoiceChatWidth,
  useVoiceChatState,
} from "./voiceChatState.ts";

/**
 * A voice channel's page: its stage, and its chat beside it. Where the page
 * has no room for both, the open chat takes the stage's place; the stage
 * stays mounted under it, with its call and its view.
 */
export function VoiceChatFrame({
  channelId,
  channelName,
  wanted = false,
  stage,
  chat,
}: {
  channelId: string;
  channelName: string;
  /** A message to open the chat at waits for its pane. */
  wanted?: boolean;
  /** The stage; `toggle` is the chat's button for its header. */
  stage: (toggle: ReactNode) => ReactNode;
  /** The message pane, with what its header starts with and its buttons
   * at the end. */
  chat: (actions: ReactNode, title: ReactNode) => ReactNode;
}) {
  const view = useVoiceChat(channelId, wanted);
  const panel = view.layout.mode === "panel";
  const beside = !view.shown ? "" : panel ? "is-covered" : "is-beside-chat";
  return (
    <>
      <div className={`lr-channel-content voice-channel-stage ${beside}`}>
        {stage(<VoiceChatToggle channelId={channelId} view={view} />)}
        <StageChatPreview channelId={channelId} view={view} />
      </div>
      {view.shown ? (
        <VoiceChatColumn channelName={channelName} view={view}>
          {/* Beside the stage, the stage's buttons close it and show the
              member list. In its place, it names the channel the stage
              did and has both buttons itself. */}
          {panel
            ? chat(
                <>
                  <VoiceChatClose view={view} />
                  <MemberPanelToggle />
                </>,
                <VoiceChatTitle channelName={channelName} />,
              )
            : chat(null, <VoiceChatTitle />)}
        </VoiceChatColumn>
      ) : null}
    </>
  );
}

/** Header button of the voice channel: its chat, with what is unread there
 * while the chat is closed. */
function VoiceChatToggle({
  channelId,
  view,
}: {
  channelId: string;
  view: VoiceChatView;
}) {
  const t = useT(voice);
  const badgeId = useId();
  return (
    <button
      type="button"
      className={`lr-header-icon voice-chat-toggle${view.shown ? " is-on" : ""}`}
      aria-pressed={view.shown}
      aria-label={t("chat.title")}
      aria-describedby={view.shown ? undefined : badgeId}
      title={view.shown ? t("chat.hide") : t("chat.show")}
      onClick={() => view.setShown(!view.shown)}
    >
      <ChatIcon size={18} />
      {view.shown ? null : (
        <UnreadBadge
          id={badgeId}
          channelId={channelId}
          className="voice-chat-toggle-badge"
        />
      )}
    </button>
  );
}

/** The chat beside the stage, or in its place. `children` is the message
 * pane. */
function VoiceChatColumn({
  channelName,
  view,
  children,
}: {
  channelName: string;
  view: VoiceChatView;
  children: ReactNode;
}) {
  const t = useT(voice);
  const id = useId();
  const layout = view.layout;
  return (
    <>
      {layout.mode === "column" ? (
        <ChatEdge
          width={layout.chat}
          max={layout.max}
          controls={id}
          onClose={() => view.setShown(false)}
        />
      ) : null}
      <aside
        id={id}
        className={`voice-chat-column is-${layout.mode}`}
        aria-label={t("chat.region", { channel: channelName })}
        style={layout.mode === "column" ? { width: layout.chat } : undefined}
      >
        {children}
      </aside>
    </>
  );
}

/** What the chat's header starts with: "Chat" beside the stage; in the
 * stage's place, the channel's name with "Chat" after it, as the stage's
 * header named the channel. */
export function VoiceChatTitle({ channelName }: { channelName?: string }) {
  const t = useT(voice);
  if (channelName === undefined)
    return (
      <h2 className="voice-chat-title">
        <ChatIcon size={18} />
        <span>{t("chat.title")}</span>
      </h2>
    );
  return (
    <h2 className="voice-chat-title is-named">
      <SpeakerIcon size={18} />
      <span className="voice-chat-title-name">{channelName}</span>
      <span className="voice-chat-title-chat">{t("chat.title")}</span>
    </h2>
  );
}

function VoiceChatClose({ view }: { view: VoiceChatView }) {
  const t = useT(voice);
  return (
    <button
      type="button"
      className="lr-header-icon voice-chat-close"
      aria-label={t("chat.close")}
      title={t("chat.close")}
      onClick={() => view.setShown(false)}
    >
      <CloseIcon size={18} />
    </button>
  );
}

/** The chat's left edge: drag it to set the width, double-click it for the
 * default, or focus it and use the arrow keys, Home, End and Enter, as on
 * the sidebars (SidebarEdge.tsx). Dragging well under the minimum closes
 * the chat. */
function ChatEdge({
  width,
  max,
  controls,
  onClose,
}: {
  width: number;
  max: number;
  controls: string;
  onClose: () => void;
}) {
  const t = useT(voice);
  const ts = useT(shell);
  const drag = useRef<{ x: number; width: number; pointer: number } | null>(
    null,
  );
  const [dragging, setDragging] = useState(false);
  const end = () => {
    drag.current = null;
    setDragging(false);
  };
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label={t("chat.edgeLabel")}
      aria-controls={controls}
      aria-valuenow={width}
      aria-valuemin={CHAT_MIN}
      aria-valuemax={max}
      title={ts("edge.hint")}
      className={`sidebar-edge is-chat${dragging ? " is-dragging" : ""}`}
      onPointerDown={(event) => {
        if (event.button !== 0 || !event.isPrimary) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { x: event.clientX, width, pointer: event.pointerId };
        setDragging(true);
      }}
      onPointerMove={(event) => {
        const start = drag.current;
        if (!start || start.pointer !== event.pointerId) return;
        const next = chatDragWidth(start.width, event.clientX - start.x, max);
        if (next === "close") {
          end();
          onClose();
          return;
        }
        setVoiceChatWidth(next);
      }}
      onPointerUp={(event) => {
        if (drag.current?.pointer === event.pointerId) end();
      }}
      onPointerCancel={end}
      onLostPointerCapture={end}
      onDoubleClick={() => setVoiceChatWidth(null)}
      onKeyDown={(event) => {
        const next = chatEdgeKey(event.key, width, max);
        if (next === null) return;
        event.preventDefault();
        if (next === "close") {
          onClose();
          document
            .querySelector<HTMLElement>(".voice-chat-toggle")
            ?.focus({ preventScroll: true });
          return;
        }
        setVoiceChatWidth(next);
      }}
    />
  );
}

/** A new message of the closed chat, over the stage for a moment
 * (useMessageToasts.ts decides which). A click opens the chat. */
function StageChatPreview({
  channelId,
  view,
}: {
  channelId: string;
  view: VoiceChatView;
}) {
  const t = useT(voice);
  const preview = useVoiceChatState((state) =>
    state.preview?.channelId === channelId ? state.preview : null,
  );
  if (!preview || view.shown) return null;
  return (
    <div className="voice-chat-preview" aria-live="polite">
      <div className="ui-message-toast">
        <Avatar name={preview.author} url={preview.authorAvatar} decorative />
        <button
          type="button"
          className="ui-message-toast__open"
          aria-label={t(
            preview.mentioned
              ? "chat.previewMentionedLabel"
              : "chat.previewLabel",
            { author: preview.author, preview: preview.text },
          )}
          onClick={() => {
            dismissChatPreview();
            view.setShown(true);
          }}
        >
          <span className="ui-message-toast__who">
            {preview.author}
            {preview.mentioned ? (
              <small> {t("chat.previewMentioned")}</small>
            ) : null}
          </span>
          <span className="ui-message-toast__preview">{preview.text}</span>
        </button>
        <IconButton
          size="xs"
          label={t("chat.previewClose")}
          className="ui-message-toast__close"
          icon={<CloseIcon size={14} />}
          onClick={dismissChatPreview}
        />
      </div>
    </div>
  );
}
