import { useMutation } from "@tanstack/react-query";
import { useSearch } from "@tanstack/react-router";
import { useState } from "react";

import { ApiError } from "../api/client.ts";
import { desktopHandoff, openApp } from "../auth/desktopHandoff.ts";
import { passkeysSupported } from "../auth/passkeys.ts";
import { passkeySignInFailure } from "../auth/rules.ts";
import { signInForDesktop } from "../auth/session.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { KeyIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";

/**
 * `/passkey-sign-in`: the desktop app's passkey sign-in (GEL-262), opened
 * in the system browser. The prompt starts from a click, which every
 * browser accepts; the page then goes on to the app.
 */
export function PasskeySignInPage() {
  const t = useT(auth);
  const tc = useT(common);
  const handoff = desktopHandoff(useSearch({ from: "/auth/passkey-sign-in" }));
  const { errors, setForm, fromError } = useFormErrors();
  const [leaving, setLeaving] = useState(false);
  const [broken, setBroken] = useState(handoff === null);

  const signIn = useMutation({
    mutationFn: signInForDesktop,
    onSuccess: (redirect) => {
      setLeaving(true);
      openApp(redirect);
    },
    onError: (error) => {
      // The API checks the app's fields as this page did.
      if (
        error instanceof ApiError &&
        Object.keys(error.fields).some((field) => field.startsWith("desktop."))
      ) {
        setBroken(true);
        return;
      }
      const cancelled = passkeySignInFailure(error);
      if (cancelled) setForm(cancelled);
      else fromError(error);
    },
  });

  const problem = broken
    ? t("passkeyDesktop.badLink")
    : passkeysSupported()
      ? null
      : t("passkeyDesktop.unsupported");

  return (
    <section className="lr-auth-card">
      <h1>{t("passkeyDesktop.title")}</h1>
      {problem || !handoff ? (
        <p role="alert" className="auth-lead">
          {problem}
        </p>
      ) : (
        <>
          <p className="auth-lead">{t("passkeyDesktop.lead")}</p>
          <div className="auth-form">
            <FormError message={errors.form} reference={errors.reference} />
            <Button
              size="lg"
              variant="primary"
              icon={<KeyIcon size={20} />}
              pending={signIn.isPending || leaving}
              pendingLabel={
                leaving ? t("passkeyDesktop.leaving") : t("passkey.waiting")
              }
              onClick={() => signIn.mutate(handoff)}
            >
              {errors.form ? tc("tryAgain") : t("passkey.signIn")}
            </Button>
          </div>
        </>
      )}
    </section>
  );
}
