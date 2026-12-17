// "Daten exportieren" in Sicherheit → Kontodaten: the row follows the
// export's state, and its dialog asks what the archive contains (GEL-331).

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useId, useState, type FormEvent } from "react";

import { ActionRow } from "../components/ActionRow.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { buttonClass } from "../components/ui/buttonClass.ts";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { account } from "../i18n/catalogs/account.ts";
import { common } from "../i18n/catalogs/common.ts";
import {
  EVERYTHING,
  EXPORT_DOWNLOAD_URL,
  EXPORT_PARTS,
  exportKey,
  exportRequestFailed,
  exportRow,
  requestExport,
  useExport,
  useExportClock,
  type ExportOptions,
} from "./export.ts";

export function ExportRow({ userId }: { userId: string }) {
  const t = useT(account);
  const queryClient = useQueryClient();
  const query = useExport(userId);
  const now = useExportClock(query.data);
  const { status, show } = useInlineStatus();
  const [open, setOpen] = useState(false);
  const [options, setOptions] = useState(EVERYTHING);

  const request = useMutation({
    mutationFn: requestExport,
    onSuccess: (next) => queryClient.setQueryData(exportKey(userId), next),
    onError: (error) => {
      const message = exportRequestFailed(error, queryClient, userId);
      if (message) show({ tone: "error", message });
    },
    onSettled: () => setOpen(false),
  });

  if (!query.data) {
    return (
      <li className="settings-action-list__state">
        {query.isError ? (
          <LoadError
            message={t("export.loadFailed")}
            pending={query.isFetching}
            onRetry={() => void query.refetch()}
          />
        ) : (
          <SkeletonRows count={1} />
        )}
      </li>
    );
  }

  const row = exportRow(query.data, now);
  const building = row.ask === "building";
  return (
    <ActionRow
      title={t("export.title")}
      hint={row.hint}
      status={status}
      action={(describedBy) => (
        <div className="settings-action-row__buttons">
          {row.ask ? (
            // One button through every state, and not `disabled` while the
            // archive is built: the one that asked keeps focus.
            <Button
              size="sm"
              aria-describedby={describedBy}
              aria-disabled={building ? "true" : undefined}
              onClick={() => {
                if (building) return;
                show(null);
                setOptions(EVERYTHING);
                setOpen(true);
              }}
            >
              {t(`export.${row.ask}`)}
            </Button>
          ) : null}
          {row.download ? (
            <a
              href={EXPORT_DOWNLOAD_URL}
              className={buttonClass({ variant: "primary", size: "sm" })}
              aria-describedby={describedBy}
            >
              {t("export.download")}
            </a>
          ) : null}
        </div>
      )}
    >
      <ExportDialog
        open={open}
        onClose={() => setOpen(false)}
        options={options}
        onChange={setOptions}
        replaces={row.download}
        pending={request.isPending}
        onRequest={() => request.mutate(options)}
      />
    </ActionRow>
  );
}

/** What the archive contains, everything at first. */
function ExportDialog({
  open,
  onClose,
  options,
  onChange,
  replaces,
  pending,
  onRequest,
}: {
  open: boolean;
  onClose: () => void;
  options: ExportOptions;
  onChange: (options: ExportOptions) => void;
  /** A ready archive goes with the new request. */
  replaces: boolean;
  pending: boolean;
  onRequest: () => void;
}) {
  const t = useT(account);
  const tc = useT(common);
  const leadId = useId();
  const empty = EXPORT_PARTS.every((part) => !options[part]);
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!empty && !pending) onRequest();
  };
  return (
    <Modal open={open} onClose={onClose} title={t("export.request")}>
      <form onSubmit={submit} className="settings-form">
        <div role="group" aria-labelledby={leadId}>
          <p id={leadId} className="settings-hint">
            {t("export.dialog.lead")}
          </p>
          {EXPORT_PARTS.map((part) => (
            <Checkbox
              key={part}
              label={t(`export.part.${part}`)}
              checked={options[part]}
              onChange={(event) =>
                onChange({ ...options, [part]: event.target.checked })
              }
            />
          ))}
        </div>
        {replaces ? (
          <p className="settings-hint">{t("export.dialog.replaces")}</p>
        ) : null}
        <div className="settings-dialog-actions">
          <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
          <Button
            type="submit"
            variant="primary"
            disabled={empty}
            pending={pending}
            pendingLabel={t("export.building")}
          >
            {t("export.request")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
