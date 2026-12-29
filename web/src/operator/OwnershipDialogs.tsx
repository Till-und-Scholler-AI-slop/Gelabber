// The dialogs that delete an account and hand a server to one of its
// members (GEL-179), and the member picker both use. What they hold and
// the request it becomes live in `ownership.ts`.

import { useRef, useState, type FormEvent } from "react";

import { useFormErrors } from "../auth/useFormErrors.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { Modal } from "../components/Modal.tsx";
import { notify } from "../components/toasts.ts";
import { useDebouncedValue } from "../components/useDebouncedValue.ts";
import { Button, GhostButton } from "../components/ui/Button.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { Select } from "../components/ui/Select.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { operator } from "../i18n/catalogs/operator.ts";
import * as remote from "./api.ts";
import {
  deletionBody,
  deletionRefusal,
  transferBody,
  type DeletionDraft,
  type ServerDecision,
} from "./ownership.ts";
import {
  PAGE_SIZE,
  REASON_MAX,
  SEARCH_DEBOUNCE_MS,
  SearchField,
  ServerName,
} from "./parts.tsx";
import {
  useOperatorOverview,
  useOperatorOwnedServers,
  useOperatorRefresh,
  useTransferCandidates,
} from "./queries.ts";
import type { Account, ServerAdmin } from "./types.ts";

/**
 * Picks the member who takes a server over. Up to 50 members show by
 * name; past that, or once something is typed, a search narrows them.
 */
export function MemberPicker({
  id,
  serverId,
  value,
  onChange,
  error,
}: {
  id: string;
  serverId: string;
  value: string | null;
  onChange: (member: string | null) => void;
  error?: string;
}) {
  const t = useT(operator);
  const [input, setInput] = useState("");
  const q = useDebouncedValue(input.trim(), SEARCH_DEBOUNCE_MS);
  const query = useTransferCandidates(serverId, q);
  const members = query.data?.members ?? [];
  // The list still answers an earlier search: a pick from it could be gone
  // from the next one, while the form went on holding it.
  const outdated = q !== input.trim() || query.isPlaceholderData;
  const searchable = input !== "" || members.length >= PAGE_SIZE;
  const problem =
    error ?? (query.isError ? t("ownership.membersFailed") : undefined);
  const hint =
    query.data && members.length === 0 && q === ""
      ? t("ownership.noMember")
      : undefined;
  return (
    <FormField
      id={id}
      label={t("ownership.member")}
      error={problem}
      hint={hint}
    >
      {searchable ? (
        <SearchField
          label={t("ownership.searchMember")}
          value={input}
          onChange={(next) => {
            setInput(next);
            onChange(null);
          }}
        />
      ) : null}
      <Select
        id={id}
        value={value ?? ""}
        invalid={Boolean(problem)}
        aria-describedby={fieldDescription(id, { error: problem, hint })}
        disabled={members.length === 0 || outdated}
        onChange={(event) => onChange(event.target.value || null)}
      >
        <option value="">{t("ownership.pickMember")}</option>
        {members.map((member) => (
          <option key={member.id} value={member.id}>
            {t("ownership.memberOption", {
              name: member.name,
              email: member.email,
            })}
          </option>
        ))}
      </Select>
    </FormField>
  );
}

export type DeleteTarget = Pick<Account, "id" | "name" | "email">;

/** Deletes an account; render it once, with the account to delete. */
export function DeleteAccountDialog({
  account,
  onClose,
}: {
  account: DeleteTarget | null;
  onClose: () => void;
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
      title={account ? t("dialogs.deleteTitle", { name: account.name }) : ""}
      dirty={dirty}
      wide
    >
      {account ? (
        <DeleteAccountForm
          account={account}
          onDirty={() => setDirty(true)}
          onClose={close}
        />
      ) : null}
    </Modal>
  );
}

const EMPTY_DRAFT: DeletionDraft = { email: "", note: "", decisions: {} };

/**
 * Says what goes, asks per server the account owns whether a member takes
 * it over or it is deleted, and wants the account's address and a note.
 * The button waits until all of that is there.
 */
function DeleteAccountForm({
  account,
  onDirty,
  onClose,
}: {
  account: DeleteTarget;
  onDirty: () => void;
  onClose: () => void;
}) {
  const t = useT(operator);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const refresh = useOperatorRefresh();
  const mail = useOperatorOverview().data?.mail === true;
  const owned = useOperatorOwnedServers(account.id);
  const servers = owned.data?.servers;
  const [draft, setDraft] = useState(EMPTY_DRAFT);
  const [problem, setProblem] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const { errors, clearField, setFields, fromError } = useFormErrors(form);
  const body = servers ? deletionBody(account.email, servers, draft) : null;

  const change = (next: Partial<DeletionDraft>, field?: string) => {
    setDraft((current) => ({ ...current, ...next }));
    setProblem(null);
    if (field) clearField(field);
    onDirty();
  };
  const decide = (server: string, decision: ServerDecision) =>
    change({ decisions: { ...draft.decisions, [server]: decision } });

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!body || pending) return;
    setPending(true);
    try {
      await remote.deleteAccount(account.id, body);
      notify(t("toasts.deleted", { name: account.name }));
      onClose();
    } catch (error) {
      switch (deletionRefusal(error)) {
        case "servers":
          setProblem(t("dialogs.deleteServersChanged"));
          break;
        case "member":
          setProblem(translate(auth, "fieldError.notMember"));
          break;
        case "email":
          setFields({ email: t("dialogs.deleteEmailWrong") });
          break;
        case "other":
          fromError(error);
      }
    } finally {
      setPending(false);
      // The servers and their members reload with the rest of the area.
      refresh();
    }
  };

  return (
    <form
      ref={form}
      onSubmit={(event) => void onSubmit(event)}
      noValidate
      className="flex flex-col gap-5"
    >
      <p className="text-lr-muted">
        {t("dialogs.deleteMessage")}
        {mail ? ` ${t("dialogs.deleteMail")}` : ""}
      </p>
      {servers === undefined ? (
        owned.isError ? (
          <p role="alert">{t("dialogs.deleteServersFailed")}</p>
        ) : (
          <SkeletonRows count={2} />
        )
      ) : servers.length > 0 ? (
        <fieldset className="operator-owned">
          <legend className="ui-label">
            {t("dialogs.deleteServers", { name: account.name })}
          </legend>
          <p className="text-lr-muted">{t("dialogs.deleteServersHint")}</p>
          <ul className="operator-owned-list">
            {servers.map((server) => (
              <OwnedServerChoice
                key={server.id}
                server={server}
                decision={draft.decisions[server.id]}
                onChange={(decision) => decide(server.id, decision)}
              />
            ))}
          </ul>
        </fieldset>
      ) : null}
      <Field
        id="operator-delete-email"
        label={t("dialogs.deleteEmail")}
        hint={t("dialogs.deleteEmailHint", { email: account.email })}
        type="email"
        autoComplete="off"
        spellCheck={false}
        value={draft.email}
        onChange={(event) => change({ email: event.target.value }, "email")}
        error={errors.fields.email}
      />
      <Field
        id="operator-delete-note"
        label={t("ownership.note")}
        type="text"
        maxLength={REASON_MAX}
        value={draft.note}
        onChange={(event) => change({ note: event.target.value }, "note")}
        error={errors.fields.note}
      />
      <FormError
        message={problem ?? errors.form}
        reference={errors.reference}
      />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <Button
          type="submit"
          variant="danger"
          disabled={body === null}
          pending={pending}
          pendingLabel={t("accounts.menu.delete")}
        >
          {t("accounts.menu.delete")}
        </Button>
      </div>
    </form>
  );
}

/** One server of the account: hand it to a member, or delete it. A server
 * without other members can only be deleted. */
function OwnedServerChoice({
  server,
  decision,
  onChange,
}: {
  server: ServerAdmin;
  decision: ServerDecision | undefined;
  onChange: (decision: ServerDecision) => void;
}) {
  const t = useT(operator);
  return (
    <li className="operator-owned-server">
      <div className="operator-owned-head">
        <ServerName server={server} />
        <span className="text-lr-muted">
          {t("dialogs.deleteServerMembers", { count: server.members })}
        </span>
      </div>
      <ChipGroup
        label={t("dialogs.deleteChoiceLabel", { name: server.name })}
        options={[
          {
            value: "transfer",
            label: t("dialogs.deleteChoice.transfer"),
            disabled: server.members <= 1,
          },
          { value: "delete", label: t("dialogs.deleteChoice.delete") },
        ]}
        value={decision?.action ?? null}
        onChange={(action) =>
          onChange(action === "delete" ? { action } : { action, to: null })
        }
      />
      {decision?.action === "transfer" ? (
        <MemberPicker
          id={`operator-owner-${server.id}`}
          serverId={server.id}
          value={decision.to}
          onChange={(to) => onChange({ action: "transfer", to })}
        />
      ) : null}
    </li>
  );
}

export type TransferTarget = { id: string; name: string };

/** Hands a server to a member; render it once, with the server. */
export function TransferServerDialog({
  server,
  onClose,
}: {
  server: TransferTarget | null;
  onClose: () => void;
}) {
  const t = useT(operator);
  const [dirty, setDirty] = useState(false);
  const close = () => {
    setDirty(false);
    onClose();
  };
  return (
    <Modal
      open={server !== null}
      onClose={close}
      title={server ? t("dialogs.transferTitle", { name: server.name }) : ""}
      dirty={dirty}
    >
      {server ? (
        <TransferForm
          server={server}
          onDirty={() => setDirty(true)}
          onClose={close}
        />
      ) : null}
    </Modal>
  );
}

function TransferForm({
  server,
  onDirty,
  onClose,
}: {
  server: TransferTarget;
  onDirty: () => void;
  onClose: () => void;
}) {
  const t = useT(operator);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const refresh = useOperatorRefresh();
  const mail = useOperatorOverview().data?.mail === true;
  const [to, setTo] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [pending, setPending] = useState(false);
  const { errors, clearField, fromError } = useFormErrors(form);
  const body = transferBody(to, note);

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!body || pending) return;
    setPending(true);
    try {
      const result = await remote.transferServer(server.id, body);
      notify(
        t("toasts.transferred", {
          name: server.name,
          owner: result.owner.name,
        }),
      );
      onClose();
    } catch (error) {
      fromError(error);
    } finally {
      setPending(false);
      refresh();
    }
  };

  return (
    <form
      ref={form}
      onSubmit={(event) => void onSubmit(event)}
      noValidate
      className="flex flex-col gap-5"
    >
      <p className="text-lr-muted">
        {t("dialogs.transferMessage")}
        {mail ? ` ${t("dialogs.transferMail")}` : ""}
      </p>
      <MemberPicker
        id="operator-transfer-member"
        serverId={server.id}
        value={to}
        onChange={(member) => {
          setTo(member);
          clearField("user_id");
          onDirty();
        }}
        error={errors.fields.user_id}
      />
      <Field
        id="operator-transfer-note"
        label={t("ownership.note")}
        type="text"
        maxLength={REASON_MAX}
        value={note}
        onChange={(event) => {
          setNote(event.target.value);
          clearField("note");
          onDirty();
        }}
        error={errors.fields.note}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <Button
          type="submit"
          disabled={body === null}
          pending={pending}
          pendingLabel={t("servers.menu.transfer")}
        >
          {t("servers.menu.transfer")}
        </Button>
      </div>
    </form>
  );
}
