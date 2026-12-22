// `/template/$code`: what a template link opens (GEL-142). It shows the
// channels and roles, and one click makes a server of one's own from them.
// The route leads a signed-out visitor through the sign-in and back here.

import { Link, useParams } from "@tanstack/react-router";
import { useState } from "react";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage, errorMessage } from "../auth/rules.ts";
import { useSession, useSessionProblems } from "../auth/session.ts";
import { LayoutPreview } from "../components/LayoutPreview.tsx";
import { CreateServerDialog } from "../components/ServerDialogs.tsx";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { SkeletonCard } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatDate } from "../i18n/format.ts";
import { desktopAppLink } from "../pwa/desktopApp.ts";
import { useInstallation } from "../pwa/install.ts";
import { useTemplatePreview } from "../servers/queries.ts";
import { AppPlaceholder } from "./AuthLayout.tsx";

export function TemplatePage() {
  const { code } = useParams({ from: "/auth/template/$code" });
  const signedIn = useSession((state) => state.status === "authenticated");
  const checkFailed = useSessionProblems((state) => state.bootstrap !== null);
  if (signedIn) return <Template code={code} />;
  // A failed check is shown by SessionRecoveryNotice instead.
  return checkFailed ? null : <AppPlaceholder />;
}

function Template({ code }: { code: string }) {
  const t = useT(servers);
  const ta = useT(auth);
  const tc = useT(common);
  const { data, error, isPending, isFetching, refetch } =
    useTemplatePreview(code);
  const desktop = useInstallation((state) => state.desktop);
  const [creating, setCreating] = useState(false);

  if (isPending) return <SkeletonCard className="invite-skeleton" />;
  if (!data) {
    const dead = error instanceof ApiError && error.code === "template_invalid";
    return (
      <section className="lr-auth-card">
        <h1>{dead ? t("template.deadTitle") : t("template.loadFailed")}</h1>
        <div role="alert" className="auth-result">
          <p>
            {error instanceof ApiError
              ? apiErrorMessage(error)
              : errorMessage("internal")}
          </p>
        </div>
        <div className="auth-actions">
          {dead ? null : (
            <Button
              variant="primary"
              size="lg"
              pending={isFetching}
              pendingLabel={tc("loading")}
              onClick={() => void refetch()}
            >
              {tc("tryAgain")}
            </Button>
          )}
          <Link
            to="/"
            className={buttonClass({
              variant: dead ? undefined : "ghost",
              size: "lg",
            })}
          >
            {ta("invite.toServers")}
          </Link>
        </div>
      </section>
    );
  }

  return (
    <section className="lr-auth-card" aria-labelledby="template-title">
      <h1 id="template-title">{t("template.title")}</h1>
      <p className="auth-lead mb-4">{t("template.lead")}</p>
      <LayoutPreview layout={data.layout} />
      <p className="auth-lead">
        {t("template.updated", {
          date: formatDate(data.updated_at, { dateStyle: "medium" }),
        })}
      </p>
      <div className="auth-actions">
        <Button variant="primary" size="lg" onClick={() => setCreating(true)}>
          {t("template.create")}
        </Button>
        {desktop ? (
          <a
            href={desktopAppLink(location.host, `/template/${code}`)}
            className={buttonClass({ size: "lg" })}
          >
            {ta("invite.openInDesktopApp")}
          </a>
        ) : null}
        <Link to="/" className={buttonClass({ variant: "ghost", size: "lg" })}>
          {tc("cancel")}
        </Link>
      </div>
      <CreateServerDialog
        template={code}
        open={creating}
        onClose={() => setCreating(false)}
      />
    </section>
  );
}
