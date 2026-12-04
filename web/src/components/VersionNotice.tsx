// What a tab shows when the server runs another version than its own
// (GEL-283, `serverVersion.ts`): a pill offering a reload, or, for a tab the
// server no longer supports, a card in place of the page.

import type { ReactNode } from "react";

import { AuthFrame } from "../pages/AuthLayout.tsx";
import { useVersionNotice, type VersionNotice } from "../serverVersion.ts";
import { useVoice } from "../voice/session.ts";
import { Button } from "./ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import "./version.css";

function reload(): void {
  window.location.reload();
}

/** Wraps the page: an unsupported tab sees only the card. */
export function VersionGate({ children }: { children: ReactNode }) {
  return (
    <VersionGateView notice={useVersionNotice()}>{children}</VersionGateView>
  );
}

export function VersionGateView({
  notice,
  children,
}: {
  notice: VersionNotice;
  children: ReactNode;
}) {
  return notice === "unsupported" ? <VersionUnsupportedView /> : children;
}

export function VersionUnsupportedView({
  onReload = reload,
}: {
  onReload?: () => void;
}) {
  const t = useT(shell);
  return (
    <AuthFrame>
      <section className="lr-auth-card" aria-labelledby="version-title">
        <h1 id="version-title">{t("version.unsupportedTitle")}</h1>
        <p className="auth-lead">{t("version.unsupported")}</p>
        <div className="auth-actions">
          <Button variant="primary" size="lg" onClick={onReload}>
            {t("version.reload")}
          </Button>
        </div>
      </section>
    </AuthFrame>
  );
}

/**
 * The offer to reload, under the top bar. During a call it only says so:
 * a reload would end the call.
 */
export function VersionNotice() {
  const notice = useVersionNotice();
  const inCall = useVoice((s) => s.status === "joined");
  return <VersionNoticeView show={notice === "reload"} inCall={inCall} />;
}

export function VersionNoticeView({
  show,
  inCall,
  onReload = reload,
}: {
  show: boolean;
  inCall: boolean;
  onReload?: () => void;
}) {
  const t = useT(shell);
  const text = t(inCall ? "version.newVersionInCall" : "version.newVersion");
  return (
    <div className="gel-version">
      {/* Only the sentence is announced: a live region holds no button
          (GEL-514), as the offer's below it. */}
      <p role="status" className="gel-version__announce">
        {show ? text : null}
      </p>
      {show ? (
        <div
          className={`gel-version__pill${inCall ? "" : " gel-version__pill--action"}`}
        >
          <p>{text}</p>
          {inCall ? null : (
            <Button size="sm" variant="primary" onClick={onReload}>
              {t("version.reload")}
            </Button>
          )}
        </div>
      ) : null}
    </div>
  );
}
