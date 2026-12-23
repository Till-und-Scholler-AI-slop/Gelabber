import { useRef, useState, type FormEvent, type ReactNode } from "react";

import { fieldMessage, validateName } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { Field } from "./Field.tsx";
import { FormError } from "./FormError.tsx";
import { SubmitButton } from "./SubmitButton.tsx";
import { Button } from "./ui/Button.tsx";

/** The name of a bot or a webhook, new or changed, by the rules of an
 * account's name. */
export function NameForm({
  id,
  initial,
  submit,
  pendingLabel,
  pending,
  onClose,
  onSubmit,
  children,
}: {
  id: string;
  initial: string;
  submit: string;
  pendingLabel: string;
  pending: boolean;
  onClose: () => void;
  onSubmit: (name: string, onError: (error: unknown) => void) => void;
  /** More fields, under the name. */
  children?: ReactNode;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const [name, setName] = useState(initial);
  const { errors, clearField, setFields, fromError } = useFormErrors(form);
  const send = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (pending) return;
    const code = validateName(name);
    if (code) setFields({ name: fieldMessage("name", code) });
    else onSubmit(name.trim(), fromError);
  };
  return (
    <form ref={form} onSubmit={send} noValidate className="flex flex-col gap-5">
      <Field
        id={id}
        label={t("bots.nameLabel")}
        type="text"
        autoFocus
        autoComplete="off"
        value={name}
        onChange={(event) => {
          setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
      />
      {children}
      <FormError message={errors.form} reference={errors.reference} />
      <div className="settings-actions">
        <SubmitButton pending={pending} pendingLabel={pendingLabel}>
          {submit}
        </SubmitButton>
        <Button variant="ghost" onClick={onClose}>
          {tc("cancel")}
        </Button>
      </div>
    </form>
  );
}
