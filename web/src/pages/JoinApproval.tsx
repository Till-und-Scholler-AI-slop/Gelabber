// "Neue Mitglieder brauchen eine Freigabe" (GEL-153) in the settings section
// "Einladungen": the owner's alone, whether or not the server is listed.

import { useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { validatePrompt } from "../discover/rules.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { useUpdateServer } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { FormActions } from "./FormActions.tsx";
import { JoinQuestionFields } from "./JoinQuestionFields.tsx";
import { promptMessage } from "./promptMessage.ts";

type Form = { approval: boolean; prompt: string; required: boolean };

export function JoinApprovalForm({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const saved: Form = {
    approval: server.join_approval ?? false,
    prompt: server.join_request_prompt ?? "",
    required: server.join_message_required ?? false,
  };
  // What was edited; a field left alone follows what the server holds.
  const [draft, setDraft] = useState<Partial<Form>>({});
  const form: Form = { ...saved, ...draft };
  const { errors, clear, clearField, setFields, fromError } = useFormErrors();
  const update = useUpdateServer(server.id);
  const status = useInlineStatus();
  const changed = {
    ...(form.approval !== saved.approval
      ? { join_approval: form.approval }
      : {}),
    // Hidden while it is off, so what was typed there does not count.
    ...(form.approval && form.prompt.trim() !== saved.prompt
      ? { join_request_prompt: form.prompt.trim() }
      : {}),
    ...(form.approval && form.required !== saved.required
      ? { join_message_required: form.required }
      : {}),
  };
  const edit = (change: Partial<Form>) =>
    setDraft((current) => ({ ...current, ...change }));

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = form.approval ? validatePrompt(form.prompt) : null;
    if (code) {
      setFields({ join_request_prompt: promptMessage(code) });
      return;
    }
    status.clear();
    update.mutate(changed, {
      onSuccess: () => {
        // What was edited since stays, unsaved.
        setDraft((current) => (current === draft ? {} : current));
        status.show({ tone: "success", message: tc("saved") });
      },
      onError: (error) => {
        fromError(error);
        const code =
          error instanceof ApiError
            ? error.fields?.join_request_prompt
            : undefined;
        if (code) setFields({ join_request_prompt: promptMessage(code) });
      },
    });
  };

  return (
    <form onSubmit={onSubmit} noValidate className="settings-form">
      <Switch
        label={t("approval.label")}
        description={t("approval.hint")}
        checked={form.approval}
        onChange={(event) => edit({ approval: event.target.checked })}
      />
      {form.approval ? (
        <JoinQuestionFields
          prompt={form.prompt}
          required={form.required}
          error={errors.fields.join_request_prompt}
          onPrompt={(prompt) => {
            edit({ prompt });
            clearField("join_request_prompt");
          }}
          onRequired={(required) => edit({ required })}
        />
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
      <FormActions
        dirty={Object.keys(changed).length > 0}
        pending={update.isPending}
        status={status.status}
        onReset={() => {
          setDraft({});
          clear();
        }}
      />
    </form>
  );
}
