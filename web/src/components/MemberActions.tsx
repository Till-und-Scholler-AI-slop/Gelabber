// Kick / ban of a member. Hidden unless the caller holds `moderate_members`
// and ranks above the target (GEL-317), so never the owner or themselves. Never one click away:
// both sit behind a disclosure or a menu, and both ask first, with room
// for a reason the server's audit log keeps (GEL-140). A ban can also delete
// the member's recent messages in the server (GEL-118).

import { useId, useRef, useState, type FormEvent } from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useSession } from "../auth/session.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { members } from "../i18n/catalogs/members.ts";
import {
  DELETE_MESSAGES_SECONDS,
  type DeleteMessagesSeconds,
} from "../servers/api.ts";
import { useBanMember, useKickMember } from "../servers/queries.ts";
import { mayModerate } from "../servers/roles.ts";
import { REASON_MAX, validateReason } from "../servers/rules.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { ChevronIcon, MoreIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { ChipGroup } from "./ui/ChipGroup.tsx";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { FormField } from "./ui/FormField.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { Popover } from "./ui/Popover.tsx";
import { Textarea } from "./ui/Textarea.tsx";
import "./memberActions.css";

type ModerationProps = {
  server: Pick<
    ServerDetail,
    "id" | "role" | "permissions" | "owner_id" | "members" | "roles"
  >;
  member: Member;
};

type Removal = "kick" | "ban";

function useModeration({ server, member }: ModerationProps) {
  const me = useSession((s) => s.user?.id ?? "");
  const kickMember = useKickMember(server.id);
  const banMember = useBanMember(server.id);
  const [asking, setAsking] = useState<Removal | null>(null);
  const allowed = mayModerate(server, me, member);
  const remove = ({ reason, deleteMessagesSeconds }: Answer) => {
    const removal = { memberId: member.user_id, reason };
    if (asking === "kick") kickMember.mutate(removal);
    else if (asking === "ban")
      banMember.mutate({ ...removal, deleteMessagesSeconds });
    setAsking(null);
  };
  return {
    allowed,
    // Without a session stamp the row is not dropped optimistically, so the
    // buttons stay on screen: one kick or ban at a time, never a second one.
    busy: kickMember.isPending || banMember.isPending,
    kick: () => setAsking("kick"),
    ban: () => setAsking("ban"),
    dialog: (
      <RemovalDialog
        removal={asking}
        name={member.name}
        onClose={() => setAsking(null)}
        onConfirm={remove}
      />
    ),
  };
}

/** What the dialog asked: the reason, and for a ban how far back its
 * messages go. A kick never sends the window. */
type Answer = {
  reason: string;
  deleteMessagesSeconds: DeleteMessagesSeconds;
};

const DELETE_MESSAGES_LABEL = {
  0: "moderation.deleteNone",
  3600: "moderation.deleteHour",
  86400: "moderation.deleteDay",
  604800: "moderation.deleteWeek",
} as const satisfies Record<DeleteMessagesSeconds, string>;

const REMOVAL_TEXT = {
  kick: { title: "moderation.kickTitle", message: "moderation.kickMessage" },
  ban: { title: "moderation.banTitle", message: "moderation.banMessage" },
} as const;

/** "Jonas sperren?" with an optional reason; the confirm button sends. */
function RemovalDialog({
  removal,
  name,
  onClose,
  onConfirm,
}: {
  removal: Removal | null;
  name: string;
  onClose: () => void;
  onConfirm: (answer: Answer) => void;
}) {
  const t = useT(members);
  const tc = useT(common);
  const formId = useId();
  const messageId = useId();
  const text = removal ? REMOVAL_TEXT[removal] : null;
  return (
    <Modal
      open={removal !== null}
      onClose={onClose}
      title={text ? t(text.title, { name }) : ""}
      role="alertdialog"
      describedBy={messageId}
      footer={
        text ? (
          <>
            <Button variant="ghost" onClick={onClose}>
              {tc("cancel")}
            </Button>
            <Button type="submit" form={formId} variant="danger">
              {removal === "kick" ? tc("remove") : t("moderation.ban")}
            </Button>
          </>
        ) : null
      }
    >
      {removal ? (
        <ReasonForm
          // A new question starts with an empty reason.
          key={removal}
          id={formId}
          removal={removal}
          message={t(REMOVAL_TEXT[removal].message)}
          messageId={messageId}
          onConfirm={onConfirm}
        />
      ) : null}
    </Modal>
  );
}

function ReasonForm({
  id,
  removal,
  message,
  messageId,
  onConfirm,
}: {
  id: string;
  removal: Removal;
  message: string;
  messageId: string;
  onConfirm: (answer: Answer) => void;
}) {
  const t = useT(members);
  const fieldId = useId();
  const countId = `${fieldId}-count`;
  const [reason, setReason] = useState("");
  const [deleteMessagesSeconds, setDeleteMessagesSeconds] =
    useState<DeleteMessagesSeconds>(0);
  const [error, setError] = useState<string | null>(null);
  const hint = t("moderation.reasonHint");
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = validateReason(reason);
    if (code) setError(fieldMessage("reason", code));
    else onConfirm({ reason, deleteMessagesSeconds });
  };
  return (
    <form
      id={id}
      onSubmit={onSubmit}
      noValidate
      className="flex flex-col gap-4"
    >
      <p id={messageId} className="text-lr-muted">
        {message}
      </p>
      <FormField
        id={fieldId}
        label={t("moderation.reason")}
        hint={hint}
        error={error}
      >
        <Textarea
          id={fieldId}
          rows={3}
          maxLength={REASON_MAX}
          autoFocus
          value={reason}
          onChange={(event) => {
            setReason(event.target.value);
            setError(null);
          }}
          invalid={Boolean(error)}
          aria-describedby={fieldDescription(fieldId, {
            error,
            hint,
            extra: countId,
          })}
          className="resize-y"
        />
        <p id={countId} className="ui-hint">
          {t("moderation.reasonCount", {
            length: Array.from(reason).length,
            max: REASON_MAX,
          })}
        </p>
      </FormField>
      {removal === "ban" ? (
        <div className="ui-form-field">
          <span className="ui-label" aria-hidden="true">
            {t("moderation.deleteMessages")}
          </span>
          <ChipGroup
            label={t("moderation.deleteMessages")}
            options={DELETE_MESSAGES_SECONDS.map((seconds) => ({
              value: String(seconds),
              label: t(DELETE_MESSAGES_LABEL[seconds]),
            }))}
            value={String(deleteMessagesSeconds)}
            onChange={(value) =>
              setDeleteMessagesSeconds(Number(value) as DeleteMessagesSeconds)
            }
          />
        </div>
      ) : null}
    </form>
  );
}

/** In a member's profile: a collapsed "Moderation" section below a divider. */
export function MemberActions(props: ModerationProps) {
  const t = useT(members);
  const { allowed, busy, kick, ban, dialog } = useModeration(props);
  if (!allowed) return null;
  return (
    <>
      <details className="member-moderation">
        <summary>
          {t("moderation.title")}
          <ChevronIcon size={14} />
        </summary>
        <div className="member-moderation__actions">
          <Button
            variant="danger-outline"
            size="sm"
            onClick={kick}
            disabled={busy}
          >
            {t("moderation.kick")}
          </Button>
          <Button variant="danger" size="sm" onClick={ban} disabled={busy}>
            {t("moderation.ban")}
          </Button>
        </div>
      </details>
      {dialog}
    </>
  );
}

/** On a member row: a "…" button whose menu holds kick and ban. */
export function MemberActionsMenu(props: ModerationProps) {
  const t = useT(members);
  const { allowed, busy, kick, ban, dialog } = useModeration(props);
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  if (!allowed) return null;
  const label = t("moderation.menuLabel", { name: props.member.name });
  const choose = (action: () => void) => () => {
    setOpen(false);
    action();
  };
  return (
    <>
      <IconButton
        ref={button}
        label={label}
        icon={<MoreIcon size={18} />}
        size="sm"
        aria-haspopup="dialog"
        aria-expanded={open}
        disabled={busy}
        onClick={() => setOpen((value) => !value)}
      />
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={label}
        placement="bottom-end"
      >
        <div className="member-menu">
          <button
            type="button"
            className="member-menu__item"
            onClick={choose(kick)}
          >
            {t("moderation.kick")}
          </button>
          <button
            type="button"
            className="member-menu__item member-menu__item--danger"
            onClick={choose(ban)}
          >
            {t("moderation.ban")}
          </button>
        </div>
      </Popover>
      {dialog}
    </>
  );
}
