// `/invite/$code`: what an invite link opens. Signed out it shows the server
// and leads through register/login and back here (GEL-123); signed in, one
// click joins and lands in the server. On Windows and Linux the desktop app
// can open the same invite (GEL-312).

import { Link, useNavigate, useParams } from "@tanstack/react-router";
import type { CSSProperties, ReactNode } from "react";

import { ApiError, type ApiErrorCode } from "../api/client.ts";
import {
  apiErrorMessage,
  errorMessage,
  shownReference,
} from "../auth/rules.ts";
import { useSession, useSessionProblems } from "../auth/session.ts";
import { FormError } from "../components/FormError.tsx";
import { initials, tileTint } from "../components/initials.ts";
import { RequestJoinForm } from "../components/RequestJoinForm.tsx";
import {
  ServerBannerImage,
  ServerIconFace,
} from "../components/ServerIcon.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { notifyError } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import {
  buttonClass,
  type ButtonVariant,
} from "../components/ui/buttonClass.ts";
import { SkeletonCard } from "../components/ui/Skeleton.tsx";
import { useRequestInvite, useWithdrawRequest } from "../discover/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { formatDate } from "../i18n/format.ts";
import { desktopAppLink } from "../pwa/desktopApp.ts";
import { useInstallation } from "../pwa/install.ts";
import { bannedReason, inviteExpiry } from "../servers/inviteCode.ts";
import {
  useInvitePreview,
  useJoinInvite,
  usePublicInvitePreview,
} from "../servers/queries.ts";
import type { InviteApproval, InvitePreview } from "../servers/types.ts";
import { AppPlaceholder } from "./AuthLayout.tsx";

/** Answers that say the link itself is no good, not that loading failed. */
const DEAD_INVITE: readonly ApiErrorCode[] = [
  "not_found",
  "invite_invalid",
  "banned",
  "server_blocked",
];

const errorCode = (error: unknown): ApiErrorCode =>
  error instanceof ApiError ? error.code : "internal";

/** The error's line, with a server fault's reference (GEL-216). */
const errorText = (error: unknown): string =>
  error instanceof ApiError ? apiErrorMessage(error) : errorMessage("internal");

export function InvitePage() {
  const { code } = useParams({ from: "/auth/invite/$code" });
  const status = useSession((state) => state.status);
  const checkFailed = useSessionProblems((state) => state.bootstrap !== null);
  if (status === "authenticated") return <JoinInvite code={code} />;
  if (status === "anonymous") return <SignedOutInvite code={code} />;
  // A failed check is shown by SessionRecoveryNotice instead.
  return checkFailed ? null : <AppPlaceholder />;
}

function SignedOutInvite({ code }: { code: string }) {
  const t = useT(auth);
  const preview = usePublicInvitePreview(code);
  const back = { redirect: `/invite/${code}` };

  if (preview.isPending) {
    return <SkeletonCard className="invite-skeleton" />;
  }
  if (!preview.data) {
    return DEAD_INVITE.includes(errorCode(preview.error)) ? (
      <DeadInvite
        text={t("invite.deadSignedOut")}
        wayOut={
          <Link to="/login" className={buttonClass({ size: "lg" })}>
            {t("page.toSignIn")}
          </Link>
        }
      />
    ) : (
      <InviteNotLoaded
        error={preview.error}
        pending={preview.isFetching}
        onRetry={() => void preview.refetch()}
        wayOut={
          <Link
            to="/login"
            search={back}
            className={buttonClass({ variant: "ghost", size: "lg" })}
          >
            {t("page.toSignIn")}
          </Link>
        }
      />
    );
  }

  const { server, expires_at, needs_approval } = preview.data;
  return (
    <section className="lr-auth-card" aria-labelledby="invite-server-name">
      <InviteServer
        server={server}
        tone={preview.data.code}
        lead={t("invite.invitedTo")}
        expiry={inviteExpiry(expires_at)}
      />
      <div className="auth-actions">
        {needs_approval ? (
          <p className="auth-lead">{t("invite.needsApproval")}</p>
        ) : null}
        <Link
          to="/register"
          search={back}
          className={buttonClass({ variant: "primary", size: "lg" })}
        >
          {t(
            needs_approval
              ? "invite.createAccountToRequest"
              : "invite.createAccount",
          )}
        </Link>
        <Link to="/login" search={back} className={buttonClass({ size: "lg" })}>
          {t("invite.signIn")}
        </Link>
        <OpenInDesktopApp code={code} variant="ghost" />
      </div>
    </section>
  );
}

function JoinInvite({ code }: { code: string }) {
  const t = useT(auth);
  const tc = useT(common);
  const navigate = useNavigate();
  const preview = useInvitePreview(code);
  const join = useJoinInvite();
  const joinFailure = join.error ? errorCode(join.error) : null;

  if (preview.isPending) {
    return <SkeletonCard className="invite-skeleton" />;
  }

  // A failed background refetch keeps the invite that is shown.
  if (!preview.data || (joinFailure && DEAD_INVITE.includes(joinFailure))) {
    const failure = joinFailure ?? errorCode(preview.error);
    return DEAD_INVITE.includes(failure) ? (
      <DeadInvite
        code={failure}
        text={
          failure === "not_found" ? t("invite.notFound") : errorMessage(failure)
        }
        reason={bannedReason(join.error) ?? bannedReason(preview.error)}
        wayOut={
          <Link to="/" className={buttonClass({ size: "lg" })}>
            {t("invite.toServers")}
          </Link>
        }
      />
    ) : (
      <InviteNotLoaded
        error={join.error ?? preview.error}
        pending={preview.isFetching}
        onRetry={() => void preview.refetch()}
        wayOut={
          <Link
            to="/"
            className={buttonClass({ variant: "ghost", size: "lg" })}
          >
            {t("invite.toServers")}
          </Link>
        }
      />
    );
  }

  const { server, member, expires_at, approval } = preview.data;

  return (
    <section className="lr-auth-card" aria-labelledby="invite-server-name">
      <InviteServer
        server={server}
        tone={server.id}
        lead={member ? t("invite.alreadyMember") : t("invite.invitedTo")}
        expiry={member ? null : inviteExpiry(expires_at)}
      />
      <div className="auth-actions">
        {member ? (
          <Link
            to="/s/$serverId"
            params={{ serverId: server.id }}
            className={buttonClass({ variant: "primary", size: "lg" })}
          >
            {t("invite.toServer")}
          </Link>
        ) : approval ? (
          <JoinRequest code={code} serverId={server.id} approval={approval} />
        ) : (
          <form
            onSubmit={(event) => {
              event.preventDefault();
              join.mutate(code, {
                onSuccess: (server) =>
                  void navigate({
                    to: "/s/$serverId",
                    params: { serverId: server.id },
                    replace: true,
                  }),
              });
            }}
            className="flex flex-col gap-3"
          >
            <FormError
              message={join.error ? errorText(join.error) : null}
              reference={
                join.error instanceof ApiError
                  ? shownReference(join.error)
                  : null
              }
            />
            <SubmitButton
              size="lg"
              pending={join.isPending}
              pendingLabel={t("invite.joining")}
            >
              {t("invite.join")}
            </SubmitButton>
          </form>
        )}
        <OpenInDesktopApp code={code} />
        <Link to="/" className={buttonClass({ variant: "ghost", size: "lg" })}>
          {approval?.request ? t("invite.toServers") : tc("cancel")}
        </Link>
      </div>
    </section>
  );
}

/** The link leads to a request to join (GEL-153): the form, or how the one
 * sent before stands. */
function JoinRequest({
  code,
  serverId,
  approval,
}: {
  code: string;
  serverId: string;
  approval: InviteApproval;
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
        <Button
          size="lg"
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
      ) : approval.request === null ? (
        <RequestJoinForm
          asks={approval}
          request={request}
          lead={<p>{t("invite.needsApproval")}</p>}
        />
      ) : null}
    </>
  );
}

/** The app joins only after its own click on "Beitreten". */
function OpenInDesktopApp({
  code,
  variant,
}: {
  code: string;
  variant?: ButtonVariant;
}) {
  const t = useT(auth);
  const desktop = useInstallation((state) => state.desktop);
  if (!desktop) return null;
  return (
    <a
      href={desktopAppLink(location.host, `/invite/${code}`)}
      className={buttonClass({ variant, size: "lg" })}
    >
      {t("invite.openInDesktopApp")}
    </a>
  );
}

function InviteServer({
  server,
  tone,
  lead,
  expiry,
}: {
  server: Pick<
    InvitePreview["server"],
    "name" | "icon_url" | "banner_url" | "description" | "member_count"
  >;
  /** What picks the tile's tint: the server's id, where it is known. */
  tone: string;
  lead: string;
  expiry: string | null;
}) {
  const t = useT(auth);
  const people = t("invite.members", { count: server.member_count });
  return (
    <div className="invite-server">
      <ServerBannerImage url={server.banner_url} className="invite-banner" />
      <span
        aria-hidden="true"
        className="invite-tile"
        style={{ "--lr-tile": tileTint(tone) } as CSSProperties}
      >
        <ServerIconFace
          url={server.icon_url}
          fallback={initials(server.name)}
        />
      </span>
      <p>{lead}</p>
      <h1 id="invite-server-name">{server.name}</h1>
      {server.description ? (
        <p className="invite-description">{server.description}</p>
      ) : null}
      <p>{expiry ? `${people} · ${expiry}` : people}</p>
    </div>
  );
}

/** The preview did not load, or joins are paused: trying again can help. */
function InviteNotLoaded({
  error,
  pending,
  onRetry,
  wayOut,
}: {
  error: unknown;
  pending: boolean;
  onRetry: () => void;
  wayOut: ReactNode;
}) {
  const t = useT(auth);
  const tc = useT(common);
  return (
    <section className="lr-auth-card">
      <h1>
        {errorCode(error) === "joins_paused"
          ? t("invite.joinsPausedTitle")
          : t("invite.loadFailed")}
      </h1>
      <p role="alert" className="auth-lead">
        {errorText(error)}
      </p>
      <div className="auth-actions">
        <Button
          variant="primary"
          size="lg"
          pending={pending}
          pendingLabel={tc("loading")}
          onClick={onRetry}
        >
          {tc("tryAgain")}
        </Button>
        {wayOut}
      </div>
    </section>
  );
}

function DeadInvite({
  code,
  text,
  reason = null,
  wayOut,
}: {
  /** The answer, where it says which kind of dead. */
  code?: ApiErrorCode;
  text: string;
  /** Why the visitor is banned, if the moderator said. */
  reason?: string | null;
  wayOut: ReactNode;
}) {
  const t = useT(auth);
  return (
    <section className="lr-auth-card">
      <h1>
        {code === "banned" ? t("invite.bannedTitle") : t("invite.deadTitle")}
      </h1>
      <div role="alert" className="auth-result">
        <p>{text}</p>
        {/* A new link to a server you may not enter, or one the operator
            blocked, would not help either. */}
        {code === "banned" ? (
          <>
            {reason ? <p>{t("invite.bannedReason", { reason })}</p> : null}
            <p className="auth-quiet">{t("invite.bannedLift")}</p>
          </>
        ) : code === "server_blocked" ? null : (
          <p className="auth-quiet">{t("invite.askForNew")}</p>
        )}
      </div>
      <div className="auth-actions">{wayOut}</div>
    </section>
  );
}
