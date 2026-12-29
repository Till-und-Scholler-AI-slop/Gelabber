// The message of a request to join, under the server's question if it asks
// one (GEL-150): in the directory's dialog and on the page of an invite link
// that leads to a request (GEL-153).

import { useRef, useState, type FormEvent, type ReactNode } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { MESSAGE_MAX, validateMessage } from "../discover/rules.ts";
import type { Listing } from "../discover/types.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { Field } from "./Field.tsx";
import { FormError } from "./FormError.tsx";
import { GhostButton } from "./ui/Button.tsx";
import { SubmitButton } from "./SubmitButton.tsx";
import "./requestJoinForm.css";

export function RequestJoinForm({
  asks,
  request,
  lead,
  onClose,
}: {
  asks: Pick<Listing, "request_prompt" | "message_required">;
  /** Sends the message: `useRequestJoin` or `useRequestInvite`. */
  request: {
    isPending: boolean;
    mutate: (
      message: string,
      on: { onSuccess?: () => void; onError: (error: Error) => void },
    ) => void;
  };
  lead: ReactNode;
  /** The dialog's: what "Abbrechen" and a sent request do. On a page the
   * form is all there is, and what shows next is the page's to say. */
  onClose?: () => void;
}) {
  const t = useT(discovery);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const [message, setMessage] = useState("");
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const { request_prompt: prompt, message_required: required } = asks;

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = validateMessage(message, required);
    if (code) {
      setFields({ message: fieldMessage("message", code) });
      return;
    }
    request.mutate(message, { onSuccess: onClose, onError: fromError });
  };

  return (
    <form
      ref={form}
      onSubmit={onSubmit}
      noValidate
      className="request-join-form"
    >
      {lead}
      <p>{t("request.moderators")}</p>
      <Field
        id="discover-request-message"
        label={
          prompt ?? t(required ? "request.messageRequired" : "request.message")
        }
        // The server's question does not say that an answer is optional.
        hint={t(
          prompt && !required ? "request.answerHint" : "request.messageHint",
        )}
        required={required}
        type="text"
        autoComplete="off"
        autoFocus={onClose !== undefined}
        maxLength={MESSAGE_MAX}
        value={message}
        onChange={(event) => {
          setMessage(event.target.value);
          clearField("message");
        }}
        error={errors.fields.message}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <div className={onClose ? "flex justify-end gap-2" : "flex flex-col"}>
        {onClose ? (
          <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        ) : null}
        <SubmitButton
          size={onClose ? "md" : "lg"}
          pending={request.isPending}
          pendingLabel={t("request.sending")}
          cooldown={cooldown}
        >
          {t(onClose ? "request.submit" : "actions.request")}
        </SubmitButton>
      </div>
    </form>
  );
}
