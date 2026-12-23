// Timeout, kick and ban of a member. Hidden unless the caller holds
// `moderate_members` and ranks above the target (GEL-317), so never the
// owner or themselves. Never one click away: all sit behind a disclosure or
// a menu, and all ask first, with room for a reason the server's audit log
// keeps (GEL-140). A ban can also delete the member's recent messages in
// the server (GEL-118). Lifting a running timeout (GEL-113) and resetting
// the member's nickname in the server (GEL-91) take nobody's rights away,
// so they do not ask. The owner can also hand the server to the member
// (GEL-134). A bot (GEL-292) is deleted in the server settings, not kicked
// or banned. The same ban question bans several members at once,
// or an account that is no member (GEL-121).

import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useSession } from "../auth/session.ts";
import { useMemberMessages } from "../messages/useMemberMessages.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { members } from "../i18n/catalogs/members.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import {
  DELETE_MESSAGES_SECONDS,
  TIMEOUT_SECONDS,
  type DeleteMessagesSeconds,
  type TimeoutSeconds,
} from "../servers/api.ts";
import {
  useBanMember,
  useKickMember,
  useLiftTimeout,
  useResetNickname,
  useTimeoutMember,
} from "../servers/queries.ts";
import { mayModerate } from "../servers/roles.ts";
import { REASON_MAX, validateReason } from "../servers/rules.ts";
import { useActiveTimeout } from "../servers/timeout.ts";
import { TransferDialog } from "../servers/TransferDialog.tsx";
import type { Member, ServerDetail } from "../servers/types.ts";
import { canReceive } from "../pages/serverSettingsSections.ts";
import {
  closeModeration,
  useModerationRequest,
  type ModerationRequest,
} from "../people/requests.ts";
import { ChevronIcon, MoreIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { ChipGroup } from "./ui/ChipGroup.tsx";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { FormField } from "./ui/FormField.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { Popover } from "./ui/Popover.tsx";
import { Textarea } from "./ui/Textarea.tsx";
import { notify } from "./toasts.ts";
import "./memberActions.css";

type ModerationProps = {
  server: Pick<
    ServerDetail,
    "id" | "name" | "role" | "permissions" | "owner_id" | "members" | "roles"
  >;
  member: Member;
};

export type Removal = "kick" | "ban";

type Asking = Removal | "timeout" | "transfer" | null;

function useModeration(
  { server, member }: ModerationProps,
  /** The question asked from outside, as `ModerationHost` does. */
  asked?: readonly [Asking, (next: Asking) => void],
) {
  const own = useState<Asking>(null);
  const [asking, setAsking] = asked ?? own;
  const t = useT(members);
  const me = useSession((s) => s.user?.id ?? "");
  const kickMember = useKickMember(server.id);
  const banMember = useBanMember(server.id);
  const timeoutMember = useTimeoutMember(server.id);
  const liftTimeout = useLiftTimeout(server.id);
  const resetNickname = useResetNickname(server.id);
  const timedOut = useActiveTimeout(member.timeout_until) !== null;
  const allowed = mayModerate(server, me, member);
  const memberId = member.user_id;
  const removal = asking === "kick" || asking === "ban" ? asking : null;
  const transferable = server.role === "owner" && canReceive(server, member);
  // Handed over, or the account was deactivated: the question is settled.
  if (asking === "transfer" && !transferable) setAsking(null);
  const remove = ({ reason, deleteMessagesSeconds }: Answer) => {
    if (asking === "kick") kickMember.mutate({ memberId, reason });
    else if (asking === "ban")
      banMember.mutate({ memberId, reason, deleteMessagesSeconds });
    setAsking(null);
  };
  return {
    allowed,
    // Without a session stamp the row is not dropped optimistically, so the
    // buttons stay on screen: one action at a time, never a second one.
    busy:
      kickMember.isPending ||
      banMember.isPending ||
      timeoutMember.isPending ||
      liftTimeout.isPending ||
      resetNickname.isPending,
    kick: member.bot ? null : () => setAsking("kick"),
    ban: member.bot ? null : () => setAsking("ban"),
    timeout: () => setAsking("timeout"),
    lift: timedOut ? () => liftTimeout.mutate(memberId) : null,
    resetNickname: member.nickname
      ? () => resetNickname.mutate(memberId)
      : null,
    transfer: transferable ? () => setAsking("transfer") : null,
    dialog: (
      <>
        <RemovalDialog
          removal={removal}
          title={
            removal ? t(REMOVAL_TEXT[removal].title, { name: member.name }) : ""
          }
          onClose={() => setAsking(null)}
          onConfirm={remove}
        />
        <TimeoutDialog
          open={asking === "timeout"}
          name={member.name}
          onClose={() => setAsking(null)}
          onConfirm={(seconds, reason) => {
            timeoutMember.mutate({ memberId, seconds, reason });
            setAsking(null);
          }}
        />
        {transferable ? (
          <TransferDialog
            server={server}
            to={memberId}
            open={asking === "transfer"}
            onClose={() => setAsking(null)}
          />
        ) : null}
      </>
    ),
  };
}

/** What the dialog asked: the reason, and for a ban how far back its
 * messages go. A kick never sends the window. */
export type Answer = {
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

/**
 * "Jonas sperren?" with an optional reason; the confirm button sends.
 * `names`, when given, lists whom it removes (several members at once).
 */
export function RemovalDialog({
  removal,
  title,
  names,
  onClose,
  onConfirm,
}: {
  removal: Removal | null;
  title: string;
  names?: readonly string[];
  onClose: () => void;
  onConfirm: (answer: Answer) => void;
}) {
  const t = useT(members);
  const tc = useT(common);
  const formId = useId();
  const messageId = useId();
  return (
    <Modal
      open={removal !== null}
      onClose={onClose}
      title={title}
      role="alertdialog"
      describedBy={messageId}
      footer={
        removal ? (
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
        <RemovalForm
          // A new question starts with an empty reason.
          key={removal}
          id={formId}
          removal={removal}
          message={t(REMOVAL_TEXT[removal].message)}
          messageId={messageId}
          names={names}
          onConfirm={onConfirm}
        />
      ) : null}
    </Modal>
  );
}

function RemovalForm({
  id,
  removal,
  message,
  messageId,
  names,
  onConfirm,
}: {
  id: string;
  removal: Removal;
  message: string;
  messageId: string;
  names?: readonly string[];
  onConfirm: (answer: Answer) => void;
}) {
  const t = useT(members);
  const [deleteMessagesSeconds, setDeleteMessagesSeconds] =
    useState<DeleteMessagesSeconds>(0);
  return (
    <ReasonForm
      id={id}
      message={message}
      messageId={messageId}
      names={names}
      onConfirm={(reason) => onConfirm({ reason, deleteMessagesSeconds })}
      after={
        removal === "ban" ? (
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
        ) : null
      }
    />
  );
}

const TIMEOUT_LABELS = {
  60: "moderation.timeout60s",
  300: "moderation.timeout5m",
  600: "moderation.timeout10m",
  3600: "moderation.timeout1h",
  86400: "moderation.timeout1d",
  604800: "moderation.timeout1w",
} as const satisfies Record<TimeoutSeconds, keyof typeof members.de>;

/** "Auszeit für Jonas": how long, and an optional reason. */
function TimeoutDialog({
  open,
  name,
  onClose,
  onConfirm,
}: {
  open: boolean;
  name: string;
  onClose: () => void;
  onConfirm: (seconds: TimeoutSeconds, reason: string) => void;
}) {
  const t = useT(members);
  const tc = useT(common);
  const formId = useId();
  const messageId = useId();
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("moderation.timeoutTitle", { name })}
      role="alertdialog"
      describedBy={messageId}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button type="submit" form={formId} variant="danger">
            {t("moderation.timeoutSubmit")}
          </Button>
        </>
      }
    >
      {/* Each time it opens: 10 minutes and no reason. */}
      {open ? (
        <TimeoutForm
          id={formId}
          name={name}
          messageId={messageId}
          onConfirm={onConfirm}
        />
      ) : null}
    </Modal>
  );
}

function TimeoutForm({
  id,
  name,
  messageId,
  onConfirm,
}: {
  id: string;
  name: string;
  messageId: string;
  onConfirm: (seconds: TimeoutSeconds, reason: string) => void;
}) {
  const t = useT(members);
  const [seconds, setSeconds] = useState<TimeoutSeconds>(600);
  const label = t("moderation.timeoutLength");
  return (
    <ReasonForm
      id={id}
      message={t("moderation.timeoutMessage", { name })}
      messageId={messageId}
      onConfirm={(reason) => onConfirm(seconds, reason)}
      before={
        <div className="ui-form-field">
          {/* The group carries the same name for assistive technology. */}
          <span className="ui-label" aria-hidden>
            {label}
          </span>
          <ChipGroup
            label={label}
            options={TIMEOUT_SECONDS.map((value) => ({
              value: String(value),
              label: t(TIMEOUT_LABELS[value]),
            }))}
            value={String(seconds)}
            onChange={(value) => setSeconds(Number(value) as TimeoutSeconds)}
          />
        </div>
      }
    />
  );
}

function ReasonForm({
  id,
  message,
  messageId,
  names,
  onConfirm,
  before,
  after,
}: {
  id: string;
  message: string;
  messageId: string;
  /** Whom the action reaches, listed above the message (several at once). */
  names?: readonly string[];
  onConfirm: (reason: string) => void;
  /** What the action asks besides the reason, above and below it. */
  before?: ReactNode;
  after?: ReactNode;
}) {
  const t = useT(members);
  const fieldId = useId();
  const countId = `${fieldId}-count`;
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  const hint = t("moderation.reasonHint");
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = validateReason(reason);
    if (code) setError(fieldMessage("reason", code));
    else onConfirm(reason);
  };
  return (
    <form
      id={id}
      onSubmit={onSubmit}
      noValidate
      className="flex flex-col gap-4"
    >
      {names ? (
        <ul className="removal-names">
          {names.map((name, at) => (
            <li key={at}>{name}</li>
          ))}
        </ul>
      ) : null}
      <p id={messageId} className="text-lr-muted">
        {message}
      </p>
      {before}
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
      {after}
    </form>
  );
}

/** In a member's profile: a collapsed "Moderation" section below a divider. */
export function MemberActions(props: ModerationProps) {
  const t = useT(members);
  const {
    allowed,
    busy,
    kick,
    ban,
    timeout,
    lift,
    resetNickname,
    transfer,
    dialog,
  } = useModeration(props);
  if (!allowed) return null;
  return (
    <>
      <details className="member-moderation">
        <summary>
          {t("moderation.title")}
          <ChevronIcon size={14} />
        </summary>
        <div className="member-moderation__actions">
          {lift ? (
            <Button size="sm" onClick={lift} disabled={busy}>
              {t("moderation.timeoutLift")}
            </Button>
          ) : null}
          {resetNickname ? (
            <Button size="sm" onClick={resetNickname} disabled={busy}>
              {t("moderation.nicknameReset")}
            </Button>
          ) : null}
          {transfer ? (
            <Button size="sm" onClick={transfer} disabled={busy}>
              {t("moderation.transfer")}
            </Button>
          ) : null}
          <Button
            variant="danger-outline"
            size="sm"
            onClick={timeout}
            disabled={busy}
          >
            {t("moderation.timeout")}
          </Button>
          {kick ? (
            <Button
              variant="danger-outline"
              size="sm"
              onClick={kick}
              disabled={busy}
            >
              {t("moderation.kick")}
            </Button>
          ) : null}
          {ban ? (
            <Button variant="danger" size="sm" onClick={ban} disabled={busy}>
              {t("moderation.ban")}
            </Button>
          ) : null}
        </div>
      </details>
      {dialog}
    </>
  );
}

/** On a member row: a "…" button whose menu holds the member's messages
 * (GEL-144), and for who may remove them a timeout, kick and ban. */
export function MemberActionsMenu({
  server,
  member,
  fallback = null,
}: ModerationProps & {
  server: Pick<ServerDetail, "channels">;
  /** In the button's place where the menu would be empty. */
  fallback?: ReactNode;
}) {
  const t = useT(members);
  const {
    allowed,
    busy,
    kick,
    ban,
    timeout,
    lift,
    resetNickname,
    transfer,
    dialog,
  } = useModeration({ server, member });
  const showMessages = useMemberMessages(server);
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  if (!allowed && !showMessages) return fallback;
  const label = t("moderation.menuLabel", { name: member.name });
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
          {showMessages ? (
            <button
              type="button"
              className="member-menu__item"
              onClick={choose(() => showMessages(member))}
            >
              {t("profile.messages", { name: member.name })}
            </button>
          ) : null}
          {allowed ? (
            <>
              {lift ? (
                <button
                  type="button"
                  className="member-menu__item"
                  onClick={choose(lift)}
                >
                  {t("moderation.timeoutLift")}
                </button>
              ) : null}
              {resetNickname ? (
                <button
                  type="button"
                  className="member-menu__item"
                  onClick={choose(resetNickname)}
                >
                  {t("moderation.nicknameReset")}
                </button>
              ) : null}
              {transfer ? (
                <button
                  type="button"
                  className="member-menu__item"
                  onClick={choose(transfer)}
                >
                  {t("moderation.transfer")}
                </button>
              ) : null}
              <button
                type="button"
                className="member-menu__item"
                onClick={choose(timeout)}
              >
                {t("moderation.timeout")}
              </button>
              {kick ? (
                <button
                  type="button"
                  className="member-menu__item"
                  onClick={choose(kick)}
                >
                  {t("moderation.kick")}
                </button>
              ) : null}
              {ban ? (
                <button
                  type="button"
                  className="member-menu__item member-menu__item--danger"
                  onClick={choose(ban)}
                >
                  {t("moderation.ban")}
                </button>
              ) : null}
            </>
          ) : null}
        </div>
      </Popover>
      {dialog}
    </>
  );
}

/** The questions a person menu's moderation entries ask (GEL-313), the
 * profile's; mounted once in the app shell. */
export function ModerationHost() {
  const request = useModerationRequest((state) => state.request);
  // Not carried over to the next account signed in.
  useEffect(() => closeModeration, []);
  return request ? (
    <ModerationQuestion
      key={`${request.server.id}:${request.member.user_id}`}
      request={request}
    />
  ) : null;
}

function ModerationQuestion({ request }: { request: ModerationRequest }) {
  const { dialog } = useModeration(request, [
    request.action,
    (next) => {
      if (next === null) closeModeration();
    },
  ] as const);
  return dialog;
}

/**
 * The ban question for an account that is no member, or no longer one
 * (GEL-121): a join request's author, or the author of an older message.
 * It sends the single ban, which bans a non-member too.
 */
export function BanDialog({
  serverId,
  target,
  onClose,
  onBanned,
}: {
  serverId: string;
  target: { id: string; name: string } | null;
  onClose: () => void;
  onBanned?: (userId: string) => void;
}) {
  const t = useT(members);
  const banMember = useBanMember(serverId);
  const ban = ({ reason, deleteMessagesSeconds }: Answer) => {
    if (!target) return;
    const { id, name } = target;
    banMember.mutate(
      { memberId: id, reason, deleteMessagesSeconds },
      {
        onSuccess: () => {
          // No member row vanished to show it: say so.
          notify(translate(servers, "member.banned", { name }));
          onBanned?.(id);
        },
      },
    );
    onClose();
  };
  return (
    <RemovalDialog
      removal={target ? "ban" : null}
      title={target ? t("moderation.banTitle", { name: target.name }) : ""}
      onClose={onClose}
      onConfirm={ban}
    />
  );
}
