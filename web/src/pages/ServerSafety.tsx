// Server settings › Schutz: the pause of joins (GEL-157), who only reads for
// a while, the spam limits (GEL-154) and the 18+ mark (GEL-264). Choices
// apply at once, what is typed waits for the save bar.

import { useId, useRef, useState, type FormEvent } from "react";

import { fieldMessages } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { SaveBar } from "../components/SaveBar.tsx";
import {
  SelectRow,
  SettingRow,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Input } from "../components/ui/Input.tsx";
import { Textarea } from "../components/ui/Textarea.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { activeJoinsPause, PauseJoinsDialog } from "../servers/JoinsPause.tsx";
import {
  useResumeJoins,
  useSaveServerSafety,
  useServerSafety,
  useUpdateServer,
} from "../servers/queries.ts";
import { safetyFormOf, safetyInput } from "../servers/rules.ts";
import { useRenderAt } from "../servers/timeout.ts";
import type { ServerDetail, ServerSafetyInput } from "../servers/types.ts";
import { useUnsavedForm } from "./unsavedForms.ts";

export function ServerSafety({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const update = useUpdateServer(server.id);
  const { data, error, isFetching, refetch } = useServerSafety(server.id, true);
  return (
    <>
      <PauseRow server={server} />
      <SwitchRow
        setting="adult"
        label={t("adult.label")}
        hint={t("adult.hint")}
        checked={server.adult}
        onChange={(adult) => update.mutate({ adult })}
      />
      {data ? (
        <SafetyForm server={server} saved={data} />
      ) : error ? (
        <LoadError
          message={t("safety.loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      ) : (
        <p className="settings-hint">{t("safety.loading")}</p>
      )}
    </>
  );
}

/** Until when a pause holds stands in the strip over the page. */
function PauseRow({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const ts = useT(servers);
  const [asking, setAsking] = useState(false);
  const resume = useResumeJoins(server.id);
  const pause = activeJoinsPause(server.joins_pause);
  useRenderAt(pause?.until ?? null);
  return (
    <SettingRow setting="pause" label={ts("pause.title")}>
      {pause ? (
        <Button
          size="sm"
          pending={resume.isPending}
          onClick={() => resume.mutate()}
        >
          {ts("pause.resume")}
        </Button>
      ) : (
        <Button size="sm" onClick={() => setAsking(true)}>
          {t("safety.pause")}
        </Button>
      )}
      <PauseJoinsDialog
        serverId={server.id}
        open={asking}
        onClose={() => setAsking(false)}
      />
    </SettingRow>
  );
}

/** The settings that are off or one of a few lengths. */
const LENGTHS = {
  wait_minutes: {
    label: "safety.waitMinutes",
    hint: "safety.waitMinutesHint",
    options: [
      [5, "safety.wait5"],
      [10, "safety.wait10"],
      [60, "safety.wait60"],
      [1440, "safety.wait1440"],
    ],
  },
  min_account_age_days: {
    label: "safety.accountAge",
    hint: "safety.accountAgeHint",
    options: [
      [1, "safety.age1"],
      [7, "safety.age7"],
    ],
  },
} as const;

type Texts = { mention_limit: string; blocked_name_words: string };

function SafetyForm({
  server,
  saved,
}: {
  server: ServerDetail;
  saved: ServerSafetyInput;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const ids = useId();
  const formRef = useRef<HTMLFormElement>(null);
  // What was typed; a field left alone follows what the server holds.
  const [draft, setDraft] = useState<Partial<Texts>>({});
  const form = { ...safetyFormOf(saved), ...draft };
  const { errors, clear, clearField, setFields, fromError } =
    useFormErrors(formRef);
  const save = useSaveServerSafety(server.id);
  const choose = useSaveServerSafety(server.id);
  const status = useInlineStatus();
  const parsed = safetyInput(form);
  const dirty =
    parsed.errors !== undefined ||
    parsed.input.mention_limit !== saved.mention_limit ||
    parsed.input.blocked_name_words.join("\n") !==
      saved.blocked_name_words.join("\n");
  useUnsavedForm(dirty);
  const edit = (field: keyof Texts, value: string) => {
    setDraft((current) => ({ ...current, [field]: value }));
    status.clear();
    clearField(field);
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (parsed.errors) {
      setFields(fieldMessages(parsed.errors));
      return;
    }
    if (!dirty || save.isPending || choose.isPending) return;
    status.clear();
    save.mutate(parsed.input, {
      // The words as stored: trimmed, lower-case, each once.
      onSuccess: () => {
        setDraft((current) => (current === draft ? {} : current));
        status.show({ tone: "success", message: tc("saved") });
      },
      onError: fromError,
    });
  };

  const lengthRow = (field: "wait_minutes" | "min_account_age_days") => {
    const { label, hint, options } = LENGTHS[field];
    // While it saves, what was chosen; a failure falls back to the server's.
    const shown = choose.isPending
      ? (choose.variables ?? saved)[field]
      : saved[field];
    return (
      <SelectRow
        setting={field}
        label={t(label)}
        hint={t(hint)}
        disabled={choose.isPending || save.isPending}
        options={[
          { value: "", label: t("safety.off") },
          ...options.map(([value, name]) => ({
            value: String(value),
            label: t(name),
          })),
        ]}
        value={shown === null ? "" : String(shown)}
        onChange={(picked) =>
          // With the saved texts: what is typed waits for its bar.
          choose.mutate(
            {
              mention_limit: saved.mention_limit,
              blocked_name_words: saved.blocked_name_words,
              wait_minutes: saved.wait_minutes,
              min_account_age_days: saved.min_account_age_days,
              [field]: picked === "" ? null : Number(picked),
            },
            { onError: fromError },
          )
        }
      />
    );
  };
  const limitId = `${ids}-mentions`;
  const wordsId = `${ids}-words`;
  const limitError = errors.fields.mention_limit;
  const wordsError = errors.fields.blocked_name_words;

  return (
    <form
      ref={formRef}
      onSubmit={onSubmit}
      noValidate
      className="server-form"
      aria-label={t("page.schutz")}
    >
      {lengthRow("wait_minutes")}
      {lengthRow("min_account_age_days")}
      <SettingRow
        setting="mentions"
        label={t("safety.mentionLimit")}
        hint={t("safety.mentionLimitHint")}
        htmlFor={limitId}
        status={limitError ? { tone: "error", message: limitError } : undefined}
      >
        <Input
          id={limitId}
          type="text"
          inputMode="numeric"
          autoComplete="off"
          value={form.mention_limit}
          invalid={Boolean(limitError)}
          aria-describedby={`${limitId}-hint ${limitId}-status`}
          onChange={(event) => edit("mention_limit", event.target.value)}
        />
      </SettingRow>
      <SettingRow
        setting="words"
        label={t("safety.blockedWords")}
        hint={t("safety.blockedWordsHint")}
        htmlFor={wordsId}
        status={wordsError ? { tone: "error", message: wordsError } : undefined}
        wide
      >
        <Textarea
          id={wordsId}
          rows={4}
          value={form.blocked_name_words}
          onChange={(event) => edit("blocked_name_words", event.target.value)}
          invalid={Boolean(wordsError)}
          aria-describedby={`${wordsId}-hint ${wordsId}-status`}
          spellCheck={false}
          autoCapitalize="none"
          className="w-full resize-y"
        />
      </SettingRow>
      <FormError message={errors.form} reference={errors.reference} />
      <SaveBar
        dirty={dirty}
        pending={save.isPending}
        disabled={choose.isPending}
        status={status.status}
        onDiscard={() => {
          setDraft({});
          clear();
        }}
      />
    </form>
  );
}
