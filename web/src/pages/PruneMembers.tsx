// "Remove inactive members" under Server settings › Members (GEL-126): pick
// how long, see how many that removes, confirm. Moderators only; the server
// spares the owner, the caller and whoever ranks at or above them.

import { useState, type FormEvent } from "react";

import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { confirmAction } from "../components/confirm.ts";
import { GhostButton, Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { PRUNE_DAYS, type PruneDays } from "../servers/api.ts";
import { usePrunableCount, usePruneMembers } from "../servers/queries.ts";

const DEFAULT_DAYS: PruneDays = 30;

export function PruneMembersButton({ serverId }: { serverId: string }) {
  const t = useT(serverSettings);
  const [open, setOpen] = useState(false);
  return (
    <div className="server-settings-members-prune">
      <Button variant="danger-outline" size="sm" onClick={() => setOpen(true)}>
        {t("prune.open")}
      </Button>
      <PruneMembersDialog
        serverId={serverId}
        open={open}
        onClose={() => setOpen(false)}
      />
    </div>
  );
}

export function PruneMembersDialog({
  serverId,
  open,
  onClose,
}: {
  serverId: string;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const [days, setDays] = useState<PruneDays>(DEFAULT_DAYS);
  const [roles, setRoles] = useState(false);
  const counted = usePrunableCount(serverId, { days, roles }, open);
  const prune = usePruneMembers(serverId);
  const count = counted.data?.count;

  const close = () => {
    setDays(DEFAULT_DAYS);
    setRoles(false);
    onClose();
  };

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!count || prune.isPending) return;
    if (
      !(await confirmAction({
        title: t("prune.confirmTitle", { count }),
        message: t("prune.confirmMessage"),
        confirmLabel: tc("remove"),
      }))
    )
      return;
    prune.mutate({ days, roles }, { onSuccess: close });
  };

  return (
    <Modal open={open} onClose={close} title={t("prune.title")}>
      <form
        onSubmit={(event) => void onSubmit(event)}
        noValidate
        className="settings-form"
      >
        <p className="settings-hint">{t("prune.hint")}</p>
        <div className="settings-row settings-row--stacked">
          <span className="ui-choice-text">{t("prune.days")}</span>
          <ChipGroup
            label={t("prune.days")}
            options={PRUNE_DAYS.map((value) => ({
              value: String(value),
              label: t("prune.dayOption", { days: value }),
            }))}
            value={String(days)}
            onChange={(value) => setDays(Number(value) as PruneDays)}
          />
        </div>
        <Checkbox
          label={t("prune.roles")}
          description={t("prune.rolesHint")}
          checked={roles}
          onChange={(event) => setRoles(event.target.checked)}
        />
        <p className="settings-hint" aria-live="polite">
          {counted.isError
            ? t("prune.countFailed")
            : count === undefined
              ? t("prune.counting")
              : t("prune.count", { count })}
        </p>
        <div className="settings-dialog-actions">
          <GhostButton onClick={close}>{tc("cancel")}</GhostButton>
          <Button
            type="submit"
            variant="danger"
            disabled={!count}
            pending={prune.isPending}
            pendingLabel={t("prune.pending")}
          >
            {t("prune.submit")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
