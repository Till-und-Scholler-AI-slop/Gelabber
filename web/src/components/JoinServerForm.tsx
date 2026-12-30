// "Server beitreten" (GEL-119): takes whatever was pasted, shows the server
// it leads to and joins it, all in the dialog. A code that does not work
// stays in the field, with the reason under it.

import { Link, useNavigate } from "@tanstack/react-router";
import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
} from "react";

import { ApiError } from "../api/client.ts";
import { errorText } from "../auth/errorText.ts";
import {
  useDirectoryStatus,
  useRequestInvite,
  useWithdrawRequest,
} from "../discover/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatDate } from "../i18n/format.ts";
import { ownOrigin } from "../messages/appLinks.ts";
import { desktopAppLink } from "../pwa/desktopApp.ts";
import { useInstallation } from "../pwa/install.ts";
import {
  bannedReason,
  inviteExpiry,
  inviteInputMessage,
  openForeignInvite,
  parseInvite,
  type InviteInputError,
} from "../servers/inviteCode.ts";
import { closeJoinDialog, useJoinDialog } from "../servers/joinDialog.ts";
import { useInvitePreview, useJoinInvite } from "../servers/queries.ts";
import type { InviteApproval, InvitePreview } from "../servers/types.ts";
import { Field } from "./Field.tsx";
import { ExternalIcon } from "./Icons.tsx";
import { tileInitials, tileTint } from "./initials.ts";
import { Modal } from "./Modal.tsx";
import { RequestJoinForm } from "./RequestJoinForm.tsx";
import { ServerIconFace } from "./ServerIcon.tsx";
import { SubmitButton } from "./SubmitButton.tsx";
import { notifyError } from "./toasts.ts";
import { Button, GhostButton } from "./ui/Button.tsx";
import "./invite.css";

/** The dialog that `openJoinDialog` opens, over any page. */
export function JoinDialogHost() {
  const t = useT(servers);
  const { open, code } = useJoinDialog();
  return (
    <Modal open={open} onClose={closeJoinDialog} title={t("join.title")}>
      {open ? (
        <JoinServerForm key={code} code={code} onLeave={closeJoinDialog} />
      ) : null}
    </Modal>
  );
}

export function JoinServerForm({
  code = "",
  onLeave,
  onBack,
}: {
  /** The code of the link that was followed. */
  code?: string;
  /** Joined, or on to another page. */
  onLeave: () => void;
  onBack?: () => void;
}) {
  const t = useT(servers);
  const ta = useT(auth);
  const tc = useT(common);
  const navigate = useNavigate();
  const [value, setValue] = useState(code);
  const [problem, setProblem] = useState<InviteInputError | null>(null);
  const { data: directory } = useDirectoryStatus();
  const desktop = useInstallation((state) => state.desktop);
  const parsed = parseInvite(value, ownOrigin() ?? "");
  const invite = "code" in parsed ? parsed.code : null;
  const preview = useInvitePreview(invite ?? "", invite !== null);
  const join = useJoinInvite();
  // The code that was submitted before it was known what it leads to.
  const early = useRef<string | null>(null);
  const [waiting, setWaiting] = useState(false);
  useEffect(
    () => () => {
      early.current = null;
    },
    [],
  );
  // An answer belongs to the code it was given for.
  const refusal =
    (join.variables === invite ? join.error : null) ??
    (preview.data ? null : preview.error);
  const shown = refusal && join.error === null ? undefined : preview.data;
  const reason = bannedReason(refusal);
  const error = problem
    ? inviteInputMessage(problem)
    : invite !== null && refusal
      ? refusalText(refusal, ta("invite.notFound"))
      : undefined;
  const foreign = problem?.error === "foreign" ? problem.invite : null;

  const open = (serverId: string) => {
    onLeave();
    void navigate({ to: "/s/$serverId", params: { serverId } });
  };
  const enter = (found: InvitePreview, by: string) => {
    if (found.member) return open(found.server.id);
    join.mutate(by, { onSuccess: (server) => open(server.id) });
  };
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if ("error" in parsed) {
      setProblem(parsed);
      event.currentTarget.querySelector<HTMLInputElement>("input")?.focus();
      return;
    }
    if ("template" in parsed) {
      onLeave();
      void navigate({
        to: "/template/$code",
        params: { code: parsed.template },
      });
      return;
    }
    if (!preview.data) {
      const by = parsed.code;
      early.current = by;
      setWaiting(true);
      void preview.refetch().then(({ data }) => {
        if (early.current !== by) return;
        early.current = null;
        setWaiting(false);
        // One that asks first shows its form instead.
        if (data && (data.member || !data.approval)) enter(data, by);
      });
      return;
    }
    enter(preview.data, parsed.code);
  };
  // Its own form asks to join, under this one.
  const approval =
    shown && !shown.member && shown.approval ? shown.approval : null;

  return (
    <div className="join-server">
      <form id="join-server" onSubmit={onSubmit} noValidate>
        <Field
          id="join-invite"
          label={t("join.inputLabel")}
          type="text"
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          autoFocus
          value={value}
          onChange={(event) => {
            setValue(event.target.value);
            setProblem(null);
            early.current = null;
            setWaiting(false);
            join.reset();
          }}
          error={error}
        />
      </form>
      {reason ? <p>{ta("invite.bannedReason", { reason })}</p> : null}
      {foreign ? (
        <Button
          className="join-server__foreign"
          onClick={() => openForeignInvite(foreign)}
        >
          {t("join.openForeign", { host: foreign.host })}
          <ExternalIcon size={14} aria-hidden="true" />
        </Button>
      ) : null}
      {shown ? (
        <InvitedServer preview={shown} />
      ) : invite !== null && preview.isPending ? (
        // Its room is kept: the button must not move away under a press.
        <div className="join-server__preview ui-skeleton" aria-hidden="true">
          <span className="ui-skeleton-block join-server__tile" />
          <span className="join-server__about flex-1 gap-2">
            <span className="ui-skeleton-block ui-skeleton-line w-2/5" />
            <span className="ui-skeleton-block ui-skeleton-line w-3/5" />
          </span>
        </div>
      ) : directory?.enabled ? (
        <Link
          to="/discover"
          onClick={onLeave}
          className="join-server__discover"
        >
          {t("join.discover")}
        </Link>
      ) : null}
      {/* The app opens the same dialog. */}
      {desktop && code && invite === code ? (
        <a
          href={desktopAppLink(location.host, `/invite/${code}`)}
          className="join-server__discover"
        >
          {ta("invite.openInDesktopApp")}
        </a>
      ) : null}
      {approval && invite && shown ? (
        <JoinRequest
          code={invite}
          serverId={shown.server.id}
          approval={approval}
          onCancel={onBack ?? onLeave}
        />
      ) : (
        <div className="flex justify-end gap-2">
          {onBack ? (
            <GhostButton onClick={onBack}>{tc("back")}</GhostButton>
          ) : null}
          <SubmitButton
            form="join-server"
            pending={waiting || join.isPending}
            pendingLabel={ta("invite.joining")}
            aria-disabled={!value.trim() || undefined}
          >
            {"template" in parsed
              ? tc("next")
              : shown?.member
                ? ta("invite.toServer")
                : t("join.submit")}
          </SubmitButton>
        </div>
      )}
    </div>
  );
}

function refusalText(error: Error, gone: string): string {
  return error instanceof ApiError &&
    (error.code === "not_found" || error.code === "invite_invalid")
    ? gone
    : errorText(error);
}

/** What the code leads to: picture, name, what it is and how many. */
function InvitedServer({ preview }: { preview: InvitePreview }) {
  const t = useT(auth);
  const { server, member, expires_at } = preview;
  const people = t("invite.members", { count: server.member_count });
  const expiry = member ? null : inviteExpiry(expires_at);
  return (
    <div className="join-server__preview" role="status">
      <span
        aria-hidden="true"
        className="join-server__tile"
        style={{ "--server-tile": tileTint(server.id) } as CSSProperties}
      >
        <ServerIconFace
          url={server.icon_url}
          fallback={tileInitials(server.name)}
        />
      </span>
      <span className="join-server__about">
        <strong className="truncate">{server.name}</strong>
        {server.description ? (
          <span className="truncate">{server.description}</span>
        ) : null}
        <small>{expiry ? `${people}, ${expiry}` : people}</small>
      </span>
    </div>
  );
}

/** The link leads to a request to join (GEL-153): the form, or how the one
 * sent before stands. */
function JoinRequest({
  code,
  serverId,
  approval,
  onCancel,
}: {
  code: string;
  serverId: string;
  approval: InviteApproval;
  onCancel: () => void;
}) {
  const t = useT(auth);
  const td = useT(discovery);
  const request = useRequestInvite(code);
  const withdraw = useWithdrawRequest();
  return (
    <>
      {/* Mounted all along, so that screen readers hear it change. */}
      <div role="status">
        {approval.request === "pending" ? (
          <p>{t("invite.requested")}</p>
        ) : approval.request === "declined" ? (
          <p>
            {td("actions.declined")}
            {approval.retry_at
              ? `. ${td("actions.declinedUntil", { date: formatDate(approval.retry_at) })}`
              : null}
          </p>
        ) : null}
      </div>
      {approval.request === "pending" ? (
        <div className="flex justify-end gap-2">
          <Button
            pending={withdraw.isPending}
            pendingLabel={td("actions.withdraw")}
            onClick={() =>
              withdraw.mutate(serverId, {
                onError: (error) => notifyError(error),
              })
            }
          >
            {td("actions.withdraw")}
          </Button>
        </div>
      ) : approval.request === null ? (
        <RequestJoinForm
          asks={approval}
          request={request}
          lead={<p>{t("invite.needsApproval")}</p>}
          onCancel={onCancel}
        />
      ) : null}
    </>
  );
}
