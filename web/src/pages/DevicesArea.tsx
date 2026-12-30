// Settings › Anmeldung & Sicherheit › Geräte.

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import {
  useEffect,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";

import { errorMessage, fieldMessage } from "../auth/rules.ts";
import {
  deviceLabel,
  failsInDialog,
  sessionLine,
  signOutDevices,
  useSessions,
  type DeviceSession,
} from "../auth/devices.ts";
import { startOidc, useSession } from "../auth/session.ts";
import {
  signInProvider,
  needsReauth,
  useSignInMethods,
  withoutFeedback,
  reopensSignOut,
  signOutReturn,
} from "../auth/signInMethods.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { ActionRow } from "../components/ActionRow.tsx";
import { SettingsGroup } from "../components/SettingsRows.tsx";
import { FormError } from "../components/FormError.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { focusRowAfterRemoval } from "../components/rowFocus.ts";
import { Modal } from "../components/Modal.tsx";
import { Button, GhostButton } from "../components/ui/Button.tsx";
import { Badge } from "../components/ui/Badge.tsx";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import "./settings.css";

import { SignInDeviceRow } from "./ApproveDevice.tsx";

/** What the account is signed in on: this device, which signs out in the
 * account menu and not here; the others, each with "Abmelden"; and a new
 * one, signed in with its code (GEL-266). */
export function DevicesArea() {
  const userId = useSession((state) => state.user?.id);
  return userId ? <Devices key={userId} userId={userId} /> : null;
}

export function Devices({ userId }: { userId: string }) {
  const t = useT(account);
  const query = useSessions(userId);
  const reopen = useReopenedSignOut();
  const list = useRef<HTMLUListElement>(null);
  // The row being signed out, whose button focus leaves with it.
  const leaving = useRef<{ id: string; index: number } | null>(null);
  useEffect(() => {
    const gone = leaving.current;
    if (!gone || !query.data || !list.current) return;
    if (query.data.some((session) => session.id === gone.id)) return;
    leaving.current = null;
    focusRowAfterRemoval(list.current, gone.index);
  }, [query.data]);
  if (!query.data)
    return (
      <SettingsGroup>
        <ul>
          <li>
            {query.isError ? (
              <LoadError
                message={t("devices.loadFailed")}
                pending={query.isFetching}
                onRetry={() => void query.refetch()}
              />
            ) : (
              <SkeletonRows count={3} />
            )}
          </li>
          {/* Signing in a new device needs no list. */}
          <SignInDeviceRow userId={userId} />
        </ul>
      </SettingsGroup>
    );
  const others = query.data.filter((session) => !session.current);
  return (
    <>
      <SettingsGroup title={t("devices.current")}>
        <ul>
          {query.data
            .filter((session) => session.current)
            .map((session) => (
              <ActionRow
                key={session.id}
                title={deviceLabel(session)}
                hint={sessionLine(session)}
              />
            ))}
        </ul>
      </SettingsGroup>
      <SettingsGroup
        title={t("devices.otherTitle")}
        hint={others.length > 0 ? t("devices.unknownHint") : null}
      >
        <ul ref={list}>
          {others.map((session, index) => (
            <OtherDeviceRow
              key={session.id}
              userId={userId}
              session={session}
              reopen={reopen === session.id}
              onSignOut={() => {
                leaving.current = { id: session.id, index };
              }}
            />
          ))}
          {others.length > 1 ? (
            <OtherDevicesRow userId={userId} reopen={reopen === "others"} />
          ) : null}
          <SignInDeviceRow userId={userId} />
        </ul>
      </SettingsGroup>
    </>
  );
}

/** Back from "Mit … bestätigen" in a sign-out (GEL-139): whose dialog is
 * open again. Read once; it leaves the address, so a reload does not open it
 * another time. */
function useReopenedSignOut(): string | null {
  const search = useSearch({ strict: false });
  const navigate = useNavigate();
  const [reopen] = useState(() => reopensSignOut(search));
  const marked = "sign_out" in search;
  useEffect(() => {
    if (marked)
      void navigate({
        to: ".",
        search: withoutFeedback,
        replace: true,
        resetScroll: false,
      });
  }, [marked, navigate]);
  return reopen;
}

/** Another device: "Abmelden" asks for the password first. */
export function OtherDeviceRow({
  userId,
  session,
  reopen = false,
  onSignOut = () => {},
  initialFailed = false,
}: {
  userId: string;
  session: DeviceSession;
  /** Opens with the dialog, back from "Mit … bestätigen". */
  reopen?: boolean;
  onSignOut?: () => void;
  /** Opens with the failure line and "Erneut versuchen" (for tests). */
  initialFailed?: boolean;
}) {
  const t = useT(account);
  const label = deviceLabel(session);
  return (
    <SignOutRow
      userId={userId}
      target={session}
      title={label}
      badge={
        // The sign-in the owner was mailed about (GEL-254).
        session.new ? <Badge tone="accent">{t("devices.new")}</Badge> : null
      }
      hint={sessionLine(session)}
      dialogTitle={t("devices.one.title", { device: label })}
      failedMessage={t("devices.one.failed")}
      onSignOut={onSignOut}
      reopen={reopen}
      initialFailed={initialFailed}
    />
  );
}

/** "Alle anderen Geräte abmelden", as the last row of the devices. This
 * device stays signed in. */
export function OtherDevicesRow({
  userId,
  reopen = false,
  initialFailed = false,
}: {
  userId: string;
  /** Opens with the dialog, back from "Mit … bestätigen". */
  reopen?: boolean;
  /** Opens with the failure line and "Erneut versuchen" (for tests). */
  initialFailed?: boolean;
}) {
  const t = useT(account);
  return (
    <SignOutRow
      userId={userId}
      target="others"
      title={t("devices.others")}
      dialogTitle={t("devices.others.title")}
      failedMessage={t("devices.others.failed")}
      onSignOut={() => {}}
      reopen={reopen}
      initialFailed={initialFailed}
    />
  );
}

/**
 * A row whose button signs out other devices after the password dialog.
 * A wrong password or a needed fresh sign-in stays in the dialog. Any other
 * failure closes it and says on the row that the devices are still signed
 * in, and the button becomes "Erneut versuchen", which sends the same
 * confirmation again; the person stays on the page.
 */
function SignOutRow({
  userId,
  target,
  title,
  badge,
  hint,
  dialogTitle,
  failedMessage,
  onSignOut,
  reopen,
  initialFailed,
}: {
  userId: string;
  target: SignOutTarget;
  title: string;
  badge?: ReactNode;
  hint?: string;
  dialogTitle: string;
  failedMessage: string;
  onSignOut: () => void;
  reopen: boolean;
  initialFailed: boolean;
}) {
  const t = useT(account);
  const tc = useT(common);
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(reopen);
  const [failed, setFailed] = useState(initialFailed);
  // The confirmation the failed request sent, for "Erneut versuchen".
  const kept = useRef("");

  const retry = useMutation({
    mutationFn: () => signOutDevices(target, kept.current, userId, queryClient),
    onSuccess: () => {
      kept.current = "";
      setFailed(false);
    },
    onError: (error) => {
      // The password no longer holds (or a fresh sign-in is due): ask again.
      if (failsInDialog(error)) {
        kept.current = "";
        setFailed(false);
        setOpen(true);
      }
    },
  });

  return (
    <ActionRow
      title={title}
      badge={badge}
      hint={hint}
      status={failed ? { tone: "error", message: failedMessage } : null}
      action={(describedBy) => (
        <Button
          size="sm"
          aria-describedby={describedBy}
          pending={retry.isPending}
          pendingLabel={t("devices.signingOut")}
          onClick={() => {
            if (failed) {
              onSignOut();
              retry.mutate();
            } else setOpen(true);
          }}
        >
          {failed ? tc("tryAgain") : t("devices.signOut")}
        </Button>
      )}
    >
      <SignOutDialog
        userId={userId}
        target={target}
        title={dialogTitle}
        lead={target === "others" ? t("devices.others.hint") : null}
        open={open}
        onClose={() => setOpen(false)}
        onSending={onSignOut}
        onFailed={(confirmation) => {
          kept.current = confirmation;
          setFailed(true);
        }}
      />
    </ActionRow>
  );
}

/** What a sign-out from the device list ends: one other device, or all. */
type SignOutTarget = Pick<DeviceSession, "id"> | "others";

/**
 * Confirms signing out other devices: the current password, or for an
 * account without one nothing to type, but the API may first want a fresh
 * sign-in through the provider ("Mit … bestätigen").
 */
export function SignOutDialog({
  userId,
  target,
  title,
  lead,
  open,
  onClose,
  onSending = () => {},
  onFailed,
  initialReauth = false,
}: {
  userId: string;
  target: SignOutTarget;
  title: string;
  lead: string | null;
  open: boolean;
  onClose: () => void;
  onSending?: () => void;
  /** The request failed for another reason than the confirmation; the
   * dialog has closed. */
  onFailed: (confirmation: string) => void;
  /** Opens on the "confirm it is you" step (for tests and previews). */
  initialReauth?: boolean;
}) {
  const t = useT(account);
  const ts = useT(settings);
  const tc = useT(common);
  const ta = useT(auth);
  const queryClient = useQueryClient();
  const methods = useSignInMethods(userId).data;
  // Until the methods are known, ask for the password as before sign-in.
  const hasPassword = methods?.password ?? true;
  const provider = methods ? signInProvider(methods) : null;
  const form = useRef<HTMLFormElement>(null);
  const [password, setPassword] = useState("");
  const [reauth, setReauth] = useState(initialReauth);
  const { errors, clear, clearField, setFields, fromError } =
    useFormErrors(form);

  const reset = () => {
    setPassword("");
    setReauth(false);
    clear();
  };
  const close = () => {
    reset();
    onClose();
  };

  const signOut = useMutation({
    mutationFn: (confirmation: string) =>
      signOutDevices(target, confirmation, userId, queryClient),
    onSuccess: close,
    onError: (error, confirmation) => {
      if (needsReauth(error)) {
        clear();
        setReauth(true);
        return;
      }
      if (failsInDialog(error)) {
        fromError(error);
        return;
      }
      if (error instanceof DOMException && error.name === "AbortError") return;
      close();
      onFailed(confirmation);
    },
  });

  const confirm = useMutation({
    mutationFn: (id: string) =>
      startOidc(id, { purpose: "sign_in", redirect: signOutReturn(target) }),
    onError: fromError,
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (signOut.isPending) return;
    if (hasPassword && password.length === 0) {
      setFields({
        current_password: fieldMessage("current_password", "required"),
      });
      return;
    }
    onSending();
    signOut.mutate(hasPassword ? password : "");
  };

  return (
    <Modal open={open} onClose={close} title={title} dirty={password !== ""}>
      <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
        {lead ? <p className="settings-hint">{lead}</p> : null}
        {hasPassword ? (
          <PasswordField
            id="sign_out_current_password"
            label={ts("security.currentPassword")}
            autoComplete="current-password"
            value={password}
            onChange={(event) => {
              setPassword(event.target.value);
              clearField("current_password");
            }}
            error={errors.fields.current_password}
            hint={t("devices.confirm.password")}
          />
        ) : null}
        {reauth ? (
          <div role="alert" className="settings-row-note">
            <p>{errorMessage("reauth_required")}</p>
            {provider ? (
              <Button
                size="sm"
                className="settings-signin-reauth"
                pending={confirm.isPending}
                pendingLabel={ta("oidc.redirecting", {
                  provider: provider.name,
                })}
                onClick={() => confirm.mutate(provider.id)}
              >
                {ts("security.signIn.reauth", { provider: provider.name })}
              </Button>
            ) : null}
          </div>
        ) : null}
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          <Button
            type="submit"
            variant="danger"
            pending={signOut.isPending}
            pendingLabel={t("devices.signingOut")}
          >
            {t("devices.signOut")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
