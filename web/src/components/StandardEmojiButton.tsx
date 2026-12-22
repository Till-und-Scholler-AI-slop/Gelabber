import { useState } from "react";

import { SmileIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { EmojiPickerLoader } from "./ReactionBar.tsx";
import { NO_SERVER_EMOJI, ServerEmojiContext } from "./serverEmojiContext.ts";
import { Button } from "./ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

/** Picks one emoji of the standard set, or none (""), in front of a text
 * field: for a status (GEL-111) and a server tag (GEL-98), which are both
 * seen outside any server. */
export function StandardEmojiButton({
  title,
  value,
  onChange,
}: {
  /** The picker's. */
  title: string;
  value: string;
  onChange: (emoji: string) => void;
}) {
  const t = useT(shell);
  const [picking, setPicking] = useState(false);
  const pick = (emoji: string) => {
    onChange(emoji);
    setPicking(false);
  };
  return (
    <>
      <button
        type="button"
        className="emoji-field-button"
        aria-haspopup="dialog"
        aria-label={
          value ? t("status.emoji.change", { emoji: value }) : t("status.emoji")
        }
        title={t("status.emoji")}
        onClick={() => setPicking(true)}
      >
        {value ? (
          <span aria-hidden="true">{value}</span>
        ) : (
          <SmileIcon size={18} />
        )}
      </button>
      <Modal
        open={picking}
        onClose={() => setPicking(false)}
        title={title}
        wide
        footer={
          value ? (
            <Button variant="ghost" onClick={() => pick("")}>
              {t("status.emoji.remove")}
            </Button>
          ) : undefined
        }
      >
        {picking ? (
          <ServerEmojiContext.Provider value={NO_SERVER_EMOJI}>
            <EmojiPickerLoader
              marked={value ? new Set([value]) : undefined}
              onSelect={pick}
            />
          </ServerEmojiContext.Provider>
        ) : null}
      </Modal>
    </>
  );
}
