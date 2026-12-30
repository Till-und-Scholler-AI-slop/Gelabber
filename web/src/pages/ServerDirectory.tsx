// Server settings › Verzeichnis (discovery, v0.10): whether others find the
// server, and as what. Choices apply at once; a server that is to be listed
// says first what is still missing.

import { useId, useState, type FormEvent } from "react";

import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { MeasureDetails } from "../components/MeasureDetails.tsx";
import { SaveBar } from "../components/SaveBar.tsx";
import {
  SettingRow,
  StripRow,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Select } from "../components/ui/Select.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import {
  useListingSettings,
  useSaveListingSettings,
} from "../discover/queries.ts";
import {
  validateDescription,
  validateLanguage,
  validatePrompt,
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
import { descriptionMessage } from "./descriptionMessage.ts";
import { DiscoverRow } from "./DiscoverPage.tsx";
import { JoinQuestionFields } from "./JoinQuestionFields.tsx";
import { promptMessage } from "./promptMessage.ts";
import { useUnsavedForm } from "./unsavedForms.ts";
import "./serverDirectory.css";

/** The owner's alone. */
export function ListingSettingsPanel({
  server,
  languages,
  onEditDescription,
}: {
  server: ServerDetail;
  languages: readonly DirectoryLanguage[];
  /** To the page that has the server's description. */
  onEditDescription: () => void;
}) {
  const t = useT(serverSettings);
  const { data, error, isFetching, refetch } = useListingSettings(server.id);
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
  return (
    <ListingForm
      server={server}
      settings={data}
      languages={languages}
      onEditDescription={onEditDescription}
    />
  );
}

/** What applies as soon as it is chosen. */
type Choices = {
  listed: boolean;
  language: string;
  topic: string;
  join_mode: JoinMode;
  message_required: boolean;
};

function ListingForm({
  server,
  settings,
  languages,
  onEditDescription,
}: {
  server: ServerDetail;
  settings: ListingSettings;
  languages: readonly DirectoryLanguage[];
  onEditDescription: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const ids = useId();
  const { errors, clear, clearField, setFields, fromError } = useFormErrors();
  const choice = useSaveListingSettings(server.id);
  const question = useSaveListingSettings(server.id);
  const status = useInlineStatus();
  const saved: Choices = {
    // An 18+ server is never listed (GEL-264), whatever was read before.
    listed: settings.listed && !server.adult,
    language: settings.language ?? "",
    topic: settings.topic ?? "",
    join_mode: settings.join_mode,
    // Edited with "Beitritt nur mit Freigabe" too (GEL-153).
    message_required: server.join_message_required,
  };
  // Chosen, but not sent yet: something is missing, or it is on its way.
  const [draft, setDraft] = useState<Partial<Choices>>({});
  // Marked 18+ meanwhile: the wish to be listed is gone for good.
  if (server.adult && draft.listed) setDraft({ ...draft, listed: false });
  const form: Choices = { ...saved, ...draft };
  if (server.adult) form.listed = false;
  const savedPrompt = server.join_request_prompt ?? "";
  const [typed, setTyped] = useState<string | null>(null);
  const prompt = typed ?? savedPrompt;
  // Every way in takes a request (GEL-153): the listing's own choice waits,
  // and what a request is asked is edited with that setting.
  const approval = server.join_approval;
  // What a request has to say (GEL-150): only where there are requests.
  const offersPrompt = !approval && form.join_mode === "request";
  const dirty = offersPrompt && prompt.trim() !== savedPrompt;
  useUnsavedForm(dirty);

  /** What keeps `next` from being saved, by field. */
  const missing = (next: Choices) => {
    const fields: Record<string, string> = {};
    const description = validateDescription(server.description, next.listed);
    if (description) fields.description = descriptionMessage(description);
    if (validateLanguage(next.language, languages))
      fields.language = t("directory.languageRequired");
    if (validateTopic(next.topic, next.listed))
      fields.topic = t("directory.topicRequired");
    return fields;
  };
  const inputOf = ({ message_required, ...choices }: Choices) => ({
    ...choices,
    description: server.description,
    ...(!approval && choices.join_mode === "request"
      ? { message_required }
      : {}),
  });
  const choose = (change: Partial<Choices>) => {
    const next = { ...form, ...change };
    const now = { ...draft, ...change };
    setDraft(now);
    status.clear();
    const fields = missing(next);
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    clear();
    choice.mutate(inputOf(next), {
      onSuccess: () => setDraft((current) => (current === now ? {} : current)),
      onError: (error) => {
        setDraft((current) => (current === now ? {} : current));
        fromError(error);
      },
    });
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!dirty || question.isPending || choice.isPending) return;
    const code = validatePrompt(prompt);
    if (code) {
      setFields({ request_prompt: promptMessage(code) });
      return;
    }
    status.clear();
    question.mutate(
      { ...inputOf(saved), request_prompt: prompt.trim() },
      {
        onSuccess: () => {
          setTyped((current) => (current === typed ? null : current));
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
    description: server.description,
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
  const busy = choice.isPending;
  const pick = (
    field: "language" | "topic",
    options: readonly { value: string; label: string; lang?: string }[],
  ) => {
    const id = `${ids}-${field}`;
    const error = errors.fields[field];
    return (
      <SettingRow
        setting={field}
        label={t(`directory.${field}`)}
        htmlFor={id}
        status={error ? { tone: "error", message: error } : undefined}
      >
        <Select
          id={id}
          value={form[field]}
          disabled={busy}
          invalid={Boolean(error)}
          aria-describedby={error ? `${id}-status` : undefined}
          onChange={(event) => choose({ [field]: event.target.value })}
        >
          <option value="" disabled>
            {t(`directory.${field}Pick`)}
          </option>
          {options.map(({ value, label, lang }) => (
            <option key={value} value={value} lang={lang}>
              {label}
            </option>
          ))}
        </Select>
      </SettingRow>
    );
  };

  return (
    <form
      onSubmit={onSubmit}
      noValidate
      className="server-form"
      aria-label={t("page.verzeichnis")}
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
      <SwitchRow
        setting="listed"
        label={t("directory.listed")}
        hint={server.adult ? t("directory.adult") : undefined}
        checked={form.listed}
        disabled={server.adult || busy}
        onChange={(listed) => choose({ listed })}
      />
      {form.listed ? (
        <>
          <div className="server-directory-preview">
            {/* What others see in Entdecken; its buttons do nothing here. */}
            <ul
              className="discover-list"
              inert
              aria-label={t("directory.preview")}
            >
              <DiscoverRow
                listing={preview}
                languages={languages}
                onRequest={() => undefined}
              />
            </ul>
            <Button size="sm" onClick={onEditDescription}>
              {t("directory.editDescription")}
            </Button>
            {errors.fields.description ? (
              <p role="alert" className="ui-field-error">
                {errors.fields.description}
              </p>
            ) : null}
          </div>
          {pick(
            "language",
            languages.map(({ code, name }) => ({
              value: code,
              label: name,
              lang: code,
            })),
          )}
          {pick(
            "topic",
            TOPICS.map((topic) => ({ value: topic, label: topicName(topic) })),
          )}
          {approval ? (
            <SettingRow
              setting="join-mode"
              label={t("directory.joinMode")}
              hint={t("directory.joinApproval")}
            />
          ) : (
            <StripRow<JoinMode>
              setting="join-mode"
              label={t("directory.joinMode")}
              options={[
                { value: "open", label: t("directory.joinOpen") },
                { value: "request", label: t("directory.joinRequest") },
              ]}
              value={form.join_mode}
              onChange={(join_mode) => choose({ join_mode })}
            />
          )}
          {offersPrompt ? (
            <JoinQuestionFields
              prompt={prompt}
              required={form.message_required}
              error={errors.fields.request_prompt}
              onPrompt={(value) => {
                setTyped(value);
                clearField("request_prompt");
              }}
              onRequired={(message_required) => choose({ message_required })}
            />
          ) : null}
        </>
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
      <SaveBar
        dirty={dirty}
        pending={question.isPending}
        disabled={busy}
        status={status.status}
        onDiscard={() => {
          setTyped(null);
          clearField("request_prompt");
        }}
      />
    </form>
  );
}
