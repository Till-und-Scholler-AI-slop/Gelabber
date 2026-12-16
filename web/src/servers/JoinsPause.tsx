// A pause of every way into a server (GEL-157): the server menu's dialog
// that starts one, and the strip over the server, its settings included,
// that says until when and resumes joins. Only holders of `manage_server`
// or `moderate_members` get the pause in `Server.joins_pause`; it ends at
// `until` by the clock, without a refetch.

import { useId, useState, type FormEvent } from "react";

import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { Checkbox } from "../components/ui/Checkbox.tsx";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { serverNow } from "../api/client.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { formatUntil } from "../i18n/format.ts";
import { PAUSE_HOURS, type PauseHours } from "./api.ts";
import { usePauseJoins, useResumeJoins } from "./queries.ts";
import { useRenderAt } from "./timeout.ts";
import type { JoinsPause, Server } from "./types.ts";

/** The pause while it runs, else `null`. */
function activeJoinsPause(
  pause: JoinsPause | null | undefined,
  now: number = serverNow(),
): JoinsPause | null {
  if (!pause) return null;
  return pause.until === null || Date.parse(pause.until) > now ? pause : null;
}

/** "Beitritte pausiert bis 18:30 Uhr" and "Fortsetzen", while a pause
 * runs. */
export function JoinsPauseBanner({
  server,
}: {
  server: Pick<Server, "id" | "joins_pause">;
}) {
  const t = useT(servers);
  const resume = useResumeJoins(server.id);
  const pause = activeJoinsPause(server.joins_pause);
  useRenderAt(pause?.until ?? null);
  if (!pause) return null;
  const text =
    pause.until === null
      ? t(pause.dms ? "pause.untilResumedDms" : "pause.untilResumed")
      : t(pause.dms ? "pause.untilDms" : "pause.until", {
          time: formatUntil(pause.until),
        });
  return (
    <div className="lr-preview-banner lr-joins-pause-banner">
      <p role="status">{text}</p>
      <Button
        size="sm"
        pending={resume.isPending}
        onClick={() => resume.mutate()}
      >
        {t("pause.resume")}
      </Button>
    </div>
  );
}

const HOURS_LABEL = {
  1: "pause.hours1",
  6: "pause.hours6",
  24: "pause.hours24",
} as const;

/** The chip of a length: its hours, or "open" for no end. */
type HoursChip = `${Exclude<PauseHours, null>}` | "open";
const chipOf = (hours: PauseHours): HoursChip =>
  hours === null ? "open" : `${hours}`;
const hoursOf = (chip: HoursChip): PauseHours =>
  PAUSE_HOURS.find((hours) => chipOf(hours) === chip) ?? null;

/** "Beitritte pausieren": how long, and whether new DMs too. */
export function PauseJoinsDialog({
  serverId,
  open,
  onClose,
}: {
  serverId: string;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const formId = useId();
  const messageId = useId();
  const pause = usePauseJoins(serverId);
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("pause.title")}
      describedBy={messageId}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button type="submit" form={formId} variant="danger">
            {t("pause.submit")}
          </Button>
        </>
      }
    >
      {/* Each time it opens: an hour, without DMs. */}
      {open ? (
        <PauseForm
          id={formId}
          messageId={messageId}
          onConfirm={(input) => {
            pause.mutate(input);
            onClose();
          }}
        />
      ) : null}
    </Modal>
  );
}

function PauseForm({
  id,
  messageId,
  onConfirm,
}: {
  id: string;
  messageId: string;
  onConfirm: (input: { hours: PauseHours; dms: boolean }) => void;
}) {
  const t = useT(servers);
  const [hours, setHours] = useState<PauseHours>(1);
  const [dms, setDms] = useState(false);
  const label = t("pause.length");
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    onConfirm({ hours, dms });
  };
  return (
    <form id={id} onSubmit={onSubmit} className="flex flex-col gap-4">
      <p id={messageId} className="text-lr-muted">
        {t("pause.message")}
      </p>
      <div className="ui-form-field">
        {/* The group carries the same name for assistive technology. */}
        <span className="ui-label" aria-hidden>
          {label}
        </span>
        <ChipGroup
          label={label}
          options={PAUSE_HOURS.map((value) => ({
            value: chipOf(value),
            label: t(value === null ? "pause.open" : HOURS_LABEL[value]),
          }))}
          value={chipOf(hours)}
          onChange={(chip) => setHours(hoursOf(chip))}
        />
      </div>
      <Checkbox
        label={t("pause.dms")}
        checked={dms}
        onChange={(event) => setDms(event.target.checked)}
      />
    </form>
  );
}
