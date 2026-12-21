// "Spitzname festlegen" (GEL-313): a name for a friend that only the
// viewer sees, at most 32 characters, trimmed.

import { useEffect, useId, useState, type FormEvent } from "react";

import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { people } from "../i18n/catalogs/people.ts";
import { NICKNAME_MAX, nicknameProblem, useSetNickname } from "./nicknames.ts";
import {
  closeNickname,
  useNicknameTarget,
  type NicknameTarget,
} from "./requests.ts";

/** Mounted once in the app shell. */
export function NicknameHost() {
  const target = useNicknameTarget((state) => state.target);
  // Not carried over to the next account signed in.
  useEffect(() => closeNickname, []);
  return <NicknameDialog target={target} onClose={closeNickname} />;
}

export function NicknameDialog({
  target,
  onClose,
}: {
  target: NicknameTarget | null;
  onClose: () => void;
}) {
  const t = useT(people);
  const tc = useT(common);
  const formId = useId();
  return (
    <Modal
      open={target !== null}
      onClose={onClose}
      title={target ? t("nickname.title", { name: target.name }) : ""}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button type="submit" form={formId}>
            {tc("save")}
          </Button>
        </>
      }
    >
      {target ? (
        <NicknameForm
          key={target.id}
          id={formId}
          target={target}
          onDone={onClose}
        />
      ) : null}
    </Modal>
  );
}

function NicknameForm({
  id,
  target,
  onDone,
}: {
  id: string;
  target: NicknameTarget;
  onDone: () => void;
}) {
  const t = useT(people);
  const fieldId = useId();
  const save = useSetNickname();
  const [value, setValue] = useState(target.nickname);
  const [error, setError] = useState<string | null>(null);
  const hint = t("nickname.hint", { max: NICKNAME_MAX });
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const problem = nicknameProblem(value);
    if (problem) {
      setError(t(`nickname.${problem}`, { max: NICKNAME_MAX }));
      return;
    }
    save.mutate({ userId: target.id, nickname: value });
    onDone();
  };
  return (
    <form id={id} onSubmit={onSubmit} noValidate>
      <FormField
        id={fieldId}
        label={t("nickname.label")}
        hint={hint}
        error={error}
      >
        <Input
          id={fieldId}
          autoFocus
          autoComplete="off"
          value={value}
          invalid={Boolean(error)}
          aria-describedby={fieldDescription(fieldId, { error, hint })}
          onChange={(event) => {
            setValue(event.target.value);
            setError(null);
          }}
        />
      </FormField>
    </form>
  );
}
