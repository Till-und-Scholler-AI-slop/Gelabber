// "Melden" (GEL-131): a server, a message or a person, with a reason and
// details (needed for "Sonstiges"); "An Moderation melden" (GEL-136) flags
// a message to the server's moderators with the same form. What differs
// by kind is `wording`.

import { useMutation } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { confirmBlock, useBlock, useBlockedIds } from "../blocks/queries.ts";
import { FormError } from "../components/FormError.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { RadioCard } from "../components/ui/RadioCard.tsx";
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
} from "./types.ts";
import "./reports.css";

type Wording = {
  title: string;
  lead: string;
  /** The flagged message, shown above the reasons. */
  quote?: { author: string; text: string };
  /** Once sent: a toast, or thanks with the offer to block the person. */
  end: { toast: string } | { block: ReportedPerson };
};

/** What the dialog says for each kind, and how it ends. */
function wording(
  target: ReportTarget,
  t: TFunction<typeof reports.de>,
): Wording {
  switch (target.kind) {
    case "server":
      return {
        title: t("title.server"),
        lead: t("lead.server", { name: target.name }),
        end: { toast: t("sent") },
      };
    case "message":
      return {
        title: t("title.message"),
        lead: t("lead.message", { name: target.author.name }),
        end: { block: target.author },
      };
    case "account":
      return {
        title: t("title.account", { name: target.name }),
        lead: t("lead.account", { name: target.name }),
        end: { block: { id: target.id, name: target.name } },
      };
    case "flag":
      return {
        title: t("title.flag"),
        lead: t("lead.flag"),
        quote: { author: target.author.name, text: target.excerpt },
        end: { toast: t("sent.flag") },
      };
  }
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
  const t = useT(reports);
  const words = target ? wording(target, t) : null;
  return (
    <Modal open={target !== null} onClose={onClose} title={words?.title ?? ""}>
      {target && words ? (
        <ReportBody
          key={`${target.kind}:${target.id}`}
          target={target}
          words={words}
          onClose={onClose}
        />
      ) : null}
    </Modal>
  );
}

function ReportBody({
  target,
  words,
  onClose,
}: {
  target: ReportTarget;
  words: Wording;
  onClose: () => void;
}) {
  const [sent, setSent] = useState(false);
  const { end } = words;
  if (sent && "block" in end)
    return <ReportSent person={end.block} onClose={onClose} />;
  return (
    <ReportForm
      target={target}
      words={words}
      onSent={() => {
        if ("block" in end) {
          setSent(true);
          return;
        }
        onClose();
        notify(end.toast);
      }}
      onClose={onClose}
    />
  );
}

function ReportForm({
  target,
  words,
  onSent,
  onClose,
}: {
  target: ReportTarget;
  words: Wording;
  onSent: () => void;
  onClose: () => void;
}) {
  const t = useT(reports);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const reasonName = useId();
  const reasonErrorId = useId();
  const detailsId = useId();
  // No reason is chosen for the reporter.
  const [reason, setReason] = useState<ReportReason | null>(null);
  const [details, setDetails] = useState("");
  const { errors, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const report = useMutation({
    mutationFn: (input: ReportInput) => fileReport(target, input),
  });
  const detailsError = errors.fields.details;
  const detailsHint = t("detailsHint");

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
      onSuccess: onSent,
      onError: fromError,
    });
  };

  return (
    <form
      ref={form}
      onSubmit={onSubmit}
      noValidate
      className="flex flex-col gap-5"
    >
      <p className="discover-request-lead">{words.lead}</p>
      {words.quote ? (
        <figure className="report-quote">
          <figcaption>{words.quote.author}</figcaption>
          {words.quote.text ? (
            <blockquote>{words.quote.text}</blockquote>
          ) : null}
        </figure>
      ) : null}
      <fieldset
        className="flex flex-col gap-2"
        aria-describedby={errors.fields.reason ? reasonErrorId : undefined}
      >
        <legend className="ui-label mb-2">{t("reason")}</legend>
        {REPORT_REASONS.map((value) => (
          <RadioCard
            key={value}
            name={reasonName}
            value={value}
            checked={reason === value}
            onChange={() => {
              setReason(value);
              clearField("details");
              clearField("reason");
            }}
            label={t(`reasons.${value}`)}
          />
        ))}
        {errors.fields.reason ? (
          <p id={reasonErrorId} className="ui-field-error">
            {errors.fields.reason}
          </p>
        ) : null}
      </fieldset>
      <FormField
        id={detailsId}
        label={t("details")}
        hint={detailsHint}
        error={detailsError}
      >
        <Textarea
          id={detailsId}
          rows={3}
          maxLength={REPORT_DETAILS_MAX}
          value={details}
          onChange={(event) => {
            setDetails(event.target.value);
            clearField("details");
          }}
          invalid={Boolean(detailsError)}
          aria-required={reason === "other" || undefined}
          aria-describedby={fieldDescription(detailsId, {
            error: detailsError,
            hint: detailsHint,
          })}
          className="resize-y"
        />
      </FormField>
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <SubmitButton
          pending={report.isPending}
          pendingLabel={t("sending")}
          cooldown={cooldown}
        >
          {t("submit")}
        </SubmitButton>
      </div>
    </form>
  );
}

/** Thanks, and "{name} blockieren" unless the person is blocked already. */
function ReportSent({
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
    <div className="flex flex-col gap-5">
      <p role="status">{t("done")}</p>
      <div className="flex justify-end gap-2">
        {blocked ? null : (
          <Button
            variant="danger-outline"
            disabled={block.isPending}
            onClick={() => {
              void confirmBlock(person.name).then((ok) => {
                if (ok) block.mutate(person.id, { onSuccess: onClose });
              });
            }}
          >
            {t("done.block", { name: person.name })}
          </Button>
        )}
        <GhostButton autoFocus onClick={onClose}>
          {tc("close")}
        </GhostButton>
      </div>
    </div>
  );
}
