// "Serverprofil bearbeiten" (GEL-91): the name the user goes by in one
// server, in place of their account's name there. Empty uses the account's
// name. Every member may set it; in a timeout the server refuses, and the
// form says so.

import { useId, useState, type FormEvent } from "react";

import { ApiError, type FieldCode } from "../api/client.ts";
import { NAME_MAX, validateName } from "../auth/rules.ts";
import { useSession } from "../auth/session.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { useSetOwnNickname } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { FormError } from "./FormError.tsx";
import { Modal } from "./Modal.tsx";
import { SubmitButton } from "./SubmitButton.tsx";
import { Button } from "./ui/Button.tsx";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { FormField } from "./ui/FormField.tsx";
import { Input } from "./ui/Input.tsx";

const NICKNAME_ERROR = {
  too_long: "serverProfile.tooLong",
  invalid: "serverProfile.invalid",
  reserved: "serverProfile.reserved",
} as const satisfies Partial<Record<FieldCode, string>>;

const nicknameError = (code: FieldCode): keyof typeof NICKNAME_ERROR =>
  code in NICKNAME_ERROR ? (code as keyof typeof NICKNAME_ERROR) : "invalid";

export function ServerProfileDialog({
  server,
  open,
  onClose,
}: {
  server: Pick<ServerDetail, "id" | "members">;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  return (
    <Modal open={open} onClose={onClose} title={t("serverProfile.title")}>
      {/* Each time it opens: the nickname saved. */}
      {open ? <ServerProfileForm server={server} onDone={onClose} /> : null}
    </Modal>
  );
}

function ServerProfileForm({
  server,
  onDone,
}: {
  server: Pick<ServerDetail, "id" | "members">;
  onDone: () => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const fieldId = useId();
  const user = useSession((state) => state.user);
  const own = server.members.find((member) => member.user_id === user?.id);
  const [value, setValue] = useState(own?.nickname ?? "");
  const { errors, clearField, setFields, fromError } = useFormErrors();
  const save = useSetOwnNickname(server.id);
  const hint = t("serverProfile.hint");
  const error = errors.fields.nickname ?? null;
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    // Empty clears it, as the server reads it.
    const code = value.trim() === "" ? null : validateName(value);
    if (code) {
      setFields({ nickname: t(NICKNAME_ERROR[nicknameError(code)]) });
      return;
    }
    save.mutate(value, {
      onSuccess: onDone,
      onError: (failure) => {
        const field =
          failure instanceof ApiError ? failure.fields.nickname : undefined;
        if (field)
          setFields({ nickname: t(NICKNAME_ERROR[nicknameError(field)]) });
        else fromError(failure);
      },
    });
  };
  return (
    <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
      <FormField
        id={fieldId}
        label={t("serverProfile.label")}
        hint={hint}
        error={error}
      >
        <Input
          id={fieldId}
          autoFocus
          autoComplete="off"
          maxLength={NAME_MAX}
          placeholder={user?.name}
          value={value}
          invalid={Boolean(error)}
          aria-describedby={fieldDescription(fieldId, { error, hint })}
          onChange={(event) => {
            setValue(event.target.value);
            clearField("nickname");
          }}
        />
      </FormField>
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onDone}>
          {tc("cancel")}
        </Button>
        <SubmitButton
          pending={save.isPending}
          pendingLabel={t("serverProfile.saving")}
        >
          {tc("save")}
        </SubmitButton>
      </div>
    </form>
  );
}
