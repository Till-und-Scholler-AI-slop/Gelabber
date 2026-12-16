import {
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
} from "react";
import { createPortal } from "react-dom";
import { displayedReactions, reactorNames } from "../messages/reactions.ts";
import { useMentions } from "./mentionContext.ts";
import type { Reacting } from "./useReaction.ts";
import type { Message } from "../messages/types.ts";
import { SmileIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { RowMenu } from "./RowMenu.tsx";
import type { MenuEntry } from "./rowMenuEntries.ts";
import { isMenuKey } from "./rowMenuTrigger.ts";
import { useHoldMenu } from "./useHoldMenu.ts";
import { EmojiPickerPart } from "./emojiPickerPart.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { emoji as emojiCatalog } from "../i18n/catalogs/emoji.ts";

/** `keepOpen`: picked with Shift held, the caller leaves the picker open. */
export function EmojiPickerLoader({
  onSelect,
}: {
  onSelect: (emoji: string, keepOpen: boolean) => void;
}) {
  const t = useT(emojiCatalog);
  return (
    <EmojiPickerPart.Component
      onSelect={onSelect}
      fallback={<p role="status">{t("picker.loading")}</p>}
    />
  );
}

export function ReactionBar({
  message,
  canReact,
  readOnly = false,
  canModerate = false,
  reaction,
  addSlot,
}: {
  message: Message;
  /** May add reactions; taking one's own back needs nothing. */
  canReact: boolean;
  /** `manage_messages` in a server (GEL-149): a chip's menu takes away one
   *  person's reaction or all of its emoji. */
  canModerate?: boolean;
  /** A role preview (GEL-110): the chips only show, one's own as well. */
  readOnly?: boolean;
  reaction: Reacting;
  /** The row's hover toolbar; the add button renders there when given. */
  addSlot?: HTMLElement | null;
}) {
  const {
    userId,
    intent,
    removal,
    busy,
    react,
    remove,
    toggle,
    picking,
    setPicking,
    popped,
    popDone,
  } = reaction;
  const t = useT(chat);
  const { members } = useMentions();
  const addButton = useRef<HTMLButtonElement>(null);
  const reactions = displayedReactions(
    message.reactions,
    userId,
    intent,
    removal,
  );
  // The moderation menu of one chip, opened by a right click, a held
  // finger or the menu keys; the chip names its emoji.
  const menuAnchor = useRef<HTMLElement | null>(null);
  const [menuEmoji, setMenuEmoji] = useState<string | null>(null);
  const openMenu = (chip: HTMLElement) => {
    menuAnchor.current = chip;
    setMenuEmoji(chip.dataset.emoji ?? null);
  };
  const hold = useHoldMenu(canModerate ? openMenu : undefined);
  if (
    !userId ||
    message.id.startsWith("tmp:") ||
    (!canReact && reactions.length === 0)
  )
    return null;
  const nameOf = (id: string) =>
    members.find((member) => member.id === id)?.name;
  // Not the row's menu as well: the chip's events stop here.
  const chipMenu = canModerate
    ? {
        onContextMenu: (event: MouseEvent<HTMLElement>) => {
          event.preventDefault();
          event.stopPropagation();
          openMenu(event.currentTarget);
        },
        onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
          if (!isMenuKey(event)) return;
          event.preventDefault();
          event.stopPropagation();
          openMenu(event.currentTarget);
        },
        ...hold,
        onPointerDown: (event: PointerEvent<HTMLElement>) => {
          event.stopPropagation();
          hold.onPointerDown?.(event);
        },
      }
    : {};
  const shown = reactions.find(({ emoji }) => emoji === menuEmoji);
  const menuEntries = (emoji: string, userIds: string[]): MenuEntry[] => [
    {
      kind: "item",
      label: t("reactions.removeAll", { emoji }),
      icon: "trash",
      danger: true,
      onSelect: () => remove(emoji, null),
    },
    { kind: "separator" },
    ...userIds.map((id): MenuEntry => ({
      kind: "item",
      label:
        nameOf(id) ?? t(id === userId ? "reactions.you" : "mention.unknown"),
      action: t("reactions.remove"),
      onSelect: () => remove(emoji, id),
    })),
  ];
  return (
    <div
      className={`lr-reactions${reactions.length === 0 ? " is-empty" : ""}`}
      aria-label={t("reactions.label")}
    >
      {reactions.map(({ emoji, user_ids }) => {
        const mine = user_ids.includes(userId);
        // As the tooltip, also the chip's description for screen readers.
        const who = reactorNames(user_ids, nameOf, userId);
        return (
          <button
            key={emoji}
            type="button"
            aria-pressed={mine}
            aria-label={t(
              mine ? "reactions.chipMineLabel" : "reactions.chipLabel",
              { emoji, count: user_ids.length },
            )}
            title={who ? who[0]!.toUpperCase() + who.slice(1) : undefined}
            // A moderator who may not react (a timeout) still opens the
            // menu; the click itself then does nothing (useReaction).
            disabled={readOnly || (!mine && !canReact && !canModerate)}
            aria-disabled={busy || undefined}
            data-emoji={emoji}
            aria-haspopup={canModerate ? "menu" : undefined}
            {...chipMenu}
            onClick={(event) => {
              const focused = document.activeElement === event.currentTarget;
              const accepted = react(emoji, !mine);
              if (accepted && mine && user_ids.length === 1 && focused) {
                // Move focus while this last chip still exists, before the
                // optimistic removal. No late response can overwrite focus.
                const fallback = canReact
                  ? addButton.current
                  : event.currentTarget.closest<HTMLElement>(".lr-message-row");
                fallback?.focus({ preventScroll: true });
              }
            }}
            className={`lr-reaction${mine ? " is-mine" : ""}${popped === emoji ? " is-popping" : ""}`}
            onAnimationEnd={popped === emoji ? popDone : undefined}
          >
            <span aria-hidden="true">
              {emoji} {user_ids.length}
            </span>
          </button>
        );
      })}
      {canReact
        ? (() => {
            const button = (
              <button
                ref={addButton}
                type="button"
                aria-label={t("reactions.add")}
                title={t("reactions.add")}
                // Transient API work must not make the modal's opener unfocusable.
                aria-disabled={busy || undefined}
                onClick={() => {
                  if (!busy) setPicking(true);
                }}
                className={addSlot ? "lr-message-action" : "lr-reaction"}
              >
                <SmileIcon size={addSlot ? 16 : 15} />
              </button>
            );
            return addSlot ? createPortal(button, addSlot) : button;
          })()
        : null}
      {canModerate && shown ? (
        <RowMenu
          open
          onClose={() => setMenuEmoji(null)}
          anchor={menuAnchor}
          label={t("reactions.menuLabel", { emoji: shown.emoji })}
          entries={menuEntries(shown.emoji, shown.user_ids)}
        />
      ) : null}
      <Modal
        open={picking}
        onClose={() => setPicking(false)}
        title={t("reactions.pick")}
        wide
      >
        {picking && (
          <EmojiPickerLoader
            onSelect={(emoji, keepOpen) => {
              toggle(emoji);
              if (!keepOpen) setPicking(false);
            }}
          />
        )}
      </Modal>
    </div>
  );
}
