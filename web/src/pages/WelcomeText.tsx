// "Willkommenstext" in the server settings (GEL-156): written like a
// message, with the same suggestions and limit, but it mentions nobody.

import { useId, useMemo, useRef, useState, type FormEvent } from "react";
import { flushSync } from "react-dom";

import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { DraftField } from "../components/DraftField.tsx";
import { FormError } from "../components/FormError.tsx";
import {
  MentionContext,
  useMentions,
  useNamed,
} from "../components/mentionContext.ts";
import { ServerEmojiContext } from "../components/serverEmojiContext.ts";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import {
  useEmojiConversion,
  useWhenReady,
} from "../components/useEmojiConversion.ts";
import { useSuggestions } from "../components/useSuggestions.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import {
  emojiOfToday,
  fromWire,
  namesIn,
  withTokens,
} from "../messages/mentions.ts";
import {
  CONTENT_MAX,
  normaliseContent,
  validateContent,
} from "../messages/rules.ts";
import { useUpdateServer } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { FormActions } from "./FormActions.tsx";
import { WelcomeContent } from "./WelcomeContent.tsx";
// The field's look: this page may not have loaded it.
import "../components/chat.css";

export function WelcomeText({ server }: { server: ServerDetail }) {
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
        <WelcomeForm server={server} />
      </ServerEmojiContext.Provider>
    </MentionContext.Provider>
  );
}

function WelcomeForm({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const id = useId();
  const countId = useId();
  const { channels } = useMentions();
  const { emoji } = server;
  const saved = server.welcome?.text ?? "";
  // What was typed; `null` follows the server's text.
  const [typed, setTyped] = useState<string | null>(null);
  const draft = typed ?? fromWire(saved, [], [], channels, emoji);
  const { errors, clear, clearField, fromError } = useFormErrors();
  const update = useUpdateServer(server.id);
  const status = useInlineStatus();
  const input = useRef<HTMLTextAreaElement>(null);
  const change = (text: string) => {
    setTyped(text);
    clearField("welcome_text");
  };
  const suggestions = useSuggestions(draft, (text, caret) => {
    // At once, as in the composer.
    flushSync(() => change(text));
    input.current?.setSelectionRange(caret, caret);
  });
  const emojiCodes = useEmojiConversion(draft, emoji);
  const picked = useMemo(
    () => new Map([...namesIn(saved, [], [], channels), ...suggestions.picked]),
    [saved, channels, suggestions.picked],
  );
  const named = useNamed(draft, picked);
  const wire = normaliseContent(emojiCodes.convert(withTokens(draft, named)));
  const code = wire === "" ? null : validateContent(wire);
  const error = code
    ? fieldMessage("welcome_text", code)
    : errors.fields.welcome_text;
  const save = useWhenReady(emojiCodes.ready, draft, () => {
    status.clear();
    update.mutate(
      { welcome_text: wire },
      {
        onSuccess: () => {
          // What was typed since stays, unsaved.
          setTyped((current) => (current === typed ? null : current));
          status.show({ tone: "success", message: tc("saved") });
        },
        onError: fromError,
      },
    );
  });
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (code) input.current?.focus();
    else save();
  };
  const hint = t("welcomeText.hint");
  const described = { hint, error, extra: countId };
  return (
    <>
      <form
        onSubmit={onSubmit}
        noValidate
        className="settings-form welcome-text"
      >
        <FormField
          id={id}
          label={t("welcomeText.label")}
          hint={hint}
          error={error}
        >
          <div className="lr-message-edit">
            {suggestions.list}
            <DraftField
              ref={input}
              id={id}
              rows={4}
              value={draft}
              named={named}
              invalid={Boolean(error)}
              {...suggestions.fieldProps}
              aria-describedby={fieldDescription(id, described)}
              onChange={(event) => {
                change(event.target.value);
                suggestions.track(event.target);
              }}
              onKeyDown={(event) => void suggestions.onKeyDown(event)}
            />
          </div>
          <p
            id={countId}
            className={code === "too_long" ? "ui-field-error" : "ui-hint"}
          >
            {t("welcomeText.count", {
              length: String(Array.from(wire).length),
              max: String(CONTENT_MAX),
            })}
          </p>
        </FormField>
        {wire ? (
          <div className="welcome-text__preview">
            <h3 className="ui-label">{t("welcomeText.preview")}</h3>
            <WelcomeContent server={server} text={wire} />
          </div>
        ) : null}
        <FormError message={errors.form} reference={errors.reference} />
        <FormActions
          dirty={typed !== null && wire !== emojiOfToday(saved, emoji)}
          pending={update.isPending}
          status={status.status}
          onReset={() => {
            setTyped(null);
            clear();
          }}
        />
      </form>
      {suggestions.dialog}
    </>
  );
}
