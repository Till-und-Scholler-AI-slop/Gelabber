// "Anhang bearbeiten" (GEL-307): the name of one file before it is sent,
// whether it is a spoiler, and a picture's alt text.

import { useId, useRef, useState } from "react";

import { fieldMessage } from "../auth/rules.ts";
import {
  ALT_TEXT_MAX,
  altTextLength,
  altTextOf,
  setAltText,
  withoutControls,
} from "../messages/altText.ts";
import {
  extensionOf,
  fileNameOf,
  setFileName,
  typedName,
} from "../messages/fileName.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { isSpoiler, setSpoiler } from "../messages/spoilers.ts";
import { AltTextField } from "./AltTextField.tsx";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { FormField } from "./ui/FormField.tsx";
import { Input } from "./ui/Input.tsx";

export function AttachmentDialog({
  file,
  preview,
  onClose,
}: {
  file: File;
  /** The picture; any other file has no alt text. */
  preview?: string;
  /** Saved or not: the file itself holds what was saved. */
  onClose: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const ids = useId();
  const nameId = `${ids}-name`;
  const formId = `${ids}-form`;
  const current = fileNameOf(file);
  const currentAlt = altTextOf(file) ?? "";
  const [name, setName] = useState(current);
  const [alt, setAlt] = useState(() => withoutControls(currentAlt));
  const [spoiler, setSpoilerMark] = useState(() => isSpoiler(file));
  const typed = typedName(current, name);
  const error =
    "name" in typed
      ? null
      : typed.error === "required"
        ? t("composer.fileNameRequired")
        : fieldMessage("filename", typed.error);
  const valid = !error && altTextLength(alt) <= ALT_TEXT_MAX;
  const save = () => {
    if (!valid || !("name" in typed)) return;
    setFileName(file, typed.name);
    if (preview) setAltText(file, alt);
    setSpoiler(file, spoiler);
    onClose();
  };
  // Once: coming back to the window must not select the half-typed name.
  const selected = useRef(false);
  return (
    <Modal
      open
      onClose={onClose}
      title={t("composer.editFile")}
      dirty={
        name !== current ||
        alt.trim() !== currentAlt ||
        spoiler !== isSpoiler(file)
      }
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            disabled={!valid}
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
        <FormField id={nameId} label={t("composer.fileName")} error={error}>
          <Input
            id={nameId}
            value={name}
            autoFocus
            autoComplete="off"
            invalid={error !== null}
            aria-describedby={fieldDescription(nameId, { error })}
            onChange={(event) => setName(event.target.value)}
            onFocus={(event) => {
              if (selected.current) return;
              selected.current = true;
              event.target.setSelectionRange(
                0,
                name.length - extensionOf(name).length,
              );
            }}
          />
        </FormField>
        {preview ? (
          <AltTextField
            label={t("composer.altText")}
            preview={preview}
            text={alt}
            onChange={setAlt}
            onSubmit={save}
          />
        ) : null}
        <Checkbox
          label={t("attachment.markSpoiler")}
          checked={spoiler}
          onChange={(event) => setSpoilerMark(event.target.checked)}
        />
      </form>
    </Modal>
  );
}
