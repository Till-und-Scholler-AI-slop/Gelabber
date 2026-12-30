// The chat of a voice channel (GEL-211): the header button that opens it,
// its column beside the stage with a draggable edge, and the short preview
// of a new message over the stage while it is closed. Where the page has no
// room for both, the chat takes the stage's place.

import {
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { chat as chatTexts } from "../i18n/catalogs/chat.ts";
import { useMessageToasts, type MessageToast } from "../messages/toasts.ts";
import { UnreadBadge } from "../messages/UnreadBadge.tsx";
import { useShallow } from "zustand/react/shallow";
import { usePresenceList } from "./ui/usePresence.ts";
import { Avatar } from "./Avatar.tsx";
import {
  ChatLinesIcon,
  ChevronIcon,
  CloseIcon,
  SpeakerIcon,
} from "./Icons.tsx";
import { ConversationName } from "./ConversationName.tsx";
import { MemberPanelToggle } from "./MemberPanel.tsx";
import { Button } from "./ui/Button.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import "./ui/ui.css";
import { useVoiceChat, type VoiceChatView } from "./useVoiceChat.ts";
import { useRings } from "../voice/ring.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { pushToTalkBinding } from "../voice/shortcuts.ts";
import { modalOpen, typingIn } from "../voice/stage.ts";
import {
  CHAT_MIN,
  chatDragWidth,
  chatEdgeKey,
  chatEdgeMoves,
  chatKey,
  composerEscape,
  setVoiceChatWidth,
} from "./voiceChatState.ts";

/** Under this width the column's header has no room for the members
 * button's word (chat.css). */
const NARROW_COLUMN = 320;

/**
 * A voice channel's page: its stage, and its chat beside it. Where the page
 * has no room for both, the open chat takes the stage's place; the stage
 * stays mounted under it, with its call and its view. The page of a
 * conversation in its call is laid out so too (`conversation`, GEL-322).
 */
export function VoiceChatFrame({
  channelId,
  channelName,
  wanted = false,
  conversation = false,
  members = <MemberPanelToggle />,
  stage,
  chat,
}: {
  channelId: string;
  channelName: string;
  /** A message or a search to open the chat at waits for its pane. */
  wanted?: boolean;
  conversation?: boolean;
  /** What the page's header ends with, the member list's button. */
  members?: ReactNode;
  /** The stage; `toggle` is the chat's button for its header. */
  stage: (toggle: ReactNode) => ReactNode;
  /** The message pane, with what its header starts with and its buttons
   * at the end. */
  chat: (actions: ReactNode, title: ReactNode) => ReactNode;
}) {
  const view = useVoiceChat(channelId, wanted, conversation);
  const panel = view.layout.mode === "panel";
  // C shows and hides the chat, in Kino too (design review F8).
  const onChatKey = useEffectEvent((event: globalThis.KeyboardEvent) => {
    const settings = useMediaSettings.getState();
    if (
      !chatKey(
        event,
        settings.voiceInput === "ptt"
          ? pushToTalkBinding(settings.shortcuts)
          : null,
      ) ||
      typingIn(event.target) ||
      modalOpen() ||
      document.fullscreenElement
    )
      return;
    event.preventDefault();
    view.setShown(!view.shown);
  });
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => onChatKey(event);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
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
                  {members}
                </>,
                <>
                  <VoiceChatBack view={view} />
                  <VoiceChatTitle
                    channelName={channelName}
                    conversation={conversation}
                  />
                </>,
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
      aria-keyshortcuts="C"
      title={view.shown ? t("chat.hide") : t("chat.show")}
      onClick={() => view.setShown(!view.shown)}
    >
      <ChatLinesIcon size={18} />
      {/* Shown where the members button beside it shows its word (F18). */}
      <span className="voice-chat-toggle-label" aria-hidden="true">
        {t("chat.title")}
      </span>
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
      {layout.mode === "column" && chatEdgeMoves(layout.max) ? (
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
        // Too narrow for "Mitglieder" beside the title, the search and the
        // bell (chat.css, design review F20).
        data-narrow={
          layout.mode === "column" && layout.chat < NARROW_COLUMN
            ? ""
            : undefined
        }
        onKeyDown={(event) => {
          // Esc in the empty composer: back to the stage (design review F8).
          // Covering it, the chat closes; beside it, the focus goes to the
          // chat's button there.
          const field = event.target;
          const composer =
            field instanceof HTMLTextAreaElement
              ? field.closest(".lr-composer")
              : null;
          const state = composer && {
            empty:
              field instanceof HTMLTextAreaElement &&
              field.value === "" &&
              composer.querySelector(".lr-composer-attachment") === null,
          };
          if (!composerEscape(event.nativeEvent, state)) return;
          event.preventDefault();
          if (layout.mode === "panel") view.setShown(false);
          else
            document
              .querySelector<HTMLElement>(".voice-chat-toggle")
              ?.focus({ preventScroll: true });
        }}
      >
        {children}
      </aside>
    </>
  );
}

/** What the chat's header starts with: "Chat" beside the stage; in the
 * stage's place, the channel's name with "Chat" after it, as the stage's
 * header named the channel. */
export function VoiceChatTitle({
  channelName,
  conversation = false,
}: {
  channelName?: string;
  conversation?: boolean;
}) {
  const t = useT(voice);
  if (channelName === undefined)
    return (
      <h2 className="voice-chat-title">
        <ChatLinesIcon size={18} />
        <span className="voice-chat-title-text">{t("chat.title")}</span>
      </h2>
    );
  return (
    <h2 className="voice-chat-title is-named">
      {conversation ? null : <SpeakerIcon size={18} />}
      <span className="voice-chat-title-text voice-chat-title-name">
        <ConversationName name={channelName} />
      </span>
      <span className="voice-chat-title-text voice-chat-title-chat">
        {t("chat.title")}
      </span>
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

/** On a phone the chat over the stage closes from the start of its
 * header, an arrow back to the stage before its name: not between the
 * header's other buttons (design review F19, chat.css). */
function VoiceChatBack({ view }: { view: VoiceChatView }) {
  const t = useT(voice);
  return (
    <button
      type="button"
      className="lr-header-icon voice-chat-back"
      aria-label={t("chat.close")}
      title={t("chat.close")}
      onClick={() => view.setShown(false)}
    >
      <ChevronIcon size={18} />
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

const toastKey = (toast: MessageToast) => toast.id;
/** One list for "none": the presence list compares by identity. */
const NO_PREVIEWS: MessageToast[] = [];

const PUSH = "--voice-chat-preview-push";

/** Moves the preview in `box` down, while `active`, to start 12 under the
 * window's message toasts (MessageToasts.tsx) where they reach over it
 * (design review F17): chat.css adds `--voice-chat-preview-push` to its
 * top. */
function useBelowToasts(box: RefObject<HTMLElement | null>, active: boolean) {
  const messages = useMessageToasts((state) => state.toasts.length);
  const toasts = messages + useRings((state) => state.rings.length);
  useLayoutEffect(() => {
    const own = box.current;
    if (!own) return;
    if (!active) {
      own.style.removeProperty(PUSH);
      return;
    }
    const stack = document.querySelector<HTMLElement>(".gel-message-toasts");
    const measure = () => {
      const pushed = parseFloat(own.style.getPropertyValue(PUSH)) || 0;
      const at = own.getBoundingClientRect();
      const top = at.top - pushed;
      const over = stack?.querySelector(".ui-message-toast")
        ? stack.getBoundingClientRect()
        : null;
      const beside = !over || over.right <= at.left || over.left >= at.right;
      const push = beside ? 0 : Math.ceil(over.bottom + 12 - top);
      if (push > 0) own.style.setProperty(PUSH, `${push}px`);
      else own.style.removeProperty(PUSH);
    };
    measure();
    // Again when the stack changes, or the stage the card is in: a member
    // list dragged or hidden moves its corner under the stack or out.
    const observer = new ResizeObserver(measure);
    if (stack) observer.observe(stack);
    const holder = own.offsetParent ?? own.parentElement;
    if (holder) observer.observe(holder);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [box, active, toasts]);
}

/** A new message of the closed chat, over the stage for a moment: a toast
 * of its own place (useMessageToasts.ts decides which), held while the
 * pointer or the focus is on it, counting a burst and sliding away as
 * the toasts do. A click opens the chat. Its live region is always there,
 * so screen readers announce each card. */
function StageChatPreview({
  channelId,
  view,
}: {
  channelId: string;
  view: VoiceChatView;
}) {
  const t = useT(voice);
  const tc = useT(chatTexts);
  const previews = useMessageToasts(
    useShallow((state) =>
      state.toasts.filter(
        (toast) => toast.stage && toast.channelId === channelId,
      ),
    ),
  );
  const dismiss = useMessageToasts((state) => state.dismiss);
  const hold = useMessageToasts((state) => state.hold);
  const release = useMessageToasts((state) => state.release);
  const { entries, ref } = usePresenceList(
    view.shown ? NO_PREVIEWS : previews,
    toastKey,
  );
  const box = useRef<HTMLDivElement>(null);
  useBelowToasts(box, entries.length > 0);
  // The live region stays mounted, as the toasts' does: one that comes
  // with its first card is often not announced (design review F14).
  return (
    <div ref={box} className="voice-chat-preview" aria-live="polite">
      {entries.map(({ key, item: preview, state }) => {
        const who =
          preview.count > 1
            ? tc("toast.newCount", {
                where: preview.author,
                count: preview.count,
              })
            : preview.author;
        return (
          <div
            key={key}
            ref={ref(key)}
            data-state={state}
            data-mentioned={preview.mentioned ? "" : undefined}
            inert={state === "closed"}
            className="ui-message-toast"
            onPointerEnter={() => hold(preview.id, "hover")}
            onPointerLeave={() => release(preview.id, "hover")}
            onFocus={() => hold(preview.id, "focus")}
            onBlur={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget))
                release(preview.id, "focus");
            }}
          >
            <Avatar
              id={preview.authorId ?? null}
              name={preview.author}
              url={preview.authorAvatar ?? null}
              decorative
            />
            <button
              type="button"
              className="ui-message-toast__open"
              aria-label={t(
                preview.mentioned
                  ? "chat.previewMentionedLabel"
                  : "chat.previewLabel",
                { author: who, preview: preview.preview },
              )}
              onClick={() => {
                dismiss(preview.id);
                view.setShown(true);
              }}
            >
              <span className="ui-message-toast__who">
                {who}
                {preview.mentioned ? (
                  <small> {t("chat.previewMentioned")}</small>
                ) : null}
              </span>
              <span className="ui-message-toast__preview">
                {preview.preview}
              </span>
            </button>
            <IconButton
              size="xs"
              label={t("chat.previewClose")}
              className="ui-message-toast__close"
              icon={<CloseIcon size={14} />}
              onClick={() => dismiss(preview.id)}
            />
            {/* The switch on the card it turns off (design review F17);
                Einstellungen › Benachrichtigungen turns it on again. */}
            <Button
              size="sm"
              variant="ghost"
              className="ui-message-toast__action voice-chat-preview-off"
              onClick={() => {
                dismiss(preview.id);
                useMediaSettings.getState().patch({ voiceChatPreview: false });
              }}
            >
              {t("chat.previewOff")}
            </Button>
          </div>
        );
      })}
    </div>
  );
}
