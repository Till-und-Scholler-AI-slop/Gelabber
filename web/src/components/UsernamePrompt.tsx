// Once for an account whose username was generated (GEL-269): pick one, or
// keep it. Either answer is saved with the account, so no device asks again.

import { useMutation } from "@tanstack/react-query";
import { useId, useRef, useState, type FormEvent } from "react";

import { fieldMessage } from "../auth/rules.ts";
import {
  claimProfileWrite,
  updateProfile,
  useProfileWrites,
} from "../auth/session.ts";
import type { ProfilePatch, User } from "../auth/types.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { normaliseUsername, validateUsername } from "../auth/username.ts";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { hasActiveMedia, useVoice } from "../voice/voiceStore.ts";
import { FormError } from "./FormError.tsx";
import { Modal } from "./Modal.tsx";
import { SubmitButton } from "./SubmitButton.tsx";
import { Button } from "./ui/Button.tsx";
import { UsernameField } from "./UsernameField.tsx";

/** Names no username, so a stale dialog takes back none picked elsewhere. */
const KEEP: ProfilePatch = { username_chosen: true };

async function save(patch: ProfilePatch, release: () => void) {
  try {
    return await updateProfile(patch);
  } finally {
    release();
  }
}

export function UsernamePrompt({ user }: { user: User }) {
  const t = useT(auth);
  const tc = useT(common);
  const formId = useId();
  const textId = useId();
  const inCall = useVoice(hasActiveMedia);
  const [kept, setKept] = useState(false);
  const [username, setUsername] = useState(user.username);
  const form = useRef<HTMLFormElement>(null);
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const busy = useProfileWrites((state) => state.pending > 0);

  // Saved, the account's `username_chosen` closes the dialog.
  const saving = useMutation({
    mutationFn: (release: () => void) => {
      const typed = normaliseUsername(username);
      return save(
        typed === user.username ? KEEP : { username: typed },
        release,
      );
    },
    onError: fromError,
  });
  const keep = () => {
    if (saving.isPending) return;
    setKept(true);
    const release = claimProfileWrite();
    // Not saved, the question only comes back with the next start.
    if (release) save(KEEP, release).catch(() => {});
  };
  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    const code = validateUsername(username);
    if (code) {
      setFields({ username: fieldMessage("username", code) });
      return;
    }
    const release = claimProfileWrite();
    if (release) saving.mutate(release);
  };

  return (
    <Modal
      open={!user.username_chosen && !kept && !inCall}
      title={t("usernamePrompt.title")}
      describedBy={textId}
      onClose={keep}
      footer={
        <>
          <Button variant="ghost" disabled={saving.isPending} onClick={keep}>
            {t("usernamePrompt.keep", { username: user.username })}
          </Button>
          <SubmitButton
            form={formId}
            pending={saving.isPending}
            pendingLabel={t("usernamePrompt.saving")}
            disabled={busy && !saving.isPending}
            cooldown={cooldown}
          >
            {tc("save")}
          </SubmitButton>
        </>
      }
    >
      <form
        ref={form}
        id={formId}
        onSubmit={onSubmit}
        noValidate
        className="flex flex-col gap-4"
      >
        <p id={textId}>{t("usernamePrompt.text")}</p>
        <UsernameField
          id="username-prompt"
          autoFocus
          value={username}
          onChange={(value) => {
            setUsername(value);
            clearField("username");
          }}
          error={errors.fields.username}
        />
        <FormError message={errors.form} reference={errors.reference} />
      </form>
    </Modal>
  );
}
