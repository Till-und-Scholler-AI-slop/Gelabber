// `/invite/$code`: what an invite link opens. Signed out it shows the server
// and leads through register/login and back here (GEL-123); signed in the link
// opens "Server beitreten" over the open page (`routes.tsx`). On Windows and Linux the desktop app
// can open the same invite (GEL-312).

import { Link, useParams } from "@tanstack/react-router";
import { useEffect, type CSSProperties, type ReactNode } from "react";

import { ApiError, type ApiErrorCode } from "../api/client.ts";
import { errorText } from "../auth/errorText.ts";
import { useSession, useSessionProblems } from "../auth/session.ts";
import { tileInitials, tileTint } from "../components/initials.ts";
import { Redirect } from "../components/Redirect.tsx";
import {
  ServerBannerImage,
  ServerIconFace,
} from "../components/ServerIcon.tsx";
import { Button } from "../components/ui/Button.tsx";
import {
  buttonClass,
  type ButtonVariant,
} from "../components/ui/buttonClass.ts";
import { SkeletonCard } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { desktopAppLink } from "../pwa/desktopApp.ts";
import { useInstallation } from "../pwa/install.ts";
import { inviteExpiry } from "../servers/inviteCode.ts";
import { openJoinDialog } from "../servers/joinDialog.ts";
import { usePublicInvitePreview } from "../servers/queries.ts";
import type { InvitePreview } from "../servers/types.ts";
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

export function InvitePage() {
  const { code } = useParams({ from: "/auth/invite/$code" });
  const status = useSession((state) => state.status);
  const checkFailed = useSessionProblems((state) => state.bootstrap !== null);
  if (status === "authenticated") return <SignedInInvite code={code} />;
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

/** Signed in while the page was open: the same dialog the link opens for
 * whoever was before. */
function SignedInInvite({ code }: { code: string }) {
  useEffect(() => openJoinDialog(code), [code]);
  return <Redirect to="/" replace />;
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
          fallback={tileInitials(server.name)}
        />
      </span>
      <p>{lead}</p>
      <h1 id="invite-server-name">{server.name}</h1>
      {server.description ? (
        <p className="invite-description">{server.description}</p>
      ) : null}
      <p>{expiry ? `${people}, ${expiry}` : people}</p>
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

function DeadInvite({ text, wayOut }: { text: string; wayOut: ReactNode }) {
  const t = useT(auth);
  return (
    <section className="lr-auth-card">
      <h1>{t("invite.deadTitle")}</h1>
      <div role="alert" className="auth-result">
        <p>{text}</p>
        <p className="auth-quiet">{t("invite.askForNew")}</p>
      </div>
      <div className="auth-actions">{wayOut}</div>
    </section>
  );
}
