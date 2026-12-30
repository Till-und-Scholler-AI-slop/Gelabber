// When to remind of a message: four times to pick from, or any date and
// time. Asked from the message's menu and from the "Saved" list.

import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useState } from "react";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage, fieldMessage } from "../auth/rules.ts";
import { stampHolds, takeStamp } from "../auth/scope.ts";
import { Modal } from "../components/Modal.tsx";
import { notify } from "../components/toasts.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatTime } from "../i18n/format.ts";
import { TimeActions, TimeForm } from "../scheduled/TimeDialog.tsx";
import { formatSendAt } from "../scheduled/times.ts";
import { closeReminder, useBookmarkDialogs } from "./dialogStore.ts";
import { changeBookmark, useMarks } from "./queries.ts";
import {
  LATEST_REMINDER_MS,
  presetTime,
  REMINDER_PRESETS,
  type ReminderPreset,
} from "./times.ts";
import "./bookmarks.css";

const LABELS = {
  in30Minutes: "bookmarks.in30Minutes",
  inHour: "schedule.inHour",
  in3Hours: "bookmarks.in3Hours",
  tomorrow: "schedule.tomorrow",
} as const satisfies Record<ReminderPreset, string>;

export function ReminderDialog() {
  const remind = useBookmarkDialogs((state) => state.remind);
  // Close on unmount, so the next account starts with it closed.
  useEffect(() => closeReminder, []);
  return (
    <ReminderQuestion
      key={remind?.messageId}
      open={remind !== null}
      messageId={remind?.messageId ?? ""}
      at={remind?.at ?? null}
    />
  );
}

function ReminderQuestion({
  open,
  messageId,
  at,
}: {
  open: boolean;
  messageId: string;
  at: string | null;
}) {
  const formId = useId();
  const [picking, setPicking] = useState(false);
  const t = useT(chat);
  const client = useQueryClient();
  const saved = useMarks().data?.has(messageId) ?? false;
  const [busy, setBusy] = useState<ReminderPreset | "picked" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const set = async (choice: ReminderPreset | "picked", remindAt: Date) => {
    const stamp = takeStamp();
    if (busy || !stamp) return;
    setBusy(choice);
    setError(null);
    try {
      await changeBookmark(
        client,
        stamp,
        messageId,
        saved ? { do: "remind", remindAt } : { do: "save", remindAt },
      );
      if (!stampHolds(stamp)) return;
      closeReminder();
      notify(
        translate(chat, "bookmarks.reminderSet", {
          when: formatSendAt(remindAt.toISOString(), new Date()),
        }),
      );
    } catch (failed) {
      if (!stampHolds(stamp)) return;
      const code =
        failed instanceof ApiError ? failed.fields.remind_at : undefined;
      setError(
        code
          ? fieldMessage("remind_at", code)
          : failed instanceof ApiError
            ? apiErrorMessage(failed)
            : translate(chat, "bookmarks.notSaved"),
      );
    } finally {
      setBusy(null);
    }
  };
  return (
    <Modal
      open={open}
      onClose={closeReminder}
      title={t("bookmarks.remindTitle")}
      footer={
        picking ? (
          <TimeActions
            form={formId}
            label={t("bookmarks.remind")}
            pending={busy === "picked"}
            onClose={closeReminder}
          />
        ) : undefined
      }
    >
      <div className="reminder">
        {REMINDER_PRESETS.map((preset) => (
          <button
            key={preset}
            type="button"
            className="shell-menu-item"
            disabled={busy !== null}
            onClick={() => void set(preset, presetTime(preset, new Date()))}
          >
            {t(LABELS[preset], {
              time: formatTime(presetTime(preset, new Date())),
            })}
          </button>
        ))}
        {picking ? null : (
          <button
            type="button"
            className="shell-menu-item"
            disabled={busy !== null}
            onClick={() => setPicking(true)}
          >
            {t("schedule.pick")}
          </button>
        )}
      </div>
      {error ? (
        <p role="alert" className="saved-error">
          {error}
        </p>
      ) : null}
      {picking ? (
        <TimeForm
          id={formId}
          field="remind_at"
          autoFocus
          latest={LATEST_REMINDER_MS}
          current={at ?? undefined}
          onConfirm={(picked) => void set("picked", picked)}
        />
      ) : null}
    </Modal>
  );
}
