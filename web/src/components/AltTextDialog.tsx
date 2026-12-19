// "Bild beschreiben" (#575): the alt text of one picture its author sent
// already. Before sending, AttachmentDialog.tsx has it.

import { useId, useState } from "react";

import {
  ALT_TEXT_MAX,
  altTextLength,
  withoutControls,
} from "../messages/altText.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { AltTextField } from "./AltTextField.tsx";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";

export function AltTextDialog({
  open,
  name,
  preview,
  initial,
  pending = false,
  onSave,
  onClose,
}: {
  open: boolean;
  /** The picture's file name, for the label. */
  name: string;
  preview?: string;
  initial: string;
  pending?: boolean;
  onSave: (text: string) => void;
  onClose: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const formId = useId();
  const [text, setText] = useState(() => withoutControls(initial));
  const tooLong = altTextLength(text) > ALT_TEXT_MAX;
  const save = () => {
    if (!tooLong) onSave(text);
  };
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("altText.title")}
      dirty={text.trim() !== initial.trim()}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            disabled={tooLong}
            pending={pending}
            pendingLabel={t("altText.saving")}
          >
            {tc("save")}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className="lr-alt-form"
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        <AltTextField
          label={t("altText.label", { name })}
          preview={preview}
          text={text}
          onChange={setText}
          onSubmit={save}
          autoFocus
        />
      </form>
    </Modal>
  );
}
