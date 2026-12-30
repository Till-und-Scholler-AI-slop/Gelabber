// Server settings › Regeln und Begrüßung: the rules (GEL-160) and the
// welcome text (GEL-156), both written like a message and saved together,
// and the switches about them, which apply at once.

import { useId, useMemo, type FormEvent } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { confirmAction } from "../components/confirm.ts";
import { FormError } from "../components/FormError.tsx";
import { MentionContext } from "../components/mentionContext.ts";
import {
  MessageTextField,
  useMessageText,
  useWhenTextReady,
  type MessageText,
} from "../components/MessageTextField.tsx";
import { SaveBar } from "../components/SaveBar.tsx";
import { ServerEmojiContext } from "../components/serverEmojiContext.ts";
import {
  SelectRow,
  SettingRow,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import { CONTENT_MAX } from "../messages/rules.ts";
import { useAskRulesAgain, useUpdateServer } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ServerText } from "./ServerText.tsx";
import { useUnsavedForm } from "./unsavedForms.ts";

const RULES_MAX = 4000;

export function ServerGreeting({ server }: { server: ServerDetail }) {
  // It mentions nobody.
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
        <GreetingForm server={server} />
      </ServerEmojiContext.Provider>
    </MentionContext.Provider>
  );
}

function GreetingForm({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const { errors, clear, clearField, fromError } = useFormErrors();
  const update = useUpdateServer(server.id);
  const at = useUpdateServer(server.id);
  const status = useInlineStatus();
  const rules = useMessageText(server.rules?.text ?? "", RULES_MAX, () =>
    clearField("rules_text"),
  );
  const welcome = useMessageText(server.welcome?.text ?? "", CONTENT_MAX, () =>
    clearField("welcome_text"),
  );
  const dirty = rules.dirty || welcome.dirty;
  useUnsavedForm(dirty);
  const send = () => {
    status.clear();
    update.mutate(
      {
        ...(rules.dirty ? { rules_text: rules.wire } : {}),
        ...(welcome.dirty ? { welcome_text: welcome.wire } : {}),
      },
      {
        onSuccess: () => {
          // What was typed since stays, unsaved.
          for (const text of [rules, welcome])
            text.setTyped((current) =>
              current === text.typed ? null : current,
            );
          status.show({ tone: "success", message: tc("saved") });
        },
        onError: fromError,
      },
    );
  };
  const save = useWhenTextReady(rules, useWhenTextReady(welcome, send));
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const wrong = [rules, welcome].find((text) => text.code);
    if (wrong) wrong.input.current?.focus();
    else if (dirty) save();
  };
  return (
    <>
      <form onSubmit={onSubmit} noValidate className="server-form server-text">
        <ServerTextField
          server={server}
          field="rules_text"
          text={rules}
          label={t("rules.label")}
          error={errors.fields.rules_text}
        />
        {server.rules ? (
          <SwitchRow
            setting="required"
            label={t("rules.requiredLabel")}
            hint={t("rules.requiredHint")}
            checked={server.rules.required}
            onChange={(required) => at.mutate({ rules_required: required })}
          />
        ) : null}
        {server.rules?.required && server.role === "owner" ? (
          <AskAgain serverId={server.id} />
        ) : null}
        <ServerTextField
          server={server}
          field="welcome_text"
          text={welcome}
          label={t("welcomeText.label")}
          error={errors.fields.welcome_text}
        />
        <WelcomeMessages server={server} />
        <FormError message={errors.form} reference={errors.reference} />
        <SaveBar
          dirty={dirty}
          pending={update.isPending}
          status={status.status}
          onDiscard={() => {
            rules.setTyped(null);
            welcome.setTyped(null);
            clear();
          }}
        />
      </form>
      {rules.suggestions.dialog}
      {welcome.suggestions.dialog}
    </>
  );
}

function ServerTextField({
  server,
  field,
  text,
  label,
  error,
}: {
  server: ServerDetail;
  field: "rules_text" | "welcome_text";
  text: MessageText;
  label: string;
  error: string | undefined;
}) {
  const t = useT(serverSettings);
  return (
    <div className="server-text__field" data-setting={field}>
      <MessageTextField
        text={text}
        label={label}
        error={text.code ? fieldMessage(field, text.code) : error}
        rows={4}
      />
      {/* Saved, it needs no second look. */}
      {text.dirty && text.wire ? (
        <div className="server-text__preview">
          <h3 className="ui-label">{t("serverText.preview")}</h3>
          <ServerText server={server} text={text.wire} />
        </div>
      ) : null}
    </div>
  );
}

function AskAgain({ serverId }: { serverId: string }) {
  const t = useT(serverSettings);
  const askAgain = useAskRulesAgain(serverId);
  const status = useInlineStatus();
  const ask = async () => {
    const confirmed = await confirmAction({
      title: t("rules.askAgainTitle"),
      message: t("rules.askAgainMessage"),
      confirmLabel: t("rules.askAgain"),
      tone: "neutral",
    });
    if (!confirmed) return;
    status.clear();
    askAgain.mutate(undefined, {
      onSuccess: () =>
        status.show({ tone: "success", message: t("rules.askedAgain") }),
    });
  };
  return (
    <SettingRow label={t("rules.askAgainTitle")} status={status.status}>
      <Button size="sm" pending={askAgain.isPending} onClick={() => void ask()}>
        {t("rules.askAgain")}
      </Button>
    </SettingRow>
  );
}

/** Whether a line in a text channel says who joined, and which channel
 * (GEL-138). */
function WelcomeMessages({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const update = useUpdateServer(server.id);
  const id = useId();
  const current = server.system_channel_id;
  const channels = server.channels.filter((c) => c.kind === "text");
  const chosen = channels.find((c) => c.id === current);
  // Switched on, it starts with a channel that new members see.
  const first = channels.find((c) => !c.limited) ?? channels[0];
  const choose = (channel: string) =>
    update.mutate({ system_channel_id: channel });
  return (
    <>
      <SwitchRow
        setting="welcome-messages"
        label={t("welcome.label")}
        hint={t(first ? "welcome.hint" : "welcome.noChannel")}
        checked={current !== null}
        disabled={current === null && !first}
        onChange={(on) => choose(on && first ? first.id : "")}
      />
      {current === null ? null : (
        <SelectRow
          id={id}
          label={t("welcome.channelLabel")}
          hint={chosen?.limited ? t("welcome.limited") : undefined}
          options={[
            ...(chosen ? [] : [{ value: current, label: t("afk.hidden") }]),
            ...channels.map((c) => ({ value: c.id, label: c.name })),
          ]}
          value={current}
          onChange={choose}
        />
      )}
    </>
  );
}
