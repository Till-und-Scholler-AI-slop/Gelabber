// "Hinweis" (GEL-308): the notice everyone signed in sees under the top
// bar, as it is now, and a form that publishes a new one in its place.

import { useId, useRef, useState, type FormEvent } from "react";

import { ApiError } from "../../api/client.ts";
import { useFormErrors } from "../../auth/useFormErrors.ts";
import { Field } from "../../components/Field.tsx";
import { FormError } from "../../components/FormError.tsx";
import { LoadError } from "../../components/LoadError.tsx";
import { notify } from "../../components/toasts.ts";
import { Badge } from "../../components/ui/Badge.tsx";
import { Button } from "../../components/ui/Button.tsx";
import { ChipGroup } from "../../components/ui/ChipGroup.tsx";
import { fieldDescription } from "../../components/ui/fieldDescription.ts";
import { FormField } from "../../components/ui/FormField.tsx";
import { SkeletonRows } from "../../components/ui/Skeleton.tsx";
import { Textarea } from "../../components/ui/Textarea.tsx";
import { useT } from "../../i18n/catalog.ts";
import { operator } from "../../i18n/catalogs/operator.ts";
import { formatDate } from "../../i18n/format.ts";
import { NOTICE_KINDS, noticeTitle, type Notice } from "../../notice/notice.ts";
import { useNotice, useNoticeRefresh } from "../../notice/queries.ts";
import { OperatorPageFrame } from "../OperatorPageFrame.tsx";
import * as remote from "../api.ts";
import { formatWhen } from "../format.ts";
import {
  NOTICE_TEXT_MAX,
  checkNoticeForm,
  noticeFieldMessages,
  noticeForm,
  noticeInput,
  removeNotice,
  type NoticeForm,
} from "../noticeActions.ts";

export function NoticePage() {
  const t = useT(operator);
  const query = useNotice();
  const refresh = useNoticeRefresh();
  const notice = query.data;
  return (
    <OperatorPageFrame page="notice">
      {notice === undefined ? (
        query.isError ? (
          <LoadError
            message={t("notice.loadFailed")}
            pending={query.isFetching}
            onRetry={() => void query.refetch()}
          />
        ) : (
          <SkeletonRows count={2} />
        )
      ) : (
        <>
          <CurrentNotice notice={notice} refresh={refresh} />
          {/* A new notice fills the form anew. */}
          <NoticeEditor
            key={notice?.id ?? ""}
            notice={notice}
            refresh={refresh}
          />
        </>
      )}
    </OperatorPageFrame>
  );
}

/** The active notice as both languages read it, with "Entfernen". */
export function CurrentNotice({
  notice,
  refresh,
}: {
  notice: Notice | null;
  refresh: () => void;
}) {
  const t = useT(operator);
  const [pending, setPending] = useState(false);
  return (
    <section className="operator-form" aria-labelledby="operator-notice-now">
      <h2 id="operator-notice-now">{t("notice.current")}</h2>
      {notice === null ? (
        <p className="operator-empty">{t("notice.none")}</p>
      ) : (
        <div className="operator-notice-current">
          <p>
            <Badge tone={notice.kind === "outage" ? "warning" : "accent"}>
              {t(`notice.form.kind.${notice.kind}`)}
            </Badge>{" "}
            <strong>{noticeTitle(notice)}</strong>
          </p>
          <dl>
            <dt>{t("notice.textDe")}</dt>
            <dd lang="de">{notice.text_de}</dd>
            <dt>{t("notice.textEn")}</dt>
            <dd lang="en">{notice.text_en}</dd>
          </dl>
          <p className="operator-muted">
            <time
              dateTime={notice.published_at}
              title={formatDate(notice.published_at, {
                dateStyle: "medium",
                timeStyle: "short",
              })}
            >
              {t("notice.published", {
                when: formatWhen(notice.published_at),
              })}
            </time>
          </p>
          <div className="operator-form-actions">
            <Button
              variant="danger-outline"
              pending={pending}
              pendingLabel={t("notice.remove")}
              onClick={() => {
                setPending(true);
                void removeNotice(refresh).finally(() => setPending(false));
              }}
            >
              {t("notice.remove")}
            </Button>
          </div>
        </div>
      )}
    </section>
  );
}

/** The form; it starts from the active notice, to change it. */
export function NoticeEditor({
  notice,
  refresh,
}: {
  notice: Notice | null;
  refresh: () => void;
}) {
  const t = useT(operator);
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const [values, setValues] = useState<NoticeForm>(() => noticeForm(notice));
  const [pending, setPending] = useState(false);
  const { errors, clearField, setFields, fromError } = useFormErrors(form);

  const change = (field: keyof NoticeForm, value: string) => {
    setValues((current) => ({ ...current, [field]: value }));
    clearField(field);
  };

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (pending) return;
    const local = checkNoticeForm(values, Date.now());
    if (Object.keys(local).length > 0) {
      setFields(noticeFieldMessages(local));
      return;
    }
    setPending(true);
    try {
      await remote.publishNotice(noticeInput(values));
      notify(t("toasts.noticePublished"));
    } catch (error) {
      const fields =
        error instanceof ApiError && error.code === "validation_failed"
          ? noticeFieldMessages(error.fields)
          : {};
      if (Object.keys(fields).length > 0) setFields(fields);
      else fromError(error);
    } finally {
      setPending(false);
      refresh();
    }
  };

  const text = (field: "text_de" | "text_en", label: string, lang: string) => {
    const fieldId = `${id}-${field}`;
    const hint = t("notice.form.textHint", { max: NOTICE_TEXT_MAX });
    const error = errors.fields[field];
    return (
      <FormField id={fieldId} label={label} hint={hint} error={error}>
        <Textarea
          id={fieldId}
          lang={lang}
          rows={3}
          maxLength={NOTICE_TEXT_MAX}
          value={values[field]}
          onChange={(event) => change(field, event.target.value)}
          invalid={Boolean(error)}
          aria-describedby={fieldDescription(fieldId, { error, hint })}
        />
      </FormField>
    );
  };

  return (
    <section className="operator-form" aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>{t("notice.form.title")}</h2>
      <p className="ui-hint">{t("notice.form.hint")}</p>
      <form ref={form} onSubmit={onSubmit} noValidate>
        <div className="operator-form-row">
          {/* The chips carry the same name for screen readers. */}
          <span className="ui-label" aria-hidden="true">
            {t("notice.form.kindLabel")}
          </span>
          <ChipGroup
            label={t("notice.form.kindLabel")}
            options={NOTICE_KINDS.map((value) => ({
              value,
              label: t(`notice.form.kind.${value}`),
            }))}
            value={values.kind}
            onChange={(kind) => change("kind", kind)}
          />
        </div>
        {errors.fields.kind ? (
          <p className="ui-field-error">{errors.fields.kind}</p>
        ) : null}
        {text("text_de", t("notice.form.textDe"), "de")}
        {text("text_en", t("notice.form.textEn"), "en")}
        <div className="operator-form-fields">
          <Field
            id={`${id}-starts`}
            label={t("notice.form.startsAt")}
            type="datetime-local"
            value={values.starts_at}
            onChange={(event) => change("starts_at", event.target.value)}
            error={errors.fields.starts_at}
          />
          <Field
            id={`${id}-ends`}
            label={t("notice.form.endsAt")}
            hint={t("notice.form.endsHint")}
            type="datetime-local"
            value={values.ends_at}
            onChange={(event) => change("ends_at", event.target.value)}
            error={errors.fields.ends_at}
          />
        </div>
        <FormError message={errors.form} reference={errors.reference} />
        <div className="operator-form-actions">
          <Button
            type="submit"
            variant="primary"
            pending={pending}
            pendingLabel={t("notice.form.publishing")}
          >
            {t("notice.form.publish")}
          </Button>
        </div>
      </form>
    </section>
  );
}
