// "Melden" (GEL-131): a server, a message or a person, with a reason and
// what happened (needed for "Sonstiges"). A message in a server asks who
// should see it: the server's moderators (GEL-136) or the operator.

import { useMutation } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { confirmBlock, useBlock, useBlockedIds } from "../blocks/queries.ts";
import { FormError } from "../components/FormError.tsx";
import { Modal } from "../components/Modal.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { notify } from "../components/toasts.ts";
import { Button, GhostButton } from "../components/ui/Button.tsx";
import { ChoiceRow, Choices } from "../components/ui/ChoiceRow.tsx";
import { Textarea } from "../components/ui/Textarea.tsx";
import { useT, type TFunction } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { reports } from "../i18n/catalogs/reports.ts";
import { fileReport } from "./api.ts";
import { closeReport, useReportTarget } from "./reportTarget.ts";
import {
  REPORT_DETAILS_MAX,
  REPORT_REASONS,
  validateReportDetails,
} from "./rules.ts";
import type {
  ReportedPerson,
  ReportInput,
  ReportReason,
  ReportTarget,
  ReportTo,
} from "./types.ts";
import "./reports.css";

/** The dialog's title, and whom or what it is about beside it. */
function heading(target: ReportTarget, t: TFunction<typeof reports.de>) {
  return {
    title: t(`title.${target.kind}`),
    about: target.kind === "message" ? target.author.name : target.name,
  };
}

/** Whom the offer to block is about once it is sent; a server has none. */
function reported(target: ReportTarget): ReportedPerson | null {
  if (target.kind === "message") return target.author;
  return target.kind === "account"
    ? { id: target.id, name: target.name }
    : null;
}

/** The app's one report dialog, opened by `openReport`. */
export function ReportHost() {
  const target = useReportTarget((state) => state.target);
  // Not carried over to the next account signed in.
  useEffect(() => closeReport, []);
  return <ReportDialog target={target} onClose={closeReport} />;
}

export function ReportDialog({
  target,
  onClose,
}: {
  /** What is reported; `null` closes the dialog. */
  target: ReportTarget | null;
  onClose: () => void;
}) {
  // Anew for each one: nothing is carried over from the last.
  return (
    <ReportQuestion
      key={target ? `${target.kind}:${target.id}` : "none"}
      target={target}
      onClose={onClose}
    />
  );
}

function ReportQuestion({
  target,
  onClose,
}: {
  target: ReportTarget | null;
  onClose: () => void;
}) {
  const t = useT(reports);
  const tc = useT(common);
  const formId = useId();
  const [thanked, setThanked] = useState<ReportedPerson | null>(null);
  const [foot, setFoot] = useState({
    pending: false,
    cooldown: 0,
    ready: false,
  });
  const words = target ? heading(target, t) : { title: "", about: "" };
  return (
    <Modal
      open={target !== null}
      onClose={onClose}
      title={words.title}
      about={words.about}
      footer={
        thanked ? (
          <ThanksActions person={thanked} onClose={onClose} />
        ) : (
          <>
            <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
            <SubmitButton
              form={formId}
              pending={foot.pending}
              pendingLabel={t("sending")}
              cooldown={foot.cooldown}
              // Not `disabled`: Enter still says what is missing.
              aria-disabled={!foot.ready || undefined}
            >
              {t("submit")}
            </SubmitButton>
          </>
        )
      }
    >
      {thanked ? (
        <p role="status">{t("done")}</p>
      ) : target ? (
        <ReportForm
          id={formId}
          target={target}
          onFoot={setFoot}
          onSent={(to) => {
            const person = to === "operator" ? reported(target) : null;
            if (person) {
              setThanked(person);
              return;
            }
            onClose();
            notify(t(to === "moderators" ? "sent.flag" : "sent"));
          }}
        />
      ) : null}
    </Modal>
  );
}

const TO_LABEL = {
  moderators: "to.moderators",
  operator: "to.operator",
} as const satisfies Record<ReportTo, keyof typeof reports.de>;

function ReportForm({
  id,
  target,
  onFoot,
  onSent,
}: {
  id: string;
  target: ReportTarget;
  /** What the button in the dialog's foot shows. */
  onFoot: (foot: {
    pending: boolean;
    cooldown: number;
    ready: boolean;
  }) => void;
  onSent: (to: ReportTo) => void;
}) {
  const t = useT(reports);
  const form = useRef<HTMLFormElement>(null);
  const reasonName = useId();
  const toName = useId();
  const reasonErrorId = useId();
  const detailsId = useId();
  // No reason is chosen for the reporter.
  const [reason, setReason] = useState<ReportReason | null>(null);
  const [details, setDetails] = useState("");
  const asked = target.kind === "message" ? target.to : [];
  const [to, setTo] = useState<ReportTo>(asked[0] ?? "operator");
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const report = useMutation({
    mutationFn: (input: ReportInput) => fileReport(target, input, to),
  });
  const { isPending } = report;
  const ready =
    reason !== null && validateReportDetails(details, reason) !== "required";
  useEffect(() => {
    onFoot({ pending: isPending, cooldown, ready });
  }, [onFoot, isPending, cooldown, ready]);
  const detailsError = errors.fields.details;

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!reason) {
      setFields({ reason: t("reasonRequired") });
      return;
    }
    const code = validateReportDetails(details, reason);
    if (code) {
      setFields({
        details:
          code === "required"
            ? t("detailsRequired")
            : fieldMessage("details", code),
      });
      return;
    }
    const text = details.trim();
    report.mutate(text ? { reason, details: text } : { reason }, {
      onSuccess: () => onSent(to),
      onError: fromError,
    });
  };

  return (
    <form
      id={id}
      ref={form}
      onSubmit={onSubmit}
      noValidate
      className="report-form"
    >
      {target.kind === "message" && target.excerpt ? (
        <blockquote className="report-form__quote">{target.excerpt}</blockquote>
      ) : null}
      {asked.length > 1 ? (
        <Choices legend={t("who")}>
          {asked.map((value) => (
            <ChoiceRow
              key={value}
              name={toName}
              value={value}
              checked={to === value}
              onChange={() => setTo(value)}
              label={t(TO_LABEL[value])}
            />
          ))}
        </Choices>
      ) : null}
      <Choices legend={t("reason")} legendHidden={asked.length < 2}>
        {REPORT_REASONS.map((value) => (
          <ChoiceRow
            key={value}
            name={reasonName}
            value={value}
            checked={reason === value}
            aria-describedby={errors.fields.reason ? reasonErrorId : undefined}
            onChange={() => {
              setReason(value);
              clearField("details");
              clearField("reason");
            }}
            label={t(`reasons.${value}`)}
          />
        ))}
      </Choices>
      {errors.fields.reason ? (
        <p id={reasonErrorId} className="ui-field-error">
          {errors.fields.reason}
        </p>
      ) : null}
      <Textarea
        id={detailsId}
        rows={3}
        maxLength={REPORT_DETAILS_MAX}
        value={details}
        placeholder={t(reason === "other" ? "detailsNeeded" : "details")}
        aria-label={t("details")}
        onChange={(event) => {
          setDetails(event.target.value);
          clearField("details");
        }}
        invalid={Boolean(detailsError)}
        aria-required={reason === "other" || undefined}
        aria-describedby={detailsError ? `${detailsId}-error` : undefined}
      />
      {detailsError ? (
        <p id={`${detailsId}-error`} className="ui-field-error">
          {detailsError}
        </p>
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
    </form>
  );
}

/** "{name} blockieren" unless the person is blocked already. */
function ThanksActions({
  person,
  onClose,
}: {
  person: ReportedPerson;
  onClose: () => void;
}) {
  const t = useT(reports);
  const tc = useT(common);
  const blocked = useBlockedIds().has(person.id);
  const block = useBlock();
  return (
    <>
      {blocked ? null : (
        <Button
          disabled={block.isPending}
          onClick={() => {
            void confirmBlock(person.name).then((ok) => {
              if (ok) block.mutate(person, { onSuccess: onClose });
            });
          }}
        >
          {t("done.block", { name: person.name })}
        </Button>
      )}
      <GhostButton autoFocus onClick={onClose}>
        {tc("close")}
      </GhostButton>
    </>
  );
}
