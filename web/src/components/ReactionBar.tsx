import {
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
} from "react";
import { createPortal } from "react-dom";
import { useDisplaySettings } from "../messages/displaySettings.ts";
import { reactorNames } from "../messages/reactions.ts";
import { useMentions } from "./mentionContext.ts";
import type { Reacting, ShownReaction } from "./useReaction.ts";
import type { Message } from "../messages/types.ts";
import { PlusIcon, SmileIcon } from "./Icons.tsx";
import { ReactionsDialog } from "./ReactionsDialog.tsx";
import { RowMenu } from "./RowMenu.tsx";
import type { MenuEntry } from "./rowMenuEntries.ts";
import { isMenuKey } from "./rowMenuTrigger.ts";
import { useHoldMenu } from "./useHoldMenu.ts";
import { EmojiPickerPart } from "./emojiPickerPart.ts";
import { Popover } from "./ui/Popover.tsx";
import { QUICK_REACTIONS } from "../messages/quickReactions.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { emoji as emojiCatalog } from "../i18n/catalogs/emoji.ts";

/** `keepOpen`: picked with Shift held, the caller leaves the picker open.
 *  `marked`: the emoji the grid shows as picked. */
export function EmojiPickerLoader({
  onSelect,
  marked,
}: {
  onSelect: (emoji: string, keepOpen: boolean) => void;
  marked?: ReadonlySet<string>;
}) {
  const t = useT(emojiCatalog);
  return (
    <EmojiPickerPart.Component
      onSelect={onSelect}
      marked={marked}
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
    reactions,
    busy,
    react,
    remove,
    toggle,
    picking,
    setPicking,
    pickedFrom,
    setViewing,
    popped,
    popDone,
  } = reaction;
  const t = useT(chat);
  const { members } = useMentions();
  // Switched off, only the chips go: the picker and the list of who reacted
  // still open from the message's menu and toolbar.
  const chips = useDisplaySettings((state) => state.reactions) ? reactions : [];
  const bar = useRef<HTMLDivElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  // After the picker gave the focus to its button, or lost it with that.
  useLayoutEffect(() => {
    const from = pickedFrom.current;
    if (picking !== null || !from) return;
    pickedFrom.current = null;
    const now = document.activeElement;
    if (
      from instanceof HTMLElement &&
      from !== document.body &&
      from.isConnected &&
      (now === addButton.current || now === document.body)
    )
      from.focus({ preventScroll: true });
  }, [picking, pickedFrom]);
  // The moderation menu of one chip, opened by a right click, a held
  // finger or the menu keys; the chip names its emoji. For everyone else a
  // held finger shows who reacted (GEL-100); a moderator's menu leads there.
  const menuAnchor = useRef<HTMLElement | null>(null);
  const [menuEmoji, setMenuEmoji] = useState<string | null>(null);
  const openMenu = (chip: HTMLElement) => {
    menuAnchor.current = chip;
    setMenuEmoji(chip.dataset.emoji ?? null);
  };
  const hold = useHoldMenu(
    canModerate ? openMenu : (chip) => setViewing(chip.dataset.emoji ?? null),
  );
  if (
    !userId ||
    message.id.startsWith("tmp:") ||
    (!canReact && reactions.length === 0)
  )
    return null;
  const nameOf = (id: string) =>
    members.find((member) => member.id === id)?.name;
  // Not the row's menu as well: the chip's events stop here.
  const chipHold = {
    ...hold,
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      event.stopPropagation();
      hold.onPointerDown?.(event);
    },
  };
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
      }
    : {};
  const shown = reactions.find(({ emoji }) => emoji === menuEmoji);
  const menuEntries = ({
    emoji,
    name,
    user_ids: userIds,
  }: ShownReaction): MenuEntry[] => [
    {
      kind: "item",
      label: t("menu.viewReactions"),
      icon: "smile",
      onSelect: () => setViewing(emoji),
    },
    {
      kind: "item",
      label: t("reactions.removeAll", { emoji: name }),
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
      ref={bar}
      className={`lr-reactions${chips.length === 0 ? " is-empty" : ""}`}
      aria-label={t("reactions.label")}
    >
      {chips.map(({ emoji, name, picture, user_ids, mine }) => {
        // As the tooltip, also the chip's description for screen readers.
        const who = reactorNames(user_ids, nameOf, userId);
        return (
          <button
            key={emoji}
            type="button"
            aria-pressed={mine}
            aria-label={t(
              mine ? "reactions.chipMineLabel" : "reactions.chipLabel",
              { emoji: name, count: user_ids.length },
            )}
            title={who ? who[0]!.toUpperCase() + who.slice(1) : undefined}
            // Not `disabled` where a click does nothing: a held finger and a
            // moderator's menu still work there.
            aria-disabled={
              readOnly ||
              (!mine && !canReact && !canModerate) ||
              busy(emoji) ||
              undefined
            }
            data-emoji={emoji}
            aria-haspopup={canModerate ? "menu" : undefined}
            {...chipHold}
            {...chipMenu}
            onClick={(event) => {
              if (readOnly) return;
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
            {picture ? (
              <img
                src={picture}
                alt=""
                draggable={false}
                className="lr-server-emoji"
              />
            ) : null}
            <span aria-hidden="true">
              {picture ? null : `${emoji} `}
              {user_ids.length}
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
                aria-haspopup="dialog"
                aria-expanded={picking !== null}
                onClick={() => setPicking(picking === null ? "row" : null)}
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
          label={t("reactions.menuLabel", { emoji: shown.name })}
          entries={menuEntries(shown)}
        />
      ) : null}
      <Popover
        // The larger one finds its own place.
        key={picking === "all" ? "all" : "row"}
        open={picking !== null}
        onClose={() => setPicking(null)}
        anchor={addButton}
        label={t("reactions.pick")}
        placement="bottom-end"
        className={picking === "all" ? "lr-reaction-more" : undefined}
      >
        {picking === "all" ? (
          <EmojiPickerLoader
            marked={
              new Set(
                reactions.flatMap(({ mine, token }) => (mine ? [token] : [])),
              )
            }
            onSelect={(emoji, keepOpen) => {
              toggle(emoji);
              if (!keepOpen) setPicking(null);
            }}
          />
        ) : (
          <div className="lr-reaction-row">
            {QUICK_REACTIONS.map((emoji) => {
              const given = reactions.some(
                (reaction) => reaction.mine && reaction.token === emoji,
              );
              return (
                <button
                  key={emoji}
                  type="button"
                  aria-pressed={given}
                  aria-label={t(
                    given ? "menu.removeReaction" : "menu.reactWith",
                    { emoji },
                  )}
                  onClick={() => {
                    setPicking(null);
                    toggle(emoji);
                  }}
                >
                  <span aria-hidden="true">{emoji}</span>
                </button>
              );
            })}
            <button
              type="button"
              aria-label={t("menu.otherReaction")}
              title={t("menu.otherReaction")}
              onClick={() => setPicking("all")}
            >
              <PlusIcon size={18} />
            </button>
          </div>
        )}
      </Popover>
      <ReactionsDialog
        reaction={reaction}
        readOnly={readOnly}
        fallbackFocus={() =>
          bar.current
            ?.closest<HTMLElement>(".lr-message-row")
            ?.focus({ preventScroll: true })
        }
      />
    </div>
  );
}
