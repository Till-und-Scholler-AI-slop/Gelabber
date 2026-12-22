// "Server übergeben" (#519): the server settings' Gefahrenzone, a member's
// actions (GEL-134) and the servers in the way of deleting or deactivating
// the account (GEL-291).

import { useId, useRef, useState, type FormEvent } from "react";

import { useFormErrors } from "../auth/useFormErrors.ts";
import { Avatar } from "../components/Avatar.tsx";
import { FormError } from "../components/FormError.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { Picker } from "../components/Picker.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { transferCandidates } from "../pages/serverSettingsSections.ts";
import {
  displayName,
  memberPicture,
  serverLooks,
} from "../people/displayName.ts";
import { useNicknames } from "../people/nicknames.ts";
import { membersNamed } from "./memberList.ts";
import { useTransferServer } from "./queries.ts";
import { namesServer } from "./rules.ts";
import { ServerNameField } from "./ServerNameField.tsx";
import type { Member, ServerDetail } from "./types.ts";
import "./serverDialogs.css";

type Transferred = Pick<ServerDetail, "id" | "name" | "owner_id" | "members">;

/** Choose the new owner, unless `to` already names them, and type the
 * server's name. */
export function TransferDialog({
  server,
  to,
  open,
  onClose,
  onTransferred,
}: {
  server: Transferred;
  /** The member it goes to, from their own actions. */
  to?: string;
  open: boolean;
  onClose: () => void;
  /** After the server changed hands, once the dialog closed. */
  onTransferred?: () => void;
}) {
  const t = useT(serverSettings);
  const [typed, setTyped] = useState("");
  const close = () => {
    setTyped("");
    onClose();
  };
  return (
    <Modal
      open={open}
      onClose={close}
      title={t("transfer.title")}
      dirty={typed !== ""}
    >
      {/* Each time it opens: nobody chosen, no name typed. */}
      {open ? (
        <TransferForm
          server={server}
          to={to}
          typed={typed}
          onTyped={setTyped}
          onClose={close}
          onTransferred={onTransferred}
        />
      ) : null}
    </Modal>
  );
}

function TransferForm({
  server,
  to,
  typed,
  onTyped,
  onClose,
  onTransferred,
}: {
  server: Transferred;
  to: string | undefined;
  typed: string;
  onTyped: (typed: string) => void;
  onClose: () => void;
  onTransferred: (() => void) | undefined;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const nameId = useId();
  const nicknames = useNicknames();
  const [picked, setPicked] = useState(to ?? "");
  const [query, setQuery] = useState("");
  const { errors, clear, fromError } = useFormErrors(form);
  const transfer = useTransferServer(server.id);
  const candidates = transferCandidates(server);
  // Nobody again when the one picked has left.
  const chosen = candidates.find((member) => member.user_id === picked);
  const looks = serverLooks(candidates);
  const shownName = (member: Member) =>
    displayName({ id: member.user_id, name: member.name }, nicknames, looks);
  const ready = chosen !== undefined && namesServer(typed, server.name);

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!ready || transfer.isPending) return;
    clear();
    transfer.mutate(chosen.user_id, {
      onSuccess: () => {
        onClose();
        onTransferred?.();
      },
      onError: fromError,
    });
  };

  return (
    <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
      <p className="settings-hint">{t("transfer.message")}</p>
      <div className="ui-form-field">
        <span className="ui-label">{t("transfer.member")}</span>
        {chosen ? (
          <div className="transfer-recipient">
            <Avatar
              id={chosen.user_id}
              name={chosen.name}
              url={memberPicture(chosen)}
              decorative
            />
            <span className="transfer-recipient__name">
              <span>{shownName(chosen)}</span>
              <small>@{chosen.username}</small>
            </span>
            {to === undefined ? (
              <Button
                size="sm"
                disabled={transfer.isPending}
                onClick={() => {
                  setPicked("");
                  clear();
                }}
              >
                {t("transfer.change")}
              </Button>
            ) : null}
          </div>
        ) : (
          <Picker
            label={t("transfer.search")}
            placeholder={t("transfer.search")}
            autoFocus
            query={query}
            onQuery={setQuery}
            options={membersNamed(candidates, query, nicknames).map(
              (member) => ({
                id: member.user_id,
                value: member,
                label: shownName(member),
                detail: `@${member.username}`,
                icon: (
                  <Avatar
                    id={member.user_id}
                    name={member.name}
                    url={memberPicture(member)}
                    decorative
                  />
                ),
              }),
            )}
            onPick={(option) => {
              setPicked(option.id);
              document.getElementById(nameId)?.focus();
            }}
            empty={t("members.noMatch")}
          />
        )}
        {errors.fields.user_id ? (
          <p className="ui-field-error" role="alert">
            {errors.fields.user_id}
          </p>
        ) : null}
      </div>
      <ServerNameField
        id={nameId}
        name={server.name}
        value={typed}
        onChange={onTyped}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <div className="settings-dialog-actions">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <Button
          type="submit"
          variant="danger"
          disabled={!ready}
          pending={transfer.isPending}
          pendingLabel={t("transfer.pending")}
        >
          {t("transfer.submit")}
        </Button>
      </div>
    </form>
  );
}
