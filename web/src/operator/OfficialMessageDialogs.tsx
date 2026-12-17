// Official messages to an account (GEL-191): the form that sends one from
// the Konten page, and the list of those sent. The account reads them in
// the operators' conversation above its direct messages.

import { useRef, useState, type FormEvent } from "react";

import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { Textarea } from "../components/ui/Textarea.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { operator } from "../i18n/catalogs/operator.ts";
import { formatDate } from "../i18n/format.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import * as remote from "./api.ts";
import { useOfficialMessages } from "./queries.ts";
import type { Person } from "./types.ts";

/** The longest official message the API takes, in characters. */
export const OFFICIAL_MESSAGE_MAX = 2000;

const chars = (text: string) => Array.from(text).length;

/** "Offizielle Nachricht senden": a Markdown text up to 2000 characters. */
export function SendOfficialMessageDialog({
  account,
  onClose,
  onSent,
}: {
  account: Person | null;
  onClose: () => void;
  /** After it was sent: the row counts it. */
  onSent: () => void;
}) {
  const t = useT(operator);
  const [dirty, setDirty] = useState(false);
  const close = () => {
    setDirty(false);
    onClose();
  };
  return (
    <Modal
      open={account !== null}
      onClose={close}
      title={account ? t("official.title", { name: account.name }) : ""}
      dirty={dirty}
      wide
    >
      {account ? (
        <SendForm
          account={account}
          onDirty={setDirty}
          onClose={close}
          onSent={onSent}
        />
      ) : null}
    </Modal>
  );
}

function SendForm({
  account,
  onDirty,
  onClose,
  onSent,
}: {
  account: Person;
  onDirty: (dirty: boolean) => void;
  onClose: () => void;
  onSent: () => void;
}) {
  const t = useT(operator);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const [text, setText] = useState("");
  const [pending, setPending] = useState(false);
  const { errors, clearField, setFields, fromError } = useFormErrors(form);
  const id = "operator-official-content";
  const counterId = `${id}-counter`;
  const count = chars(text.trim());
  const over = count > OFFICIAL_MESSAGE_MAX;
  const error = errors.fields.content;

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (pending) return;
    const content = text.trim();
    if (!content || over) {
      setFields({
        content: over
          ? t("dialogs.tooLong", { max: OFFICIAL_MESSAGE_MAX })
          : t("official.required"),
      });
      return;
    }
    setPending(true);
    try {
      await remote.sendOfficialMessage(account.id, content);
      notify(t("official.sent", { name: account.name }));
      onSent();
      onClose();
    } catch (failure) {
      fromError(failure);
    } finally {
      setPending(false);
    }
  };

  return (
    <form
      ref={form}
      onSubmit={onSubmit}
      noValidate
      className="flex flex-col gap-5"
    >
      <p className="text-lr-muted">
        {t("official.message", { name: account.name })}
      </p>
      <FormField
        id={id}
        label={t("official.label")}
        hint={t("official.hint")}
        error={error}
      >
        <Textarea
          id={id}
          rows={8}
          required
          autoFocus
          readOnly={pending}
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            onDirty(event.target.value.trim().length > 0);
            clearField("content");
          }}
          invalid={Boolean(error)}
          aria-describedby={fieldDescription(id, {
            error,
            hint: t("official.hint"),
            extra: counterId,
          })}
        />
      </FormField>
      <p
        id={counterId}
        className={over ? "ui-field-error" : "ui-hint"}
        aria-live={over ? "polite" : undefined}
      >
        {t("official.counter", { count, max: OFFICIAL_MESSAGE_MAX })}
      </p>
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <Button
          type="submit"
          variant="primary"
          pending={pending}
          pendingLabel={t("official.send")}
        >
          {t("official.send")}
        </Button>
      </div>
    </form>
  );
}

/** The official messages sent to an account, newest first. */
export function SentOfficialMessagesDialog({
  account,
  onClose,
}: {
  account: Person | null;
  onClose: () => void;
}) {
  const t = useT(operator);
  return (
    <Modal
      open={account !== null}
      onClose={onClose}
      title={account ? t("official.listTitle", { name: account.name }) : ""}
      wide
    >
      {account ? <SentList accountId={account.id} /> : null}
    </Modal>
  );
}

function SentList({ accountId }: { accountId: string }) {
  const t = useT(operator);
  const query = useOfficialMessages(accountId);
  if (query.isError && !query.data)
    return (
      <LoadError
        message={t("official.listFailed")}
        pending={query.isFetching}
        onRetry={() => void query.refetch()}
      />
    );
  if (!query.data) return <SkeletonRows count={3} />;
  if (query.data.messages.length === 0)
    return <p className="operator-empty">{t("official.listEmpty")}</p>;
  return (
    <ol className="operator-official-list" aria-label={t("official.listLabel")}>
      {query.data.messages.map((message) => (
        <li key={message.id}>
          <p className="operator-official-meta">
            <time dateTime={message.created_at}>
              {formatDate(message.created_at, {
                dateStyle: "medium",
                timeStyle: "short",
              })}
            </time>{" "}
            {t("official.sentBy", {
              sender:
                message.sent_by === "system"
                  ? t("official.system")
                  : message.sent_by,
            })}
          </p>
          <div className="lr-message-text">
            <MessageContent content={message.content} />
          </div>
        </li>
      ))}
    </ol>
  );
}
