// The call's duration and its status in the call header (GEL-162), and the
// dialog that sets the status, which a voice channel's row menu opens too.

import { useId, useState, type FormEvent } from "react";

import { useUserId } from "../auth/scope.ts";
import { Field } from "../components/Field.tsx";
import { PencilIcon } from "../components/Icons.tsx";
import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import type { Server } from "../servers/types.ts";
import { useCallDuration } from "./callDuration.ts";
import { CALL_STATUS_MAX, sendCallStatus, statusRights } from "./callStatus.ts";
import { EMPTY_OCCUPANCY, useVoiceRoster } from "./roster.ts";

/** "12:34", and the pencil for the status, beside the call's facts. A
 * conversation's call has no status (GEL-322). */
export function CallLine({
  server,
  channelId,
  onSetStatus,
}: {
  server: Pick<Server, "id" | "role" | "permissions">;
  channelId: string;
  /** Opens the dialog for the status; absent where the call has none. */
  onSetStatus?: () => void;
}) {
  const t = useT(texts);
  const calls = useVoiceRoster((s) => s.calls[server.id]);
  const seats = useVoiceRoster((s) => s.byServer[server.id] ?? EMPTY_OCCUPANCY);
  const rights = statusRights(server, channelId, seats, calls, useUserId());
  const call = calls?.[channelId];
  const time = useCallDuration(call?.startedAt ?? null);
  const maySet = rights.set && onSetStatus !== undefined;
  if (!time && !maySet) return null;
  return (
    <span className="voice-call-line">
      {time ? (
        <span
          role="timer"
          className="voice-call-duration"
          aria-label={t("callDuration.label", { time })}
        >
          {time}
        </span>
      ) : null}
      {maySet ? (
        <button
          type="button"
          className="lr-header-icon"
          aria-label={t("callStatus.set")}
          title={call?.status ?? t("callStatus.set")}
          onClick={onSetStatus}
        >
          <PencilIcon size={15} />
        </button>
      ) : null}
    </span>
  );
}

export function CallStatusDialog({
  serverId,
  channelId,
  open,
  onClose,
}: {
  serverId: string;
  channelId: string;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(texts);
  const tc = useT(common);
  const formId = useId();
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("callStatus.label")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button type="submit" form={formId} variant="primary">
            {tc("save")}
          </Button>
        </>
      }
    >
      {open ? (
        <StatusForm
          id={formId}
          serverId={serverId}
          channelId={channelId}
          onClose={onClose}
        />
      ) : null}
    </Modal>
  );
}

function StatusForm({
  id,
  serverId,
  channelId,
  onClose,
}: {
  id: string;
  serverId: string;
  channelId: string;
  onClose: () => void;
}) {
  const t = useT(texts);
  const status = useVoiceRoster((s) => s.calls[serverId]?.[channelId]?.status);
  const [text, setText] = useState(status ?? "");
  const tooLong = Array.from(text.trim()).length > CALL_STATUS_MAX;
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (tooLong) return;
    sendCallStatus(serverId, channelId, text);
    onClose();
  };
  return (
    <form id={id} onSubmit={onSubmit} noValidate>
      <Field
        id={`${id}-text`}
        label={t("callStatus.label")}
        type="text"
        autoFocus
        autoComplete="off"
        value={text}
        onChange={(event) => setText(event.target.value)}
        hint={t("callStatus.hint")}
        error={
          tooLong
            ? t("callStatus.tooLong", { max: CALL_STATUS_MAX })
            : undefined
        }
      />
    </form>
  );
}
