// "View reactions" (GEL-100): every emoji of a message with its count, and
// the people behind the selected one. The desktop app has the same
// (chat/reaction_dialog.rs).

import { useContext, useId, useRef } from "react";

import { useSession } from "../auth/session.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { reactorsOf } from "../messages/reactions.ts";
import { Avatar } from "./Avatar.tsx";
import { latePicture } from "./latePicture.ts";
import { BotLabel } from "./BotLabel.tsx";
import { dialogFocusWhen } from "./dialogFocus.ts";
import { useMentions } from "./mentionContext.ts";
import { OpenProfile } from "./messagePaneContext.ts";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { nextChipIndex } from "./ui/chipKeys.ts";
import type { Reacting, ShownReaction } from "./useReaction.ts";
import { useShownPerson } from "../people/shownPerson.ts";

export function ReactionsDialog({
  reaction,
  readOnly,
  fallbackFocus,
}: {
  reaction: Reacting;
  readOnly: boolean;
  /** Takes the focus when the chip that opened it is gone. */
  fallbackFocus: () => void;
}) {
  const t = useT(chat);
  const { reactions, viewing, setViewing } = reaction;
  // The emoji shown may lose its last reaction meanwhile.
  const shown = reactions.find(({ emoji }) => emoji === viewing);
  return (
    <Modal
      open={viewing !== null}
      onClose={() => setViewing(null)}
      title={t("reactions.label")}
      fallbackFocus={fallbackFocus}
    >
      {viewing !== null ? (
        <Reactors
          reactions={reactions}
          shown={shown ?? reactions[0]!}
          onShow={setViewing}
          onRemove={
            readOnly ? undefined : (emoji) => void reaction.react(emoji, false)
          }
        />
      ) : null}
    </Modal>
  );
}

function Reactors({
  reactions,
  shown,
  onShow,
  onRemove,
}: {
  reactions: readonly ShownReaction[];
  shown: ShownReaction;
  onShow: (emoji: string) => void;
  onRemove?: (emoji: string) => void;
}) {
  const t = useT(chat);
  const id = useId();
  const me = useSession((state) => state.user);
  const { members } = useMentions();
  const openProfile = useContext(OpenProfile);
  const showPerson = useShownPerson();
  const people = useRef<HTMLDivElement>(null);
  const reactors = reactorsOf(shown.user_ids, members);
  return (
    <div className="lr-reactors">
      <div
        role="tablist"
        aria-orientation="vertical"
        aria-label={t("reactions.label")}
        className="lr-reactors-emoji"
      >
        {reactions.map(({ emoji, name, picture, user_ids }, index) => (
          <button
            key={emoji}
            type="button"
            role="tab"
            id={`${id}-${index}`}
            aria-controls={`${id}-people`}
            aria-selected={emoji === shown.emoji}
            aria-label={t("reactions.chipLabel", {
              emoji: name,
              count: user_ids.length,
            })}
            title={picture ? name : undefined}
            tabIndex={emoji === shown.emoji ? 0 : -1}
            {...dialogFocusWhen(emoji === shown.emoji)}
            onClick={() => onShow(emoji)}
            onKeyDown={(event) => {
              const next = nextChipIndex(
                event.key,
                index,
                reactions.map(() => false),
              );
              if (next === null) return;
              event.preventDefault();
              onShow(reactions[next]!.emoji);
              const tab = event.currentTarget.parentElement?.children[next];
              if (tab instanceof HTMLElement) tab.focus();
            }}
          >
            {picture ? (
              <img src={picture} alt="" draggable={false} />
            ) : (
              <span aria-hidden="true">{emoji}</span>
            )}
            <span aria-hidden="true">{user_ids.length}</span>
          </button>
        ))}
      </div>
      <div
        ref={people}
        role="tabpanel"
        id={`${id}-people`}
        aria-labelledby={`${id}-${reactions.indexOf(shown)}`}
        tabIndex={-1}
        className="lr-reactors-people"
      >
        <ul>
          {reactors.map(({ id: userId, member }, index) => {
            const own = userId === me?.id;
            const name = member?.name ?? (own ? me.name : undefined);
            const person = (
              <>
                {name === undefined ? (
                  <span className="lr-reactors-gone" aria-hidden="true" />
                ) : (
                  <Avatar
                    id={userId}
                    name={name}
                    url={
                      showPerson({
                        id: userId,
                        name,
                        avatar_url: own ? me.avatar_url : member?.avatar_url,
                      }).avatarUrl
                    }
                    decorative
                    lazy={latePicture(index)}
                  />
                )}
                <span>
                  {name ?? t("reactions.formerMember")}
                  <BotLabel of={member} />
                </span>
              </>
            );
            return (
              <li key={userId}>
                {name !== undefined && openProfile ? (
                  <button
                    type="button"
                    aria-haspopup="dialog"
                    className="lr-reactors-person"
                    onClick={() => openProfile(userId)}
                  >
                    {person}
                  </button>
                ) : (
                  <span className="lr-reactors-person">{person}</span>
                )}
                {own && onRemove ? (
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={t("menu.removeReaction", { emoji: shown.name })}
                    onClick={() => {
                      // The button goes with the reaction.
                      people.current?.focus({ preventScroll: true });
                      onRemove(shown.emoji);
                    }}
                  >
                    {t("reactions.remove")}
                  </Button>
                ) : null}
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
