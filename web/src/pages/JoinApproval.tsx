// "Beitritt nur mit Freigabe" (GEL-153) under the invites: the owner's
// alone, whether or not the server is listed. The switches apply at once,
// the question waits for the save bar.

import { useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { SaveBar } from "../components/SaveBar.tsx";
import { SwitchRow } from "../components/SettingsRows.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { validatePrompt } from "../discover/rules.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { useUpdateServer } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { JoinQuestionFields } from "./JoinQuestionFields.tsx";
import { promptMessage } from "./promptMessage.ts";
import { useUnsavedForm } from "./unsavedForms.ts";

export function JoinApprovalForm({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const saved = server.join_request_prompt ?? "";
  // What was typed; `null` follows what the server holds.
  const [draft, setDraft] = useState<string | null>(null);
  const prompt = draft ?? saved;
  const { errors, clear, clearField, setFields, fromError } = useFormErrors();
  const update = useUpdateServer(server.id);
  const at = useUpdateServer(server.id);
  const status = useInlineStatus();
  // Hidden while it is off, so what was typed there does not count.
  const dirty = server.join_approval && prompt.trim() !== saved;
  useUnsavedForm(dirty);

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!dirty || update.isPending) return;
    const code = validatePrompt(prompt);
    if (code) {
      setFields({ join_request_prompt: promptMessage(code) });
      return;
    }
    status.clear();
    update.mutate(
      { join_request_prompt: prompt.trim() },
      {
        onSuccess: () => {
          // What was typed since stays, unsaved.
          setDraft((current) => (current === draft ? null : current));
          status.show({ tone: "success", message: tc("saved") });
        },
        onError: (error) => {
          fromError(error);
          const code =
            error instanceof ApiError
              ? error.fields.join_request_prompt
              : undefined;
          if (code) setFields({ join_request_prompt: promptMessage(code) });
        },
      },
    );
  };

  return (
    <form
      onSubmit={onSubmit}
      noValidate
      className="server-form server-form--below"
      aria-label={t("approval.label")}
    >
      <SwitchRow
        setting="approval"
        label={t("approval.label")}
        hint={t("approval.hint")}
        checked={server.join_approval}
        onChange={(join_approval) => at.mutate({ join_approval })}
      />
      {server.join_approval ? (
        <JoinQuestionFields
          prompt={prompt}
          required={server.join_message_required}
          error={errors.fields.join_request_prompt}
          onPrompt={(value) => {
            setDraft(value);
            clearField("join_request_prompt");
          }}
          onRequired={(join_message_required) =>
            at.mutate({ join_message_required })
          }
        />
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
      <SaveBar
        dirty={dirty}
        pending={update.isPending}
        status={status.status}
        onDiscard={() => {
          setDraft(null);
          clear();
        }}
      />
    </form>
  );
}
