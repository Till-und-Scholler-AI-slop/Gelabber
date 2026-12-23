// When to remind of a message: four times to pick from, or any date and
// time. Asked from the message's menu and from the "Saved" list.

import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage, fieldMessage } from "../auth/rules.ts";
import { stampHolds, takeStamp } from "../auth/scope.ts";
import { Modal } from "../components/Modal.tsx";
import { notify } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatTime } from "../i18n/format.ts";
import { TimeForm } from "../scheduled/TimeDialog.tsx";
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
  const t = useT(chat);
  const remind = useBookmarkDialogs((state) => state.remind);
  return (
    <Modal
      open={remind !== null}
      onClose={closeReminder}
      title={t("bookmarks.remindTitle")}
    >
      {remind ? (
        <ReminderForm
          key={remind.messageId}
          messageId={remind.messageId}
          at={remind.at}
        />
      ) : null}
    </Modal>
  );
}

function ReminderForm({
  messageId,
  at,
}: {
  messageId: string;
  at: string | null;
}) {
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
    <div className="reminder">
      <ul className="reminder-presets">
        {REMINDER_PRESETS.map((preset) => (
          <li key={preset}>
            <Button
              className="w-full"
              pending={busy === preset}
              disabled={busy !== null}
              onClick={() => void set(preset, presetTime(preset, new Date()))}
            >
              {t(LABELS[preset], {
                time: formatTime(presetTime(preset, new Date())),
              })}
            </Button>
          </li>
        ))}
      </ul>
      {error ? (
        <p role="alert" className="saved-error">
          {error}
        </p>
      ) : null}
      <TimeForm
        field="remind_at"
        latest={LATEST_REMINDER_MS}
        current={at ?? undefined}
        confirmLabel={t("bookmarks.remind")}
        pending={busy === "picked"}
        onClose={closeReminder}
        onConfirm={(picked) => void set("picked", picked)}
      />
    </div>
  );
}
