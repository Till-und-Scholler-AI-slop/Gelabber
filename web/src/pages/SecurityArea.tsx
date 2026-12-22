// Einstellungen → Sicherheit: the section "Anmeldung" with the password,
// one row per sign-in provider (#518), the passkeys (GEL-262) and the
// authenticator app (GEL-258), "Angemeldete Geräte" with one row
// per signed-in device, signing in a new one (GEL-266) and signing out all
// the others (GEL-139), and
// "Kontodaten" with the data export, deactivating the account (GEL-287) and
// deleting it (#519).

import {
  useMutation,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";

import {
  leaveAccount,
  onDeletionRefused,
  ownedServers,
  submitDeletion,
  useDeletionTerms,
  type OwnedServer,
} from "../account/deletion.ts";
import { EmailRow } from "../account/EmailRow.tsx";
import { ExportRow } from "../account/ExportRow.tsx";
import { OwnedServersDialog } from "../account/OwnedServers.tsx";
import { UploadQuotaSection } from "../account/uploadQuota.tsx";
import { ApiError, type AccountEnd } from "../api/client.ts";
import {
  apiErrorMessage,
  errorMessage,
  fieldMessage,
  oidcErrorMessage,
  validatePassword,
} from "../auth/rules.ts";
import {
  deviceLabel,
  failsInDialog,
  sessionLine,
  sessionsKey,
  signOutDevices,
  signOutHere,
  useSessions,
  type DeviceSession,
} from "../auth/devices.ts";
import {
  changePassword,
  disconnectProvider,
  setPassword,
  startOidc,
  useSession,
  type AccountConfirmation,
} from "../auth/session.ts";
import {
  DEACTIVATE_ACCOUNT_RETURN,
  DELETE_ACCOUNT_RETURN,
  twoFactorOn,
  reopensDeactivation,
  reopensDeletion,
  oidcErrorRows,
  signInFeedback,
  signInMethodsKey,
  disconnectConfirm,
  keepsASignIn,
  signInProvider,
  needsFreshSignIn,
  needsReauth,
  SET_PASSWORD_RETURN,
  useSignInMethods,
  withPassword,
  withoutFeedback,
  type SignInFeedback,
  reopensSignOut,
  signOutReturn,
} from "../auth/signInMethods.ts";
import type { AuthProvider, SignInMethods } from "../auth/types.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { StepUpCodeField } from "../auth/StepUpCodeField.tsx";
import { useStepUpCode } from "../auth/useStepUpCode.ts";
import { ActionRow } from "../components/ActionRow.tsx";
import { confirmAction } from "../components/confirm.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { focusRowAfterRemoval } from "../components/rowFocus.ts";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Badge } from "../components/ui/Badge.tsx";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { RadioCard } from "../components/ui/RadioCard.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import {
  useInlineStatus,
  type InlineStatusValue,
} from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { formatDate } from "../i18n/format.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { useServers } from "../servers/queries.ts";
import { useSettingsSection } from "./settingsSection.ts";
import { SignInDeviceRow } from "./ApproveDevice.tsx";
import { PasskeyRows } from "./Passkeys.tsx";
import { TwoFactorRow } from "./TwoFactor.tsx";
import "./settings.css";

/** Settings area "Sicherheit". */
export function SecurityArea() {
  const user = useSession((state) => state.user);
  if (!user) return null;
  return <AccountSecurity key={user.id} userId={user.id} email={user.email} />;
}

/** The address (GEL-273), the sign-in methods (#518) and the signed-in devices (#519). */
function AccountSecurity({ userId, email }: { userId: string; email: string }) {
  return (
    <>
      <EmailRow userId={userId} email={email} />
      <SignInSection userId={userId} />
      <DevicesSection userId={userId} />
      <UploadQuotaSection userId={userId} />
      <AccountDataSection userId={userId} />
    </>
  );
}

/** The section "Anmeldung", with the rows once the methods are known. */
export function SignInSection({ userId }: { userId: string }) {
  const t = useT(settings);
  const query = useSignInMethods(userId);
  const feedback = useSignInFeedback();
  return (
    <section
      className="settings-group settings-action-section"
      aria-labelledby="sign-in-heading"
    >
      <h3 id="sign-in-heading" className="settings-group-title">
        {t("security.signIn.title")}
      </h3>
      {query.data ? (
        <SignInRows userId={userId} methods={query.data} feedback={feedback} />
      ) : query.isError ? (
        <LoadError
          message={t("security.signIn.loadFailed")}
          pending={query.isFetching}
          onRetry={() => void query.refetch()}
        />
      ) : (
        <SkeletonRows count={2} />
      )}
    </section>
  );
}

/**
 * What a provider flow reported on arrival. It is read once and the
 * parameters leave the address, so a reload or a later visit from the
 * history does not show it again.
 */
function useSignInFeedback(): SignInFeedback {
  const search = useSearch({ strict: false });
  const navigate = useNavigate();
  // Back from "Mit … bestätigen" in a device sign-out (GEL-139).
  const signingOut = "sign_out" in search;
  const [feedback] = useState(() => signInFeedback(search));
  const reported =
    "connected" in search ||
    "oidc_error" in search ||
    "delete" in search ||
    "deactivate" in search ||
    "change_email" in search ||
    "set_password" in search ||
    "set_up_authenticator" in search ||
    "add_passkey" in search;
  useEffect(() => {
    if (!reported && !signingOut) return;
    void navigate({
      to: ".",
      search: withoutFeedback,
      replace: true,
      resetScroll: false,
    });
  }, [reported, signingOut, navigate]);
  return feedback;
}

export function SignInRows({
  userId,
  methods,
  feedback = {},
}: {
  userId: string;
  methods: SignInMethods;
  feedback?: SignInFeedback;
}) {
  const t = useT(settings);
  const errorRows = feedback.oidcError ? oidcErrorRows(methods) : [];
  return (
    <ul className="settings-action-list">
      <PasswordRow
        userId={userId}
        methods={methods}
        reopen={feedback.setPassword === true}
      />
      {methods.providers.map((provider) => (
        <ProviderRow
          key={provider.id}
          userId={userId}
          provider={provider}
          methods={methods}
          feedback={
            feedback.connected === provider.id
              ? {
                  tone: "success",
                  message: t("security.signIn.provider.justConnected", {
                    provider: provider.name,
                  }),
                }
              : feedback.oidcError && errorRows.includes(provider.id)
                ? {
                    tone: "error",
                    message: oidcErrorMessage(feedback.oidcError),
                  }
                : null
          }
        />
      ))}
      <PasskeyRows
        userId={userId}
        methods={methods}
        reopen={feedback.addPasskey === true}
      />
      <TwoFactorRow
        userId={userId}
        methods={methods}
        reopen={feedback.setUpAuthenticator === true}
      />
    </ul>
  );
}

function PasswordRow({
  userId,
  methods,
  reopen,
}: {
  userId: string;
  methods: SignInMethods;
  /** Back from the fresh sign-in Festlegen asked for: open it again. */
  reopen: boolean;
}) {
  const t = useT(settings);
  const queryClient = useQueryClient();
  const sessions = useSessions(userId).data;
  const [open, setOpen] = useState(() => reopen && !methods.password);
  // Decided as the dialog opens, so it does not change while typing.
  const [confirmFirst, setConfirmFirst] = useState(false);
  const { status, show } = useInlineStatus();
  const provider = signInProvider(methods);
  const twoFactor = twoFactorOn(methods);
  // A new password ends every other session, so the device list is stale,
  // and it may have used up a recovery code.
  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: sessionsKey(userId) });
    if (twoFactor)
      void queryClient.invalidateQueries({
        queryKey: signInMethodsKey(userId),
      });
  };
  const hint = methods.password
    ? t("security.signIn.password.hint")
    : provider
      ? t("security.signIn.password.none", { provider: provider.name })
      : t("security.signIn.password.unset");
  return (
    <ActionRow
      section="password"
      title={t("security.signIn.password")}
      hint={hint}
      status={status}
      action={(describedBy) => (
        <Button
          size="sm"
          aria-describedby={describedBy}
          onClick={() => {
            show(null);
            setConfirmFirst(
              !methods.password && needsFreshSignIn(sessions, Date.now()),
            );
            setOpen(true);
          }}
        >
          {methods.password
            ? t("security.signIn.password.change")
            : t("security.signIn.password.set")}
        </Button>
      )}
    >
      {methods.password ? (
        <ChangePasswordDialog
          open={open}
          twoFactor={twoFactor}
          onClose={() => setOpen(false)}
          onChanged={() => {
            refresh();
            show({ tone: "success", message: t("security.changed") });
          }}
        />
      ) : (
        <SetPasswordDialog
          userId={userId}
          provider={provider}
          open={open}
          confirmFirst={confirmFirst}
          twoFactor={twoFactor}
          onClose={() => setOpen(false)}
          onSet={() => {
            refresh();
            show({
              tone: "success",
              message: t("security.signIn.password.setDone"),
            });
          }}
        />
      )}
    </ActionRow>
  );
}

/** "Ändern": today's current and new password form, in a dialog. */
export function ChangePasswordDialog({
  open,
  twoFactor = false,
  onClose,
  onChanged,
}: {
  open: boolean;
  /** Two-factor sign-in is on, so a code is asked too (GEL-258). */
  twoFactor?: boolean;
  onClose: () => void;
  onChanged: () => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const [currentPassword, setCurrentPassword] = useState("");
  const [password, setNewPassword] = useState("");
  const code = useStepUpCode(twoFactor);
  const { errors, clear, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);

  const close = () => {
    setCurrentPassword("");
    setNewPassword("");
    code.reset();
    clear();
    onClose();
  };

  const mutation = useMutation({
    mutationFn: () => changePassword(currentPassword, password, code.sent),
    onSuccess: () => {
      close();
      onChanged();
    },
    onError: (error) => {
      code.noteError(error);
      fromError(error);
    },
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const fields: Record<string, string> = {};
    if (currentPassword.length === 0)
      fields.current_password = fieldMessage("current_password", "required");
    const passwordCode = validatePassword(password);
    if (passwordCode) fields.password = fieldMessage("password", passwordCode);
    if (code.missing) fields.code = fieldMessage("code", "required");
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    mutation.mutate();
  };

  return (
    <Modal
      open={open}
      onClose={close}
      title={t("security.change")}
      dirty={currentPassword !== "" || password !== "" || code.value !== ""}
    >
      <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
        <PasswordField
          id="current_password"
          label={t("security.currentPassword")}
          autoComplete="current-password"
          value={currentPassword}
          onChange={(event) => {
            setCurrentPassword(event.target.value);
            clearField("current_password");
          }}
          error={errors.fields.current_password}
        />
        <PasswordField
          id="new_password"
          label={t("security.newPassword")}
          autoComplete="new-password"
          value={password}
          onChange={(event) => {
            setNewPassword(event.target.value);
            clearField("password");
          }}
          error={errors.fields.password}
          hint={t("security.newPasswordHint")}
        />
        <StepUpCodeField
          code={code}
          error={errors.fields.code}
          onChange={() => clearField("code")}
        />
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          <SubmitButton
            pending={mutation.isPending}
            cooldown={cooldown}
            pendingLabel={t("security.changing")}
          >
            {t("security.change")}
          </SubmitButton>
        </div>
      </form>
    </Modal>
  );
}

/**
 * "Festlegen": the first password of an account that signs in through a
 * provider. The API wants a recent sign-in for it. When this device's
 * sign-in is already too old, the dialog asks for a fresh one through the
 * provider first and opens again on the way back, so the password is typed
 * once (GEL-80); when the API says so after a submit, it asks the same.
 */
export function SetPasswordDialog({
  userId,
  provider,
  open,
  onClose,
  onSet,
  twoFactor = false,
  confirmFirst = false,
  initialReauth = false,
}: {
  userId: string;
  provider: AuthProvider | null;
  open: boolean;
  onClose: () => void;
  onSet: () => void;
  /** Two-factor sign-in is on, so a code is asked too (GEL-258). */
  twoFactor?: boolean;
  /** The sign-in is too old: ask for a fresh one before the password. */
  confirmFirst?: boolean;
  /** Opens as after `reauth_required` (for tests and previews). */
  initialReauth?: boolean;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const ta = useT(auth);
  const queryClient = useQueryClient();
  const form = useRef<HTMLFormElement>(null);
  const [password, setNewPassword] = useState("");
  const [reauth, setReauth] = useState(initialReauth);
  const code = useStepUpCode(twoFactor);
  const { errors, clear, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);

  const close = () => {
    setNewPassword("");
    code.reset();
    setReauth(false);
    clear();
    onClose();
  };

  const mutation = useMutation({
    mutationFn: () => setPassword(password, code.sent),
    onSuccess: () => {
      markPasswordSet(queryClient, userId);
      close();
      onSet();
    },
    onError: (error) => {
      if (needsReauth(error)) {
        clear();
        setReauth(true);
        return;
      }
      code.noteError(error);
      fromError(error);
    },
  });

  const confirm = useMutation({
    mutationFn: (id: string) =>
      startOidc(id, { purpose: "sign_in", redirect: SET_PASSWORD_RETURN }),
    onError: fromError,
  });
  const confirming = reauth || confirmFirst;

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (confirming) return;
    const fields: Record<string, string> = {};
    const passwordCode = validatePassword(password);
    if (passwordCode) fields.password = fieldMessage("password", passwordCode);
    if (code.missing) fields.code = fieldMessage("code", "required");
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    mutation.mutate();
  };

  return (
    <Modal
      open={open}
      onClose={close}
      title={t("security.signIn.password.setTitle")}
      dirty={password !== "" || code.value !== ""}
    >
      <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
        {confirming ? (
          // The password field waits until after the fresh sign-in: what
          // was typed here would be lost on the way to the provider.
          <div
            role={reauth ? "alert" : undefined}
            className="settings-row-note"
          >
            <p>
              {provider
                ? t("security.signIn.password.reauthLead", {
                    provider: provider.name,
                  })
                : errorMessage("reauth_required")}
            </p>
            {provider ? (
              <Button
                size="sm"
                className="settings-signin-reauth"
                initialFocus
                pending={confirm.isPending}
                pendingLabel={ta("oidc.redirecting", {
                  provider: provider.name,
                })}
                onClick={() => confirm.mutate(provider.id)}
              >
                {t("security.signIn.reauth", { provider: provider.name })}
              </Button>
            ) : null}
          </div>
        ) : (
          <>
            <PasswordField
              id="new_password"
              label={t("security.newPassword")}
              autoComplete="new-password"
              value={password}
              onChange={(event) => {
                setNewPassword(event.target.value);
                clearField("password");
              }}
              error={errors.fields.password}
              hint={t("security.newPasswordHint")}
            />
            <StepUpCodeField
              code={code}
              error={errors.fields.code}
              onChange={() => clearField("code")}
            />
          </>
        )}
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          {confirming ? null : (
            <SubmitButton
              pending={mutation.isPending}
              pendingLabel={t("security.signIn.password.setting")}
              cooldown={cooldown}
            >
              {t("security.signIn.password.setSubmit")}
            </SubmitButton>
          )}
        </div>
      </form>
    </Modal>
  );
}

function markPasswordSet(queryClient: QueryClient, userId: string) {
  queryClient.setQueryData<SignInMethods>(
    signInMethodsKey(userId),
    withPassword,
  );
}

type ProviderMethod = SignInMethods["providers"][number];

function ProviderRow({
  userId,
  provider,
  methods,
  feedback,
}: {
  userId: string;
  provider: ProviderMethod;
  methods: SignInMethods;
  /** What the last link flow reported, until this row does something. */
  feedback: InlineStatusValue;
}) {
  const t = useT(settings);
  const ta = useT(auth);
  const queryClient = useQueryClient();
  const [dialog, setDialog] = useState(false);
  const [acted, setActed] = useState(false);
  const hasPassword = methods.password;
  // Trennen stays focusable while it is off, so its tooltip can say why.
  const locked = !keepsASignIn(methods, { provider: provider.id });
  const lockedTip = useTooltip({
    label: methods.passkeys.available
      ? t("security.signIn.provider.disconnectNeedsPasswordOrPasskey")
      : t("security.signIn.provider.disconnectNeedsPassword"),
    disabled: !locked,
  });
  const { status, show } = useInlineStatus();
  const report = (next: InlineStatusValue) => {
    setActed(true);
    show(next);
  };

  const disconnect = useMutation({
    mutationFn: () => disconnectProvider(provider.id),
    onSuccess: (methods) => {
      queryClient.setQueryData(signInMethodsKey(userId), methods);
      report({
        tone: "success",
        message: t("security.signIn.provider.disconnected"),
      });
    },
    onError: (error) => {
      const message = failureMessage(error);
      if (message) report({ tone: "error", message });
    },
  });

  // Without a password the provider is left at once: there is nothing
  // to confirm with.
  const connect = useMutation({
    mutationFn: () => startOidc(provider.id, { purpose: "link" }),
    onError: (error) => {
      const message = failureMessage(error);
      if (message) report({ tone: "error", message });
    },
  });

  const onDisconnect = async () => {
    report(null);
    if (!(await confirmAction(disconnectConfirm(provider.name)))) return;
    disconnect.mutate();
  };

  const onConnect = () => {
    report(null);
    if (hasPassword) setDialog(true);
    else connect.mutate();
  };

  return (
    <ActionRow
      title={provider.name}
      hint={
        provider.connected
          ? t("security.signIn.provider.connected", {
              email: provider.connected.email,
              date: formatDate(provider.connected.since),
            })
          : t("security.signIn.provider.notConnected")
      }
      status={acted ? status : feedback}
      action={(describedBy) =>
        provider.connected ? (
          <>
            <Button
              {...(locked ? lockedTip.trigger : {})}
              size="sm"
              aria-describedby={describedBy}
              aria-disabled={locked ? "true" : undefined}
              pending={disconnect.isPending}
              pendingLabel={t("security.signIn.provider.disconnecting")}
              onClick={() => {
                if (!locked) void onDisconnect();
              }}
            >
              {t("security.signIn.provider.disconnect")}
            </Button>
            {lockedTip.tooltip}
          </>
        ) : provider.configured ? (
          <Button
            size="sm"
            aria-describedby={describedBy}
            pending={connect.isPending}
            pendingLabel={ta("oidc.redirecting", { provider: provider.name })}
            onClick={onConnect}
          >
            {t("security.signIn.provider.connect")}
          </Button>
        ) : null
      }
    >
      {hasPassword && !provider.connected ? (
        <ConnectProviderDialog
          provider={provider}
          open={dialog}
          onClose={() => setDialog(false)}
        />
      ) : null}
    </ActionRow>
  );
}

/**
 * "Verbinden" on an account with a password: the API wants it before a
 * provider account is attached, then the page leaves for the provider.
 */
export function ConnectProviderDialog({
  provider,
  open,
  onClose,
}: {
  provider: AuthProvider;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const ta = useT(auth);
  const form = useRef<HTMLFormElement>(null);
  const leadId = useId();
  const [currentPassword, setCurrentPassword] = useState("");
  const { errors, clear, clearField, setFields, fromError } =
    useFormErrors(form);
  const params = { provider: provider.name };

  const close = () => {
    setCurrentPassword("");
    clear();
    onClose();
  };

  const mutation = useMutation({
    mutationFn: () =>
      startOidc(provider.id, { purpose: "link", currentPassword }),
    onError: fromError,
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (currentPassword.length === 0) {
      setFields({
        current_password: fieldMessage("current_password", "required"),
      });
      return;
    }
    mutation.mutate();
  };

  return (
    <Modal
      open={open}
      onClose={close}
      title={t("security.signIn.connect.title", params)}
      describedBy={leadId}
      dirty={currentPassword !== ""}
    >
      <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
        <p id={leadId} className="settings-hint">
          {t("security.signIn.connect.lead", params)}
        </p>
        <PasswordField
          id="link_current_password"
          label={t("security.currentPassword")}
          autoComplete="current-password"
          value={currentPassword}
          onChange={(event) => {
            setCurrentPassword(event.target.value);
            clearField("current_password");
          }}
          error={errors.fields.current_password}
        />
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          <SubmitButton
            pending={mutation.isPending}
            pendingLabel={ta("oidc.redirecting", params)}
          >
            {t("security.signIn.connect.submit", params)}
          </SubmitButton>
        </div>
      </form>
    </Modal>
  );
}

/**
 * The section "Angemeldete Geräte": a hint for a device nobody knows, one
 * row per session in the API's order, then "Alle anderen Geräte abmelden"
 * once the list has another device (GEL-139).
 */
export function DevicesSection({ userId }: { userId: string }) {
  const t = useT(account);
  const query = useSessions(userId);
  const search = useSearch({ strict: false });
  // Back from "Mit … bestätigen": that sign-out dialog is open again. The
  // sign-in section's feedback hook takes `sign_out` out of the address,
  // so it is read once here, before the list has loaded.
  const [reopen] = useState(() => reopensSignOut(search));
  const list = useRef<HTMLUListElement>(null);
  const heading = useSettingsSection<HTMLHeadingElement>("devices");
  // The row being signed out, whose button focus leaves with it.
  const leaving = useRef<{ id: string; index: number } | null>(null);
  useEffect(() => {
    const gone = leaving.current;
    if (!gone || !query.data || !list.current) return;
    if (query.data.some((session) => session.id === gone.id)) return;
    leaving.current = null;
    focusRowAfterRemoval(list.current, gone.index);
  }, [query.data]);
  const others = query.data?.some((session) => !session.current) ?? false;
  return (
    <section
      className="settings-group settings-action-section"
      aria-labelledby={heading.id}
    >
      <h3 {...heading} className="settings-group-title">
        {t("devices.title")}
      </h3>
      <p className="settings-hint">{t("devices.unknownHint")}</p>
      <ul ref={list} className="settings-action-list">
        {query.data ? (
          query.data.map((session, index) => (
            <DeviceRow
              key={session.id}
              userId={userId}
              session={session}
              reopen={reopen === session.id}
              onSignOut={() => {
                leaving.current = { id: session.id, index };
              }}
            />
          ))
        ) : (
          <li className="settings-action-list__state">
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
        )}
        <SignInDeviceRow userId={userId} />
        {others ? (
          <OtherDevicesRow userId={userId} reopen={reopen === "others"} />
        ) : null}
      </ul>
    </section>
  );
}

function DeviceRow({
  userId,
  session,
  reopen,
  onSignOut,
}: {
  userId: string;
  session: DeviceSession;
  reopen: boolean;
  onSignOut: () => void;
}) {
  if (session.current) return <ThisDeviceRow session={session} />;
  return (
    <OtherDeviceRow
      userId={userId}
      session={session}
      reopen={reopen}
      onSignOut={onSignOut}
    />
  );
}

/** This device's row: "Abmelden" signs out here, as the user panel does. */
function ThisDeviceRow({ session }: { session: DeviceSession }) {
  const t = useT(account);
  const navigate = useNavigate();
  const { status, show } = useInlineStatus();

  const signOut = useMutation({
    mutationFn: signOutHere,
    onSuccess: (result) => {
      if (result === "signedOutHere") void navigate({ to: "/login" });
    },
    onError: (error) => {
      const message = failureMessage(error);
      if (message) show({ tone: "error", message });
    },
  });

  return (
    <ActionRow
      title={deviceLabel(session)}
      badge={
        <>
          <Badge tone="accent">{t("devices.current")}</Badge>
          <NewDeviceBadge session={session} />
        </>
      }
      hint={sessionLine(session)}
      status={status}
      action={(describedBy) => (
        <Button
          size="sm"
          aria-describedby={describedBy}
          onClick={() => {
            show(null);
            signOut.mutate();
          }}
        >
          {t("devices.signOut")}
        </Button>
      )}
    />
  );
}

/** "Neu": the sign-in the owner was mailed about (GEL-254). */
function NewDeviceBadge({ session }: { session: DeviceSession }) {
  const t = useT(account);
  return session.new ? <Badge tone="accent">{t("devices.new")}</Badge> : null;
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
      badge={<NewDeviceBadge session={session} />}
      hint={sessionLine(session)}
      buttonLabel={t("devices.signOut")}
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
      hint={t("devices.others.hint")}
      buttonLabel={t("devices.others")}
      buttonVariant="danger-outline"
      dialogTitle={t("devices.others")}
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
  buttonLabel,
  buttonVariant,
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
  hint: string;
  buttonLabel: string;
  buttonVariant?: "danger-outline";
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
          variant={buttonVariant}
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
          {failed ? tc("tryAgain") : buttonLabel}
        </Button>
      )}
    >
      <SignOutDialog
        userId={userId}
        target={target}
        title={dialogTitle}
        lead={target === "others" ? t("devices.others.hint") : null}
        submitLabel={buttonLabel}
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
  submitLabel,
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
  submitLabel: string;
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
            {submitLabel}
          </Button>
        </div>
      </form>
    </Modal>
  );
}

/** A row's error line for a failed request; nothing for an abort. */
function failureMessage(error: unknown): string | null {
  if (error instanceof ApiError) return apiErrorMessage(error);
  if (error instanceof DOMException && error.name === "AbortError") return null;
  return errorMessage("internal");
}

/** The section "Kontodaten": the data export, deactivating the account and
 * deleting it. */
export function AccountDataSection({ userId }: { userId: string }) {
  const t = useT(account);
  return (
    <section
      className="settings-group settings-action-section"
      aria-labelledby="account-data-heading"
    >
      <h3 id="account-data-heading" className="settings-group-title">
        {t("data.title")}
      </h3>
      <ul className="settings-action-list">
        <ExportRow userId={userId} />
        <LeaveAccountRow userId={userId} end="deactivated" />
        <LeaveAccountRow userId={userId} end="deleted" />
      </ul>
    </section>
  );
}

/**
 * What tells deactivating the account until the next sign-in (GEL-287)
 * apart from deleting it for good (#519): the texts, how loud the row's
 * button is, and where "Mit … bestätigen" comes back to. Confirming, the
 * servers in the way and leaving for the sign-in page are the same.
 */
const LEAVE = {
  deactivated: {
    section: undefined,
    texts: "deactivate",
    submit: "deactivate.submit",
    pending: "deactivate.deactivating",
    exportHint: null,
    row: "secondary",
    returnTo: DEACTIVATE_ACCOUNT_RETURN,
    reopens: reopensDeactivation,
  },
  deleted: {
    section: "delete-account",
    texts: "delete",
    submit: "delete.title",
    pending: "delete.deleting",
    exportHint: "delete.confirm.exportHint",
    row: "danger-outline",
    returnTo: DELETE_ACCOUNT_RETURN,
    reopens: reopensDeletion,
  },
} as const satisfies Record<AccountEnd, unknown>;

function LeaveAccountRow({ userId, end }: { userId: string; end: AccountEnd }) {
  const t = useT(account);
  const leave = LEAVE[end];
  const search = useSearch({ strict: false });
  const methods = useSignInMethods(userId).data;
  const sessions = useSessions(userId).data;
  // Back from "Mit … bestätigen": the dialog is open again. The sign-in
  // section's feedback hook takes the marker out of the address.
  const [open, setOpen] = useState(() => leave.reopens(search));
  // Decided as the dialog opens, so it does not change while typing.
  const [confirmFirst, setConfirmFirst] = useState(false);
  return (
    <ActionRow
      section={leave.section}
      title={t(`${leave.texts}.title`)}
      hint={t(`${leave.texts}.hint`)}
      status={null}
      action={(describedBy) => (
        <Button
          size="sm"
          variant={leave.row}
          aria-describedby={describedBy}
          onClick={() => {
            // Only an account without a password confirms with a sign-in.
            setConfirmFirst(
              methods?.password === false &&
                needsFreshSignIn(sessions, Date.now()),
            );
            setOpen(true);
          }}
        >
          {t(`${leave.texts}.title`)}
        </Button>
      )}
    >
      <LeaveAccountDialog
        userId={userId}
        end={end}
        open={open}
        confirmFirst={confirmFirst}
        onClose={() => setOpen(false)}
      />
    </ActionRow>
  );
}

/**
 * "Konto deaktivieren" and "Konto löschen". While the account owns servers
 * (by the server list, or by the API's `409 owns_servers`, which outranks
 * it) the dialog lists them, each to hand over or delete right there
 * (GEL-291). Otherwise it asks for the password, or for the address of an
 * account without one, and a deletion what becomes of the messages. The
 * address may first want a fresh sign-in through the provider, asked for
 * before anything is typed when this device's sign-in is already too old
 * (GEL-80).
 */
export function LeaveAccountDialog({
  userId,
  end,
  open,
  onClose,
  confirmFirst = false,
  initialOwned = null,
  initialReauth = false,
}: {
  userId: string;
  end: AccountEnd;
  open: boolean;
  onClose: () => void;
  /** The sign-in is too old: ask for a fresh one before the address. */
  confirmFirst?: boolean;
  /** Opens with these servers in the way (for tests and previews). */
  initialOwned?: OwnedServer[] | null;
  /** Opens on the "confirm it is you" step (for tests and previews). */
  initialReauth?: boolean;
}) {
  const listed = ownedServers(useServers().data);
  const methods = useSignInMethods(userId).data;
  // Until the methods are known, ask for the password as before sign-in.
  const hasPassword = methods?.password ?? true;
  const provider = methods ? signInProvider(methods) : null;
  const t = useT(account);
  const [refused, setRefused] = useState<OwnedServer[] | null>(initialOwned);
  // Handed over or deleted from here: off the list at once, whichever list.
  const [settled, setSettled] = useState<ReadonlySet<string>>(new Set());

  const close = () => {
    setRefused(null);
    setSettled(new Set());
    onClose();
  };

  // With none left, the dialog goes on to the confirmation.
  const owned = (refused ?? listed).filter(({ id }) => !settled.has(id));
  if (owned.length > 0) {
    const { texts } = LEAVE[end];
    return (
      <OwnedServersDialog
        title={t(`${texts}.title`)}
        lead={t(`${texts}.owned.lead`)}
        servers={owned}
        open={open}
        onClose={close}
        onSettled={(id) => setSettled((done) => new Set(done).add(id))}
      />
    );
  }
  return (
    <ConfirmLeaveDialog
      userId={userId}
      end={end}
      hasPassword={hasPassword}
      provider={provider}
      twoFactor={methods ? twoFactorOn(methods) : false}
      open={open}
      onClose={close}
      onOwned={setRefused}
      confirmFirst={confirmFirst && !hasPassword}
      initialReauth={initialReauth}
    />
  );
}

function ConfirmLeaveDialog({
  userId,
  end,
  hasPassword,
  provider,
  twoFactor,
  open,
  onClose,
  onOwned,
  confirmFirst,
  initialReauth,
}: {
  userId: string;
  end: AccountEnd;
  hasPassword: boolean;
  provider: AuthProvider | null;
  twoFactor: boolean;
  open: boolean;
  onClose: () => void;
  onOwned: (servers: OwnedServer[]) => void;
  confirmFirst: boolean;
  initialReauth: boolean;
}) {
  const t = useT(account);
  const tc = useT(common);
  const ts = useT(settings);
  const ta = useT(auth);
  const navigate = useNavigate();
  const leave = LEAVE[end];
  const form = useRef<HTMLFormElement>(null);
  const leadId = useId();
  const [value, setValue] = useState("");
  const [reauth, setReauth] = useState(initialReauth);
  // Deleting: the messages stay for others, without the name, unless the
  // person deletes them too (GEL-291).
  const [keepMessages, setKeepMessages] = useState(true);
  const terms = useDeletionTerms(userId, open && end === "deleted").data;
  const code = useStepUpCode(twoFactor);
  const { errors, clear, clearField, setFields, fromError } =
    useFormErrors(form);
  const field = hasPassword ? "password" : "email";
  const confirming = reauth || confirmFirst;

  const close = () => {
    setValue("");
    code.reset();
    setReauth(false);
    setKeepMessages(true);
    clear();
    onClose();
  };

  const remove = useMutation({
    mutationFn: (confirmation: AccountConfirmation) =>
      end === "deleted"
        ? leaveAccount(
            { end, keepMessages },
            confirmation,
            navigate,
            terms?.due_at,
          )
        : leaveAccount({ end }, confirmation, navigate),
    onError: (error) =>
      onDeletionRefused(error, {
        owned: (servers) => {
          clear();
          onOwned(servers);
        },
        reauth: () => {
          clear();
          setReauth(true);
        },
        emailWrong: () => setFields({ email: t("delete.emailWrong") }),
        other: () => {
          code.noteError(error);
          fromError(error);
        },
      }),
  });

  const confirm = useMutation({
    mutationFn: (id: string) =>
      startOidc(id, { purpose: "sign_in", redirect: leave.returnTo }),
    onError: fromError,
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (confirming) return;
    submitDeletion(value, hasPassword, {
      pending: remove.isPending,
      required: () => setFields({ [field]: fieldMessage(field, "required") }),
      send: (confirmation) => {
        if (code.missing) setFields({ code: fieldMessage("code", "required") });
        else remove.mutate({ ...confirmation, code: code.sent });
      },
    });
  };

  const onChange = (next: string) => {
    setValue(next);
    clearField(field);
  };

  return (
    <Modal
      open={open}
      onClose={close}
      title={t(`${leave.texts}.confirm.title`)}
      describedBy={leadId}
      dirty={value !== "" || code.value !== ""}
    >
      <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
        <p id={leadId} className="settings-hint">
          {t(`${leave.texts}.confirm.lead`)}
        </p>
        {end === "deleted" ? (
          <>
            {terms ? (
              <p className="settings-hint">
                {terms.due_at
                  ? t("delete.confirm.grace", {
                      count: terms.grace_days,
                      date: formatDate(terms.due_at),
                    })
                  : t("delete.confirm.now")}
              </p>
            ) : null}
            <fieldset className="flex flex-col gap-2">
              <legend className="ui-label mb-2">
                {t("delete.messages.legend")}
              </legend>
              <RadioCard
                name="delete-messages"
                label={t("delete.messages.keep")}
                checked={keepMessages}
                onChange={() => setKeepMessages(true)}
              />
              <RadioCard
                name="delete-messages"
                label={t("delete.messages.delete")}
                checked={!keepMessages}
                onChange={() => setKeepMessages(false)}
              />
            </fieldset>
          </>
        ) : null}
        {leave.exportHint ? (
          <p className="settings-hint">{t(leave.exportHint)}</p>
        ) : null}
        {confirming ? (
          // The address waits until after the fresh sign-in.
          <div
            role={reauth ? "alert" : undefined}
            className="settings-row-note"
          >
            <p>
              {provider
                ? t("delete.reauthLead", { provider: provider.name })
                : errorMessage("reauth_required")}
            </p>
            {provider ? (
              <Button
                size="sm"
                className="settings-signin-reauth"
                initialFocus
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
        ) : hasPassword ? (
          <PasswordField
            id="delete_password"
            label={t("delete.password")}
            autoComplete="current-password"
            value={value}
            onChange={(event) => onChange(event.target.value)}
            error={errors.fields.password}
          />
        ) : (
          <Field
            id="delete_email"
            label={t("delete.email")}
            type="email"
            autoComplete="email"
            inputMode="email"
            value={value}
            onChange={(event) => onChange(event.target.value)}
            error={errors.fields.email}
            hint={t("delete.emailHint")}
          />
        )}
        {confirming ? null : (
          <StepUpCodeField
            code={code}
            error={errors.fields.code}
            onChange={() => clearField("code")}
          />
        )}
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          {confirming ? null : (
            <Button
              type="submit"
              variant="danger"
              pending={remove.isPending}
              pendingLabel={t(leave.pending)}
            >
              {t(leave.submit)}
            </Button>
          )}
        </div>
      </form>
    </Modal>
  );
}
