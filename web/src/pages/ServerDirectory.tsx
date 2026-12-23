// The server settings section "Verzeichnis" (discovery, v0.10): the owner's
// listing form with a preview. The join requests are in JoinRequests.tsx.

import { useId, useRef, useState, type FormEvent } from "react";

import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { MeasureDetails } from "../components/MeasureDetails.tsx";
import { StandardEmojiButton } from "../components/StandardEmojiButton.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { Input } from "../components/ui/Input.tsx";
import { RadioCard } from "../components/ui/RadioCard.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import {
  useListingSettings,
  useSaveListingSettings,
} from "../discover/queries.ts";
import {
  validateDescription,
  validateLanguage,
  validatePrompt,
  validateTag,
  validateTopic,
} from "../discover/rules.ts";
import { TOPICS, topicName } from "../discover/topics.ts";
import type {
  DirectoryLanguage,
  JoinMode,
  Listing,
  ListingSettings,
} from "../discover/types.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { peopleCount } from "../servers/roles.ts";
import type { ServerDetail } from "../servers/types.ts";
import { DiscoverRow } from "./DiscoverPage.tsx";
import { descriptionMessage } from "./descriptionMessage.ts";
import { FormActions } from "./FormActions.tsx";
import { JoinQuestionFields } from "./JoinQuestionFields.tsx";
import { promptMessage } from "./promptMessage.ts";
import { ServerDescriptionField } from "./ServerDescriptionField.tsx";
import "./serverDirectory.css";

/** The listing form: the owner's alone. */
export function ListingSettingsPanel({
  server,
  languages,
}: {
  server: ServerDetail;
  languages: readonly DirectoryLanguage[];
}) {
  const t = useT(serverSettings);
  const { data, error, isFetching, refetch } = useListingSettings(
    server.id,
    true,
  );
  if (!data)
    return error ? (
      <LoadError
        message={t("directory.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    ) : (
      <p className="settings-hint">{t("directory.loading")}</p>
    );
  return <ListingForm server={server} settings={data} languages={languages} />;
}

type Form = {
  listed: boolean;
  description: string;
  language: string;
  topic: string;
  join_mode: JoinMode;
  tag: string;
  tag_emoji: string;
  request_prompt: string;
  message_required: boolean;
};

/** The description is the server's own, which "Allgemein" edits too, and so
 * is what a request is asked, which "Einladungen" does (GEL-153). */
const formOf = (settings: ListingSettings, server: ServerDetail): Form => ({
  // An 18+ server is never listed (GEL-264), whatever was read before.
  listed: settings.listed && !server.adult,
  description: server.description,
  language: settings.language ?? "",
  topic: settings.topic ?? "",
  join_mode: settings.join_mode,
  tag: settings.tag ?? "",
  tag_emoji: settings.tag_emoji ?? "",
  request_prompt: server.join_request_prompt ?? "",
  message_required: server.join_message_required,
});

function ListingForm({
  server,
  settings,
  languages,
}: {
  server: ServerDetail;
  settings: ListingSettings;
  languages: readonly DirectoryLanguage[];
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const ids = useId();
  const formRef = useRef<HTMLFormElement>(null);
  const saved = formOf(settings, server);
  // What was edited; a field left alone follows what the server holds.
  const [draft, setDraft] = useState<Partial<Form>>({});
  // Nor does the wish to list it outlast the mark.
  if (server.adult && draft.listed) {
    const rest = { ...draft };
    delete rest.listed;
    setDraft(rest);
  }
  const form: Form = { ...saved, ...draft };
  const { errors, clear, clearField, setFields, fromError } =
    useFormErrors(formRef);
  const save = useSaveListingSettings(server.id);
  const status = useInlineStatus();
  // Only a listed server has a tag (GEL-98).
  const offersTag = form.listed;
  // Every way in takes a request (GEL-153): the listing's own choice waits,
  // and what a request is asked is edited with that setting.
  const approval = server.join_approval;
  // What a request has to say (GEL-150): only where there are requests.
  const offersPrompt = !approval && form.join_mode === "request";
  const dirty =
    form.listed !== saved.listed ||
    form.description.trim() !== saved.description ||
    form.language !== saved.language ||
    form.topic !== saved.topic ||
    form.join_mode !== saved.join_mode ||
    (offersTag &&
      (form.tag.trim() !== saved.tag || form.tag_emoji !== saved.tag_emoji)) ||
    (offersPrompt &&
      (form.request_prompt.trim() !== saved.request_prompt ||
        form.message_required !== saved.message_required));
  const languageId = `${ids}-language`;
  const topicId = `${ids}-topic`;
  const tagId = `${ids}-tag`;

  const edit = <K extends keyof Form>(field: K, value: Form[K]) => {
    setDraft((current) => ({ ...current, [field]: value }));
    clearField(field);
    // Only a listed server needs these two.
    if (field === "listed") {
      clearField("description");
      clearField("topic");
    }
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const fields: Record<string, string> = {};
    const description = validateDescription(form.description, form.listed);
    if (description) fields.description = descriptionMessage(description);
    if (validateLanguage(form.language, languages))
      fields.language = t("directory.languageRequired");
    if (validateTopic(form.topic, form.listed))
      fields.topic = t("directory.topicRequired");
    const tag = offersTag ? validateTag(form.tag, form.tag_emoji) : null;
    if (tag)
      fields.tag = t(
        tag === "required" ? "directory.tagRequired" : "directory.tagInvalid",
      );
    const prompt = offersPrompt ? validatePrompt(form.request_prompt) : null;
    if (prompt) fields.request_prompt = promptMessage(prompt);
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    status.clear();
    save.mutate(
      {
        listed: form.listed,
        description: form.description.trim(),
        language: form.language,
        topic: form.topic,
        join_mode: form.join_mode,
        ...(offersTag
          ? { tag: form.tag.trim(), tag_emoji: form.tag_emoji }
          : {}),
        ...(offersPrompt
          ? {
              request_prompt: form.request_prompt.trim(),
              message_required: form.message_required,
            }
          : {}),
      },
      {
        onSuccess: () => {
          setDraft((current) => (current === draft ? {} : current));
          status.show({ tone: "success", message: tc("saved") });
        },
        onError: fromError,
      },
    );
  };

  const preview: Listing = {
    server_id: server.id,
    name: server.name,
    icon_url: server.icon_url ?? null,
    description: form.description.trim(),
    language: form.language,
    topic: form.topic,
    member_count: peopleCount(server),
    join_mode: approval ? "request" : form.join_mode,
    request_prompt: null,
    message_required: false,
    member: false,
    request: null,
    retry_at: null,
  };
  const tagError = errors.fields.tag ?? errors.fields.tag_emoji;

  return (
    <form
      ref={formRef}
      onSubmit={onSubmit}
      noValidate
      className="settings-form server-directory-form"
    >
      {settings.delisted ? (
        <div className="server-directory-delisted">
          <p>{t("directory.delisted")}</p>
          {settings.delisting ? (
            <MeasureDetails
              measure={settings.delisting}
              review={server.role === "owner"}
            />
          ) : null}
        </div>
      ) : null}
      {server.adult ? <p className="ui-hint">{t("directory.adult")}</p> : null}
      <Switch
        label={t("directory.listed")}
        checked={form.listed}
        disabled={server.adult}
        onChange={(event) => edit("listed", event.target.checked)}
      />
      <ServerDescriptionField
        value={form.description}
        hint={t("directory.descriptionHint")}
        error={errors.fields.description}
        onChange={(value) => edit("description", value)}
      />
      <FormField
        id={languageId}
        label={t("directory.language")}
        error={errors.fields.language}
      >
        <Select
          id={languageId}
          value={form.language}
          onChange={(event) => edit("language", event.target.value)}
          invalid={Boolean(errors.fields.language)}
          aria-describedby={fieldDescription(languageId, {
            error: errors.fields.language,
          })}
        >
          <option value="" disabled>
            {t("directory.languagePick")}
          </option>
          {languages.map((language) => (
            <option
              key={language.code}
              value={language.code}
              lang={language.code}
            >
              {language.name}
            </option>
          ))}
        </Select>
      </FormField>
      <FormField
        id={topicId}
        label={t("directory.topic")}
        error={errors.fields.topic}
      >
        <Select
          id={topicId}
          value={form.topic}
          onChange={(event) => edit("topic", event.target.value)}
          invalid={Boolean(errors.fields.topic)}
          aria-describedby={fieldDescription(topicId, {
            error: errors.fields.topic,
          })}
        >
          <option value="" disabled>
            {t("directory.topicPick")}
          </option>
          {TOPICS.map((topic) => (
            <option key={topic} value={topic}>
              {topicName(topic)}
            </option>
          ))}
        </Select>
      </FormField>
      <fieldset className="server-directory-modes">
        <legend className="ui-label">{t("directory.joinMode")}</legend>
        {approval ? (
          <p className="ui-hint">{t("directory.joinApproval")}</p>
        ) : (
          <>
            <RadioCard
              name={`${ids}-join-mode`}
              value="open"
              checked={form.join_mode === "open"}
              onChange={() => edit("join_mode", "open")}
              label={t("directory.joinOpen")}
              description={t("directory.joinOpenHint")}
            />
            <RadioCard
              name={`${ids}-join-mode`}
              value="request"
              checked={form.join_mode === "request"}
              onChange={() => edit("join_mode", "request")}
              label={t("directory.joinRequest")}
              description={t("directory.joinRequestHint")}
            />
          </>
        )}
      </fieldset>
      {offersPrompt ? (
        <JoinQuestionFields
          prompt={form.request_prompt}
          required={form.message_required}
          error={errors.fields.request_prompt}
          onPrompt={(prompt) => edit("request_prompt", prompt)}
          onRequired={(required) => edit("message_required", required)}
        />
      ) : null}
      {offersTag ? (
        <FormField
          id={tagId}
          label={t("directory.tag")}
          hint={t("directory.tagHint")}
          error={tagError}
        >
          <div className="server-directory-tag">
            <StandardEmojiButton
              title={t("directory.tagEmoji")}
              value={form.tag_emoji}
              onChange={(emoji) => {
                edit("tag_emoji", emoji);
                clearField("tag");
              }}
            />
            <Input
              id={tagId}
              value={form.tag}
              autoComplete="off"
              onChange={(event) => edit("tag", event.target.value)}
              invalid={Boolean(tagError)}
              aria-describedby={fieldDescription(tagId, {
                error: tagError,
                hint: t("directory.tagHint"),
              })}
            />
          </div>
        </FormField>
      ) : null}
      <div className="server-directory-preview">
        <h3 className="ui-label">{t("directory.preview")}</h3>
        {/* What others see in Entdecken; its buttons do nothing here. */}
        <ul className="discover-list" inert>
          <DiscoverRow
            listing={preview}
            languages={languages}
            onRequest={() => undefined}
          />
        </ul>
      </div>
      <FormError message={errors.form} reference={errors.reference} />
      <FormActions
        dirty={dirty}
        pending={save.isPending}
        status={status.status}
        onReset={() => {
          setDraft({});
          clear();
        }}
      />
    </form>
  );
}
