// Einstellungen → Sicherheit → Anmeldung: "Passkeys" (GEL-262). A row that
// adds a passkey or security key, then one row per passkey with "Entfernen".
// Both ask for the same confirmation as the other sign-in changes: a code
// of the authenticator app while two-factor sign-in is on, else the
// password, and an account without one a fresh sign-in.

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRef, useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import { useSessions } from "../auth/devices.ts";
import { PasskeyPromptError, passkeysSupported } from "../auth/passkeys.ts";
import { errorMessage, fieldMessage } from "../auth/rules.ts";
import {
  createAccountPasskey,
  removePasskey,
  saveAccountPasskey,
  startOidc,
} from "../auth/session.ts";
import {
  ADD_PASSKEY_RETURN,
  keepsASignIn,
  needsFreshSignIn,
  needsReauth,
  registeredPasskeys,
  SECURITY_PATH,
  signInMethodsKey,
  signInProvider,
  twoFactorOn,
} from "../auth/signInMethods.ts";
import type { Passkey, SignInMethods, StepUp } from "../auth/types.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useStepUpCode } from "../auth/useStepUpCode.ts";
import { ActionRow } from "../components/ActionRow.tsx";
import { CodeField } from "../components/CodeField.tsx";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { PasswordField } from "../components/ui/PasswordField.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { formatDate } from "../i18n/format.ts";

/** The longest name the API keeps, in characters. */
const NAME_MAX = 64;

/**
 * The rows: nothing while the server offers no passkeys. "Passkey
 * hinzufügen" needs a browser that can make one; removing works anywhere.
 */
export function PasskeyRows({
  userId,
  methods,
  reopen = false,
}: {
  userId: string;
  methods: SignInMethods;
  /** `?add_passkey=1`: open "Passkey hinzufügen" at once. */
  reopen?: boolean;
}) {
  const t = useT(settings);
  const queryClient = useQueryClient();
  const sessions = useSessions(userId).data;
  const { status, show } = useInlineStatus();
  const supported = passkeysSupported();
  const [adding, setAdding] = useState(() => reopen && supported);
  // Decided as the dialog opens, so it does not change while it is open.
  const [confirmFirst, setConfirmFirst] = useState(false);
  if (!methods.passkeys.available) return null;
  const update = (next: SignInMethods) =>
    queryClient.setQueryData(signInMethodsKey(userId), next);
  return (
    <>
      <ActionRow
        section="passkeys"
        title={t("security.passkeys")}
        hint={t("security.passkeys.lead")}
        status={status}
        action={(describedBy) =>
          supported ? (
            <Button
              size="sm"
              aria-describedby={describedBy}
              onClick={() => {
                show(null);
                setConfirmFirst(
                  !twoFactorOn(methods) &&
                    !methods.password &&
                    needsFreshSignIn(sessions, Date.now()),
                );
                setAdding(true);
              }}
            >
              {t("security.passkeys.add")}
            </Button>
          ) : null
        }
      >
        <AddPasskeyDialog
          open={adding}
          methods={methods}
          confirmFirst={confirmFirst}
          onClose={() => setAdding(false)}
          onAdded={(next) => {
            update(next);
            show({
              tone: "success",
              message: t("security.passkeys.addedDone"),
            });
          }}
        />
      </ActionRow>
      {registeredPasskeys(methods).map((passkey) => (
        <PasskeyRow
          key={passkey.id}
          passkey={passkey}
          methods={methods}
          onRemoved={(next) => {
            update(next);
            show({ tone: "success", message: t("security.passkeys.removed") });
          }}
        />
      ))}
    </>
  );
}

function PasskeyRow({
  passkey,
  methods,
  onRemoved,
}: {
  passkey: Passkey;
  methods: SignInMethods;
  onRemoved: (methods: SignInMethods) => void;
}) {
  const t = useT(settings);
  const [open, setOpen] = useState(false);
  // Entfernen stays focusable while it is off, so its tooltip can say why.
  const locked = !keepsASignIn(methods, { passkey: passkey.id });
  const lockedTip = useTooltip({
    label: errorMessage("last_sign_in_method"),
    disabled: !locked,
  });
  const added = formatDate(passkey.created_at);
  return (
    <ActionRow
      title={passkey.name}
      hint={
        passkey.last_used_at
          ? t("security.passkeys.used", {
              added,
              used: formatDate(passkey.last_used_at),
            })
          : t("security.passkeys.unused", { added })
      }
      status={null}
      action={(describedBy) => (
        <>
          <Button
            {...(locked ? lockedTip.trigger : {})}
            size="sm"
            aria-describedby={describedBy}
            aria-disabled={locked ? "true" : undefined}
            onClick={() => {
              if (!locked) setOpen(true);
            }}
          >
            {t("security.passkeys.remove")}
          </Button>
          {lockedTip.tooltip}
        </>
      )}
    >
      <RemovePasskeyDialog
        open={open}
        passkey={passkey}
        methods={methods}
        onClose={() => setOpen(false)}
        onRemoved={onRemoved}
      />
    </ActionRow>
  );
}

/**
 * The confirmation of a passkey change: the authenticator code while
 * two-factor sign-in is on (the API then asks for nothing else), else the
 * password, and for an account without one a fresh sign-in when the API
 * wants it (`reauth_required`).
 */
function useConfirmation(methods: SignInMethods, confirmFirst: boolean) {
  const code = useStepUpCode(twoFactorOn(methods));
  const [password, setPassword] = useState("");
  const [reauth, setReauth] = useState(false);
  const askPassword = methods.password && !code.shown;
  return {
    code,
    password,
    setPassword,
    askPassword,
    reauth,
    /** Nothing to type: the sign-in is too old, sign in afresh first. */
    confirming: !code.shown && !methods.password && (confirmFirst || reauth),
    dirty: password !== "" || code.value !== "",
    body: (): StepUp => ({
      ...(code.shown ? { code: code.sent } : {}),
      ...(askPassword ? { current_password: password } : {}),
    }),
    /** The field errors of what is still empty. */
    missing: (): Record<string, string> => ({
      ...(askPassword && password === ""
        ? {
            current_password: fieldMessage("current_password", "required"),
          }
        : {}),
      ...(code.missing ? { code: fieldMessage("code", "required") } : {}),
    }),
    /** Whether the API asked for a fresh sign-in; notes a code it asked. */
    asksAgain: (error: unknown): boolean => {
      code.noteError(error);
      if (!needsReauth(error)) return false;
      setReauth(true);
      return true;
    },
    reset: () => {
      code.reset();
      setPassword("");
      setReauth(false);
    },
  };
}

/** The confirmation's fields, or the fresh sign-in it needs instead. */
function ConfirmationFields({
  confirmation,
  methods,
  returnTo,
  errors,
  clearField,
  onError,
}: {
  confirmation: ReturnType<typeof useConfirmation>;
  methods: SignInMethods;
  /** Where the fresh sign-in comes back to. */
  returnTo: string;
  errors: Record<string, string>;
  clearField: (field: string) => void;
  onError: (error: unknown) => void;
}) {
  const t = useT(settings);
  const ta = useT(auth);
  const provider = signInProvider(methods);
  const confirm = useMutation({
    mutationFn: (id: string) =>
      startOidc(id, { purpose: "sign_in", redirect: returnTo }),
    onError,
  });
  const { code } = confirmation;
  if (confirmation.confirming)
    return (
      <div
        role={confirmation.reauth ? "alert" : undefined}
        className="settings-row-note"
      >
        <p>
          {provider
            ? t("security.passkeys.reauthLead", { provider: provider.name })
            : errorMessage("reauth_required")}
        </p>
        {provider ? (
          <Button
            size="sm"
            className="settings-signin-reauth"
            pending={confirm.isPending}
            pendingLabel={ta("oidc.redirecting", { provider: provider.name })}
            onClick={() => confirm.mutate(provider.id)}
          >
            {t("security.signIn.reauth", { provider: provider.name })}
          </Button>
        ) : null}
      </div>
    );
  return (
    <>
      {confirmation.askPassword ? (
        <PasswordField
          id="passkey_current_password"
          label={t("security.currentPassword")}
          autoComplete="current-password"
          value={confirmation.password}
          onChange={(event) => {
            confirmation.setPassword(event.target.value);
            clearField("current_password");
          }}
          error={errors.current_password}
        />
      ) : null}
      {code.shown ? (
        <CodeField
          id="passkey_code"
          label={t("security.twoFactor.code")}
          hint={t("security.twoFactor.codeHint")}
          value={code.value}
          onChange={(value) => {
            code.setValue(value);
            clearField("code");
          }}
          error={errors.code}
        />
      ) : null}
    </>
  );
}

/** Copy for an add that ended in the browser or the API refused the
 * passkey itself; `null` for what the form shows as usual. */
function addFailure(error: unknown): string | null {
  if (error instanceof PasskeyPromptError)
    return translate(
      settings,
      error.reason === "known"
        ? "security.passkeys.known"
        : "security.passkeys.cancelled",
    );
  if (error instanceof ApiError && error.fields.credential)
    return fieldMessage("credential", error.fields.credential);
  // The five minutes of the ceremony ran out: a new one starts on submit.
  if (error instanceof ApiError && error.code === "token_invalid")
    return errorMessage("internal");
  return null;
}

/**
 * "Passkey hinzufügen": a name, the confirmation, then the browser's
 * prompt. A name the API refuses after the prompt is fixed and sent again
 * with the same passkey, without a second prompt.
 */
export function AddPasskeyDialog({
  open,
  methods,
  confirmFirst = false,
  onClose,
  onAdded,
}: {
  open: boolean;
  methods: SignInMethods;
  /** The sign-in of an account without a password is too old: ask for a
   * fresh one first. */
  confirmFirst?: boolean;
  onClose: () => void;
  onAdded: (methods: SignInMethods) => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const ta = useT(auth);
  const form = useRef<HTMLFormElement>(null);
  const [name, setName] = useState("");
  const confirmation = useConfirmation(methods, confirmFirst);
  // The passkey the browser made, until the API keeps it under its name.
  const created = useRef<Awaited<
    ReturnType<typeof createAccountPasskey>
  > | null>(null);
  const { errors, clear, clearField, setFields, setForm, fromError, cooldown } =
    useFormErrors(form);

  const close = () => {
    setName("");
    confirmation.reset();
    created.current = null;
    clear();
    onClose();
  };

  const add = useMutation({
    mutationFn: async () => {
      created.current ??= await createAccountPasskey(confirmation.body());
      return saveAccountPasskey(created.current, name.trim());
    },
    onSuccess: (next) => {
      close();
      onAdded(next);
    },
    onError: (error) => {
      if (!(error instanceof ApiError && error.fields.name))
        created.current = null;
      if (confirmation.asksAgain(error)) {
        clear();
        return;
      }
      const message = addFailure(error);
      if (message) setForm(message);
      else fromError(error);
    },
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (confirmation.confirming || add.isPending) return;
    const trimmed = name.trim();
    const fields: Record<string, string> = {
      ...(trimmed === ""
        ? { name: fieldMessage("name", "required") }
        : Array.from(trimmed).length > NAME_MAX
          ? { name: fieldMessage("name", "too_long") }
          : {}),
      ...(created.current ? {} : confirmation.missing()),
    };
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    add.mutate();
  };

  return (
    <Modal
      open={open}
      onClose={close}
      title={t("security.passkeys.add")}
      dirty={name !== "" || confirmation.dirty}
    >
      <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
        <p className="settings-hint">{t("security.passkeys.addLead")}</p>
        <Field
          id="passkey_name"
          label={ta("fieldLabel.name")}
          hint={t("security.passkeys.nameHint")}
          autoComplete="off"
          value={name}
          onChange={(event) => {
            setName(event.target.value);
            clearField("name");
          }}
          error={errors.fields.name}
        />
        <ConfirmationFields
          confirmation={confirmation}
          methods={methods}
          returnTo={ADD_PASSKEY_RETURN}
          errors={errors.fields}
          clearField={clearField}
          onError={fromError}
        />
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          {confirmation.confirming ? null : (
            <SubmitButton
              pending={add.isPending}
              pendingLabel={t("security.passkeys.adding")}
              cooldown={cooldown}
            >
              {t("security.passkeys.add")}
            </SubmitButton>
          )}
        </div>
      </form>
    </Modal>
  );
}

/** "Entfernen": the question, with the confirmation under it. */
export function RemovePasskeyDialog({
  open,
  passkey,
  methods,
  onClose,
  onRemoved,
}: {
  open: boolean;
  passkey: Passkey;
  methods: SignInMethods;
  onClose: () => void;
  onRemoved: (methods: SignInMethods) => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const confirmation = useConfirmation(methods, false);
  const { errors, clear, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);

  const close = () => {
    confirmation.reset();
    clear();
    onClose();
  };

  const remove = useMutation({
    mutationFn: () => removePasskey(passkey.id, confirmation.body()),
    onSuccess: (next) => {
      close();
      onRemoved(next);
    },
    onError: (error) => {
      if (confirmation.asksAgain(error)) clear();
      else fromError(error);
    },
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (confirmation.confirming || remove.isPending) return;
    const fields = confirmation.missing();
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    remove.mutate();
  };

  return (
    <Modal
      open={open}
      onClose={close}
      role="alertdialog"
      title={t("security.passkeys.removeTitle", { name: passkey.name })}
      dirty={confirmation.dirty}
    >
      <form ref={form} onSubmit={onSubmit} noValidate className="settings-form">
        <p className="settings-hint">{t("security.passkeys.removeLead")}</p>
        <ConfirmationFields
          confirmation={confirmation}
          methods={methods}
          returnTo={SECURITY_PATH}
          errors={errors.fields}
          clearField={clearField}
          onError={fromError}
        />
        <FormError message={errors.form} reference={errors.reference} />
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          {confirmation.confirming ? null : (
            <Button
              type="submit"
              variant="danger"
              pending={remove.isPending}
              pendingLabel={t("security.passkeys.removing")}
              disabled={cooldown > 0}
            >
              {t("security.passkeys.remove")}
            </Button>
          )}
        </div>
      </form>
    </Modal>
  );
}
