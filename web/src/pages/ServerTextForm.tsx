// A text of the server itself in its settings, the welcome text (GEL-156) or
// the rules (GEL-160): written like a message, with the same suggestions,
// but it mentions nobody.

import { useMemo, type FormEvent } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { MentionContext } from "../components/mentionContext.ts";
import {
  MessageTextField,
  useMessageText,
  useWhenTextReady,
} from "../components/MessageTextField.tsx";
import { ServerEmojiContext } from "../components/serverEmojiContext.ts";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import { useUpdateServer } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { FormActions } from "./FormActions.tsx";
import { ServerText } from "./ServerText.tsx";

type ServerTextFormProps = {
  server: ServerDetail;
  field: "welcome_text" | "rules_text";
  /** The server's text in wire form, empty for none. */
  saved: string;
  max: number;
  label: string;
  hint: string;
};

export function ServerTextForm(props: ServerTextFormProps) {
  const { server } = props;
  const mentions = useMemo(
    () => ({
      members: [],
      mentionable: [],
      roles: [],
      channels: channelOptions(server),
      me: undefined,
      keywords: false,
    }),
    [server],
  );
  return (
    <MentionContext.Provider value={mentions}>
      <ServerEmojiContext.Provider value={server.emoji}>
        <TextForm {...props} />
      </ServerEmojiContext.Provider>
    </MentionContext.Provider>
  );
}

function TextForm({
  server,
  field,
  saved,
  max,
  label,
  hint,
}: ServerTextFormProps) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const { errors, clear, clearField, fromError } = useFormErrors();
  const update = useUpdateServer(server.id);
  const status = useInlineStatus();
  const changed = () => clearField(field);
  const text = useMessageText(saved, max, changed);
  const { code, wire, typed } = text;
  const save = useWhenTextReady(text, () => {
    status.clear();
    update.mutate(
      { [field]: wire },
      {
        onSuccess: () => {
          // What was typed since stays, unsaved.
          text.setTyped((current) => (current === typed ? null : current));
          status.show({ tone: "success", message: tc("saved") });
        },
        onError: fromError,
      },
    );
  });
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (code) text.input.current?.focus();
    else save();
  };
  return (
    <>
      <form
        onSubmit={onSubmit}
        noValidate
        className="settings-form server-text"
      >
        <MessageTextField
          text={text}
          label={label}
          hint={hint}
          error={code ? fieldMessage(field, code) : errors.fields[field]}
          rows={4}
          onChange={changed}
        />
        {wire ? (
          <div className="server-text__preview">
            <h3 className="ui-label">{t("serverText.preview")}</h3>
            <ServerText server={server} text={wire} />
          </div>
        ) : null}
        <FormError message={errors.form} reference={errors.reference} />
        <FormActions
          dirty={text.dirty}
          pending={update.isPending}
          status={status.status}
          onReset={() => {
            text.setTyped(null);
            clear();
          }}
        />
      </form>
      {text.suggestions.dialog}
    </>
  );
}
