// Pieces the operator pages share: the search field, the pager, a server's
// tile, the "…" row menu and the dialog that asks for a reason (and an
// end) or a note.

import { useNavigate } from "@tanstack/react-router";
import {
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
  type ReactNode,
} from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { MoreIcon, SearchIcon } from "../components/Icons.tsx";
import { Modal } from "../components/Modal.tsx";
import { RowMenu } from "../components/RowMenu.tsx";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { ServerIconFace } from "../components/ServerIcon.tsx";
import { tileInitials, tileTone } from "../components/initials.ts";
import { isPlainClick } from "../components/plainClick.ts";
import { Button, GhostButton } from "../components/ui/Button.tsx";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { operator } from "../i18n/catalogs/operator.ts";
import { formatDate } from "../i18n/format.ts";
import { SEARCH_MAX } from "./areas.ts";
import { utcInstant } from "./format.ts";
import "./operator.css";

/** The API answers lists 50 rows at a time. */
export const PAGE_SIZE = 50;

/** Typing waits this long before it asks: every list call is audited. */
export const SEARCH_DEBOUNCE_MS = 300;

export function SearchField({
  label,
  value,
  onChange,
}: {
  /** Also the placeholder, as in the reference. */
  label: string;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="operator-search">
      <SearchIcon size={16} aria-hidden="true" />
      <Input
        type="search"
        aria-label={label}
        placeholder={label}
        maxLength={SEARCH_MAX}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    </div>
  );
}

/** "1–50 von 120" with back and next; nothing while one page holds all. */
export function Pager({
  offset,
  total,
  onOffset,
}: {
  offset: number;
  total: number;
  onOffset: (offset: number) => void;
}) {
  const t = useT(operator);
  const tc = useT(common);
  if (total <= PAGE_SIZE) return null;
  return (
    <nav className="operator-pager" aria-label={t("pager.label")}>
      <span>
        {t("pager.range", {
          from: offset + 1,
          to: Math.min(offset + PAGE_SIZE, total),
          total,
        })}
      </span>
      <Button
        size="sm"
        disabled={offset === 0}
        onClick={() => onOffset(Math.max(0, offset - PAGE_SIZE))}
      >
        {tc("back")}
      </Button>
      <Button
        size="sm"
        disabled={offset + PAGE_SIZE >= total}
        onClick={() => onOffset(offset + PAGE_SIZE)}
      >
        {tc("next")}
      </Button>
    </nav>
  );
}

/**
 * A link to a place in the app: a plain click moves there in this tab, a
 * middle or modified click opens it where the browser would.
 */
export function AppLink({
  href,
  className,
  title,
  "aria-label": label,
  children,
}: {
  href: string;
  className?: string;
  title?: string;
  "aria-label"?: string;
  children: ReactNode;
}) {
  const navigate = useNavigate();
  return (
    <a
      className={className}
      href={href}
      title={title}
      aria-label={label}
      onClick={(event) => {
        if (!isPlainClick(event)) return;
        event.preventDefault();
        void navigate({ href });
      }}
    >
      {children}
    </a>
  );
}

/** A server's small tile and name, as in the rail but square. */
export function ServerName({
  server,
  badge,
}: {
  server: { id: string; name: string; icon_url: string | null };
  badge?: ReactNode;
}) {
  return (
    <span className="operator-server">
      <span
        aria-hidden="true"
        className="operator-tile"
        style={
          {
            "--lr-tile": `var(--lr-tile-${tileTone(server.id)})`,
          } as CSSProperties
        }
      >
        <ServerIconFace
          url={server.icon_url}
          fallback={tileInitials(server.name)}
        />
      </span>
      <span className="operator-server-name">{server.name}</span>
      {badge}
    </span>
  );
}

/** "bis 31.01.2027, 00:00" beside a block, a delisting or a disabling
 * that ends on its own (GEL-176); nothing without an end. */
export function Until({ at }: { at: string | null | undefined }) {
  const t = useT(operator);
  if (!at) return null;
  return (
    <time className="operator-until" dateTime={at}>
      {t("row.until", {
        date: formatDate(at, { dateStyle: "medium", timeStyle: "short" }),
      })}
    </time>
  );
}

/** The "…" button of a row and its menu. */
export function RowMenuButton({
  label,
  entries,
}: {
  /** "Aktionen für Filmclub". */
  label: string;
  entries: MenuEntry[];
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <IconButton
        ref={button}
        label={label}
        icon={<MoreIcon size={18} />}
        size="sm"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      />
      {open ? (
        <RowMenu
          open
          onClose={() => setOpen(false)}
          anchor={button}
          label={label}
          entries={entries}
        />
      ) : null}
    </>
  );
}

/** The longest reason or note the API takes. */
export const REASON_MAX = 500;

export type ReasonRequest = {
  title: string;
  message?: string;
  /** The field's label. */
  label: string;
  /** Under the field: who reads what is typed there. */
  hint?: string;
  /** Which API field it is (`reason`, `note`), so its errors land on it. */
  field: string;
  required: boolean;
  /** Also asks for an optional end, the API's `until` (GEL-176). */
  until?: boolean;
  /** Also offers to send the notice as an official message in the app,
   * the API's `message` (GEL-191). */
  officialMessage?: boolean;
  confirmLabel: string;
  danger?: boolean;
  /** Sends it, with the end as RFC 3339 in UTC or `null` for none, and
   * whether the official message was asked for; a throw keeps the dialog
   * open with the error in it. */
  submit: (
    text: string,
    until: string | null,
    message: boolean,
  ) => Promise<unknown>;
};

/**
 * Asks for a reason (blocking, delisting, disabling; with an optional end
 * and the offer of an official message) or a note (closing a report) and
 * sends it. One line: the API refuses line breaks in both.
 */
export function ReasonDialog({
  request,
  onClose,
}: {
  request: ReasonRequest | null;
  onClose: () => void;
}) {
  const [dirty, setDirty] = useState(false);
  const close = () => {
    setDirty(false);
    onClose();
  };
  return (
    <Modal
      open={request !== null}
      onClose={close}
      title={request?.title ?? ""}
      dirty={dirty}
    >
      {request ? (
        <ReasonForm request={request} onDirty={setDirty} onClose={close} />
      ) : null}
    </Modal>
  );
}

function ReasonForm({
  request,
  onDirty,
  onClose,
}: {
  request: ReasonRequest;
  onDirty: (dirty: boolean) => void;
  onClose: () => void;
}) {
  const t = useT(operator);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const [text, setText] = useState("");
  /** The end as the `datetime-local` field holds it. */
  const [end, setEnd] = useState("");
  const [message, setMessage] = useState(false);
  const [pending, setPending] = useState(false);
  const { errors, clearField, setFields, fromError } = useFormErrors(form);
  const id = `operator-${request.field}`;

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (pending) return;
    const value = text.trim();
    const until = utcInstant(end);
    const fields: Record<string, string> = {};
    if (request.required && !value)
      fields[request.field] = t("dialogs.reasonRequired");
    if (end && until === null) fields.until = fieldMessage("until", "invalid");
    else if (until !== null && Date.parse(until) <= Date.now())
      fields.until = fieldMessage("until", "past");
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    setPending(true);
    try {
      await request.submit(value, until, message);
      onClose();
    } catch (error) {
      fromError(error);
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
      {request.message ? (
        <p className="text-lr-muted">{request.message}</p>
      ) : null}
      <Field
        id={id}
        label={request.label}
        hint={request.hint}
        type="text"
        autoFocus
        required={request.required}
        maxLength={REASON_MAX}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          onDirty(event.target.value.trim().length > 0 || end !== "");
          clearField(request.field);
        }}
        error={errors.fields[request.field]}
      />
      {request.until ? (
        <Field
          id={`${id}-until`}
          label={t("dialogs.until")}
          type="datetime-local"
          value={end}
          onChange={(event) => {
            setEnd(event.target.value);
            onDirty(text.trim().length > 0 || event.target.value !== "");
            clearField("until");
          }}
          error={errors.fields.until}
        />
      ) : null}
      {request.officialMessage ? (
        <Checkbox
          label={t("dialogs.officialMessage")}
          checked={message}
          onChange={(event) => setMessage(event.target.checked)}
        />
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <Button
          type="submit"
          variant={request.danger ? "danger" : "primary"}
          pending={pending}
          pendingLabel={request.confirmLabel}
        >
          {request.confirmLabel}
        </Button>
      </div>
    </form>
  );
}

/** "–", read out as "keine Angabe". */
export function None() {
  const t = useT(operator);
  return (
    <>
      <span aria-hidden="true">{t("cell.none")}</span>
      <span className="sr-only">{t("cell.noneLabel")}</span>
    </>
  );
}
