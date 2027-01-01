// "Server erstellen": a name and one word for what the server starts with
// (GEL-142). Its picture and the rest are set once it exists.
// What was entered belongs to the dialog around the form (`useNewServer`),
// so "Zurück" to its choices and forward again keeps it.

import { useNavigate } from "@tanstack/react-router";
import type { FormEvent } from "react";

import { isMalformedAnswer } from "../api/wire.ts";
import { fieldMessage } from "../auth/rules.ts";
import { currentUserId, useUserId } from "../auth/scope.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { EMPTY_LAYOUT, type NewServer } from "../servers/newServer.ts";
import { useCreateServer, useStarterLayouts } from "../servers/queries.ts";
import { validateName } from "../servers/rules.ts";
import type { ServerDetail } from "../servers/types.ts";
import { Field } from "./Field.tsx";
import { FormError } from "./FormError.tsx";
import { SubmitButton } from "./SubmitButton.tsx";
import { notifyError } from "./toasts.ts";
import { GhostButton } from "./ui/Button.tsx";
import { Strip } from "./ui/Strip.tsx";

/**
 * Creates a server and opens its overview, which offers its room and an
 * invite link. `create` answers whether the request went out.
 */
export function useNewServerSubmit({
  onCreated,
  onUnreadable,
  onFailed,
}: {
  /** Before the page changes. */
  onCreated?: (server: ServerDetail) => void;
  /** Nobody could read the answer: the server may exist, and then the list
   * shows it. */
  onUnreadable?: () => void;
  /** Every failure, the unreadable answer included. */
  onFailed?: () => void;
}) {
  const navigate = useNavigate();
  const userId = useUserId();
  const remember = useLastChannel((s) => s.remember);
  const { errors, clearField, setFields, fromError } = useFormErrors();
  const mutation = useCreateServer();
  const create = (name: string, template: string): boolean => {
    const code = validateName(name);
    if (code) {
      setFields({ name: fieldMessage("name", code) });
      return false;
    }
    mutation.mutate(
      { name, template },
      {
        onSuccess: (detail) => {
          if (!userId || currentUserId() !== userId) return;
          const first = detail.channels.find((c) => c.kind === "text");
          if (first) remember(userId, detail.id, first.id);
          onCreated?.(detail);
          void navigate({
            to: "/s/$serverId",
            params: { serverId: detail.id },
          });
        },
        onError: (error) => {
          onFailed?.();
          if (!isMalformedAnswer(error)) return fromError(error);
          onUnreadable?.();
          notifyError(error);
        },
      },
    );
    return true;
  };
  return { create, errors, clearField, pending: mutation.isPending };
}

export function CreateServerForm({
  template,
  draft,
  onClose,
  onBack,
}: {
  /** The code of a template link; without one the form offers the starter
   * layouts. */
  template?: string;
  draft: NewServer;
  onClose: () => void;
  onBack?: () => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  // Without an answer the server gets the usual channels.
  const { data: layouts } = useStarterLayouts(template === undefined);
  const { create, errors, clearField, pending } = useNewServerSubmit({
    onCreated: onClose,
    onUnreadable: onClose,
  });
  const words = layouts
    ?.map(({ id, name }) => ({ value: id, label: name, disabled: pending }))
    // "Leer" is the exception, not the first thing to read.
    .sort(
      (a, b) =>
        Number(a.value === EMPTY_LAYOUT) - Number(b.value === EMPTY_LAYOUT),
    );
  const chosen = words?.some((word) => word.value === draft.layout)
    ? draft.layout
    : EMPTY_LAYOUT;

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    create(draft.name, template ?? chosen);
  };

  return (
    <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
      <Field
        id="server-name"
        label={t("form.nameLabel")}
        type="text"
        autoComplete="off"
        autoFocus
        maxLength={100}
        value={draft.name}
        onChange={(event) => {
          draft.setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
      />
      {template === undefined && words ? (
        <Strip
          label={t("create.layout")}
          value={chosen}
          onChange={draft.setLayout}
          options={words}
        />
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onBack ?? onClose}>
          {onBack ? tc("back") : tc("cancel")}
        </GhostButton>
        <SubmitButton
          pending={pending}
          pendingLabel={t("form.creating")}
          aria-disabled={!draft.name.trim() || undefined}
        >
          {t("form.create")}
        </SubmitButton>
      </div>
    </form>
  );
}
