// "Event erstellen" and "Event bearbeiten" (GEL-280). Times are typed and
// shown in this device's time zone and sent in UTC.

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";

import { stampHolds, takeStamp } from "../auth/scope.ts";
import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { confirmAction } from "../components/confirm.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { Modal } from "../components/Modal.tsx";
import { Button } from "../components/ui/Button.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Textarea } from "../components/ui/Textarea.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { fromLocalDateTime, localDateTime } from "../lib/localDateTime.ts";
import { suggestedTime } from "../scheduled/times.ts";
import type { ServerDetail } from "../servers/types.ts";
import {
  cancelEvent,
  createEvent,
  EVENT_DESCRIPTION_MAX,
  EVENT_TITLE_MAX,
  updateEvent,
  type EventPlan,
  type ServerEvent,
} from "./api.ts";
import { voiceChannels } from "./channels.ts";
import { eventsKey } from "./queries.ts";

/** Closed, it stays to hand the keyboard back; each opening is a new one
 * (`key`). */
export function EventDialog({
  open,
  server,
  event,
  onClose,
}: {
  open: boolean;
  server: ServerDetail;
  /** The event to change; without one it creates one. */
  event: ServerEvent | null;
  onClose: () => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const client = useQueryClient();
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const channels = voiceChannels(server);
  const [first] = useState(() => ({
    title: event?.title ?? "",
    description: event?.description ?? "",
    channelId: event?.channel_id ?? channels[0]?.id ?? "",
    starts: localDateTime(
      event ? new Date(event.starts_at) : suggestedTime(new Date()),
    ),
    ends: event?.ends_at ? localDateTime(new Date(event.ends_at)) : "",
  }));
  const [values, setValues] = useState(first);
  const { errors, clear, clearField, setFields, fromError, cooldown } =
    useFormErrors(form);
  const set = (change: Partial<typeof first>, field: string) => {
    clearField(field);
    setValues((was) => ({ ...was, ...change }));
  };

  const write = useMutation({
    mutationFn: async (plan: EventPlan | "cancel") => {
      const stamp = takeStamp();
      if (plan !== "cancel")
        await (event
          ? updateEvent(event.id, plan)
          : createEvent(server.id, plan));
      else if (event) await cancelEvent(event.id);
      if (!stampHolds(stamp)) return;
      void client.invalidateQueries({ queryKey: eventsKey(stamp, server.id) });
      onClose();
    },
    onError: fromError,
    networkMode: "always",
    retry: false,
  });

  /** A field's time; one left as it was keeps its seconds. */
  const time = (value: string, was: string, stored?: string | null) =>
    stored && value === was
      ? stored
      : (fromLocalDateTime(value)?.toISOString() ?? null);
  const submit = () => {
    if (write.isPending || cooldown > 0) return;
    clear();
    const starts = time(values.starts, first.starts, event?.starts_at);
    const ends = time(values.ends, first.ends, event?.ends_at);
    const problems: Record<string, string> = {};
    if (!values.title.trim())
      problems.title = fieldMessage("title", "required");
    if (starts === null)
      problems.starts_at = fieldMessage("starts_at", "required");
    else if (ends !== null && Date.parse(ends) <= Date.parse(starts))
      problems.ends_at = fieldMessage("ends_at", "too_soon");
    if (starts === null || Object.keys(problems).length > 0) {
      setFields(problems);
      return;
    }
    write.mutate({
      title: values.title.trim(),
      description: values.description.trim(),
      channel_id: values.channelId,
      starts_at: starts,
      ends_at: ends,
    });
  };
  const askToCancel = async () => {
    const sure = await confirmAction({
      title: translate(servers, "events.cancelTitle"),
      message: translate(servers, "events.cancelHint", {
        title: event?.title ?? "",
      }),
      confirmLabel: translate(servers, "events.cancel"),
      tone: "danger",
    });
    if (sure) write.mutate("cancel");
  };

  const formId = `${id}-form`;
  const channelId = `${id}-channel`;
  const descriptionId = `${id}-description`;
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={event ? t("events.editTitle") : t("events.create")}
      dirty={(Object.keys(first) as (keyof typeof first)[]).some(
        (key) => values[key] !== first[key],
      )}
      footer={
        <>
          {event ? (
            <Button
              variant="danger"
              className="mr-auto"
              disabled={write.isPending}
              onClick={() => void askToCancel()}
            >
              {t("events.cancel")}
            </Button>
          ) : null}
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            disabled={cooldown > 0}
            pending={write.isPending}
          >
            {event ? tc("save") : t("events.create")}
          </Button>
        </>
      }
    >
      <form
        ref={form}
        id={formId}
        noValidate
        className="flex flex-col gap-4"
        onSubmit={(submitted) => {
          submitted.preventDefault();
          submit();
        }}
      >
        <FormError message={errors.form} reference={errors.reference} />
        <Field
          id={`${id}-title`}
          label={t("events.title")}
          autoFocus
          autoComplete="off"
          maxLength={EVENT_TITLE_MAX}
          value={values.title}
          error={errors.fields.title}
          onChange={(e) => set({ title: e.target.value }, "title")}
        />
        <div className="event-form__times">
          <Field
            id={`${id}-starts`}
            label={t("events.start")}
            type="datetime-local"
            value={values.starts}
            error={errors.fields.starts_at}
            onChange={(e) => set({ starts: e.target.value }, "starts_at")}
          />
          <Field
            id={`${id}-ends`}
            label={t("events.end")}
            type="datetime-local"
            min={values.starts}
            value={values.ends}
            error={errors.fields.ends_at}
            onChange={(e) => set({ ends: e.target.value }, "ends_at")}
          />
        </div>
        <FormField
          id={channelId}
          label={t("events.channel")}
          error={errors.fields.channel_id}
        >
          <Select
            id={channelId}
            value={values.channelId}
            invalid={Boolean(errors.fields.channel_id)}
            aria-describedby={fieldDescription(channelId, {
              error: errors.fields.channel_id,
            })}
            onChange={(e) => set({ channelId: e.target.value }, "channel_id")}
          >
            {channels.map((channel) => (
              <option key={channel.id} value={channel.id}>
                {channel.name}
              </option>
            ))}
          </Select>
        </FormField>
        <FormField
          id={descriptionId}
          label={t("events.description")}
          error={errors.fields.description}
        >
          <Textarea
            id={descriptionId}
            rows={3}
            maxLength={EVENT_DESCRIPTION_MAX}
            value={values.description}
            invalid={Boolean(errors.fields.description)}
            aria-describedby={fieldDescription(descriptionId, {
              error: errors.fields.description,
            })}
            onChange={(e) =>
              set({ description: e.target.value }, "description")
            }
          />
        </FormField>
      </form>
    </Modal>
  );
}
