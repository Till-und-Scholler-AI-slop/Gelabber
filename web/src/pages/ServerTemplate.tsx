// "Vorlagen" under Weitergeben oder löschen (GEL-142): the owner saves the
// server's structure as a link, syncs it with the server or deletes it.
// Before each save a dialog shows what goes into the link and names the
// channels not every member sees, as whoever has the link does see them.

import { useId, useState } from "react";

import { useFormErrors } from "../auth/useFormErrors.ts";
import { confirmAction } from "../components/confirm.ts";
import { FormError } from "../components/FormError.tsx";
import { LayoutPreview } from "../components/LayoutPreview.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { MoreButton } from "../components/MoreButton.tsx";
import { Modal } from "../components/Modal.tsx";
import { notifyError } from "../components/toasts.ts";
import { Button, GhostButton } from "../components/ui/Button.tsx";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate } from "../i18n/format.ts";
import { templateUrl } from "../servers/api.ts";
import { copyText } from "../servers/clipboard.ts";
import { limitedNames } from "../servers/layout.ts";
import { useChangeTemplate, useServerTemplate } from "../servers/queries.ts";
import "../components/invite.css";

type Save = "create" | "sync";

export function TemplatePanel({ serverId }: { serverId: string }) {
  const t = useT(serverSettings);
  const { data, error, isFetching, refetch } = useServerTemplate(serverId);
  const change = useChangeTemplate(serverId);
  const [saving, setSaving] = useState<Save | null>(null);
  const { status, show, clear } = useInlineStatus();

  if (!data)
    return error ? (
      <LoadError
        message={t("template.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    ) : (
      <p className="settings-hint">{t("template.loading")}</p>
    );

  const { template } = data;
  const copy = async (link: string) => {
    if (await copyText(link)) {
      clear();
      return true;
    }
    show({ tone: "error", message: t("template.copyFailed") });
    return false;
  };
  const remove = async () => {
    if (
      await confirmAction({
        title: t("template.deleteTitle"),
        message: t("template.deleteMessage"),
        confirmLabel: t("template.delete"),
      })
    )
      change.mutate("delete", {
        onSuccess: () =>
          show({ tone: "success", message: t("template.deleted") }),
        onError: (error) => notifyError(error, t("template.deleteFailed")),
      });
  };
  // The dialog lists the server as it is now, not as this page read it.
  const save = (kind: Save) => {
    void refetch();
    setSaving(kind);
  };

  return (
    <div className="invite-panel">
      {template ? (
        <>
          <div className="invite-panel__link">
            <Input
              readOnly
              value={templateUrl(template.code)}
              aria-label={t("template.linkLabel")}
              onFocus={(event) => event.currentTarget.select()}
              className="invite-panel__url"
            />
            <CopyButton onCopy={() => copy(templateUrl(template.code))}>
              {t("template.copy")}
            </CopyButton>
          </div>
          <p className="settings-hint">
            {t("template.updated", {
              date: formatDate(template.updated_at, { dateStyle: "medium" }),
            })}
          </p>
        </>
      ) : null}
      <div className="settings-actions">
        {template ? (
          <>
            <Button size="sm" onClick={() => save("sync")}>
              {t("template.sync")}
            </Button>
            <MoreButton
              label={t("moreFor", { name: t("template.linkLabel") })}
              entries={[
                {
                  kind: "item",
                  label: t("template.delete"),
                  icon: "trash",
                  disabled: change.isPending,
                  onSelect: () => void remove(),
                },
              ]}
            />
          </>
        ) : (
          <Button size="sm" onClick={() => save("create")}>
            {t("template.create")}
          </Button>
        )}
        <InlineStatus status={status} />
      </div>
      <SaveTemplateDialog
        serverId={serverId}
        kind={saving}
        onClose={() => setSaving(null)}
        onSaved={(message) => show({ tone: "success", message })}
      />
    </div>
  );
}

function SaveTemplateDialog({
  serverId,
  kind,
  onClose,
  onSaved,
}: {
  serverId: string;
  kind: Save | null;
  onClose: () => void;
  onSaved: (message: string) => void;
}) {
  const t = useT(serverSettings);
  return (
    <Modal
      open={kind !== null}
      onClose={onClose}
      title={kind === "sync" ? t("template.syncTitle") : t("template.create")}
    >
      {kind ? (
        <SaveTemplate
          serverId={serverId}
          kind={kind}
          onClose={onClose}
          onSaved={onSaved}
        />
      ) : null}
    </Modal>
  );
}

function SaveTemplate({
  serverId,
  kind,
  onClose,
  onSaved,
}: {
  serverId: string;
  kind: Save;
  onClose: () => void;
  onSaved: (message: string) => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const limitedId = useId();
  const { data, isFetching, isError, refetch } = useServerTemplate(serverId);
  const change = useChangeTemplate(serverId);
  const { errors, clear, fromError } = useFormErrors();

  if (isFetching)
    return <p className="settings-hint">{t("template.loading")}</p>;
  if (isError || !data)
    return (
      <LoadError
        message={t("template.loadFailed")}
        onRetry={() => void refetch()}
      />
    );
  const limited = limitedNames(data.layout);
  return (
    <div className="settings-form">
      <p>{t("template.contents")}</p>
      {limited.length > 0 ? (
        <div className="template-limited">
          <p id={limitedId}>{t("template.limited")}</p>
          <ul aria-labelledby={limitedId}>
            {limited.map((name, index) => (
              <li key={index}>{name}</li>
            ))}
          </ul>
        </div>
      ) : null}
      <LayoutPreview layout={data.layout} />
      <FormError
        message={errors.fields.template ?? errors.form}
        reference={errors.reference}
      />
      <div className="settings-dialog-actions">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <Button
          variant="primary"
          pending={change.isPending}
          pendingLabel={t("template.saving")}
          onClick={() => {
            clear();
            change.mutate(kind, {
              onSuccess: () => {
                onClose();
                onSaved(
                  t(kind === "sync" ? "template.synced" : "template.created"),
                );
              },
              onError: fromError,
            });
          }}
        >
          {kind === "sync" ? t("template.sync") : t("template.create")}
        </Button>
      </div>
    </div>
  );
}
