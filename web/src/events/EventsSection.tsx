// "Events" on a server's overview (GEL-280): what is planned, who is going,
// and "Event erstellen" for whoever manages channels.

import { useNavigate } from "@tanstack/react-router";
import { useId, useState } from "react";

import { useUserId } from "../auth/scope.ts";
import { Avatar } from "../components/Avatar.tsx";
import { CheckIcon, PlusIcon, SpeakerIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { useMinute } from "../lib/useMinute.ts";
import { memberPicture } from "../people/displayName.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { can } from "../servers/permissions.ts";
import { previewing } from "../servers/preview.ts";
import type { ServerDetail } from "../servers/types.ts";
import { canJoinVoice, joinCall } from "../voice/joinChannel.ts";
import { useVoice } from "../voice/session.ts";
import { currentCall } from "../voice/watchLive.ts";
import type { ServerEvent } from "./api.ts";
import { voiceChannels } from "./channels.ts";
import { EventDialog } from "./EventDialog.tsx";
import { useServerEvents, useSetGoing } from "./queries.ts";
import { endOf, eventTime, hasBegun } from "./times.ts";
import "./events.css";

export function EventsSection({ server }: { server: ServerDetail }) {
  const t = useT(servers);
  const heading = useId();
  const { data } = useServerEvents(server.id);
  const now = useMinute(
    Boolean(data?.length),
    data?.flatMap((event) => [Date.parse(event.starts_at), endOf(event)]),
  );
  // `turn` tells one opening of the dialog from the next.
  const [dialog, setDialog] = useState<{
    open: boolean;
    turn: number;
    event: ServerEvent | null;
  }>({ open: false, turn: 0, event: null });
  if (!data) return null;
  const events = data.filter((event) => endOf(event) > now.getTime());
  const creates =
    can(server, "manage_channels") && voiceChannels(server).length > 0;
  const show = (event: ServerEvent | null) =>
    setDialog(({ turn }) => ({ open: true, turn: turn + 1, event }));
  if (events.length === 0 && !creates && !dialog.open) return null;
  return (
    <section className="overview-events" aria-labelledby={heading}>
      <div className="overview-events__head">
        <h2 id={heading} className="overview-heading">
          {t("events.heading")}
        </h2>
        {creates ? (
          <Button
            size="sm"
            icon={<PlusIcon size={15} />}
            onClick={() => show(null)}
          >
            {t("events.create")}
          </Button>
        ) : null}
      </div>
      {events.length > 0 ? (
        <ul className="overview-calls__list">
          {events.map((event) => (
            <EventRow
              key={event.id}
              server={server}
              event={event}
              now={now}
              onEdit={() => show(event)}
            />
          ))}
        </ul>
      ) : (
        <p className="overview-events__none">{t("events.none")}</p>
      )}
      <EventDialog
        key={dialog.turn}
        open={dialog.open}
        server={server}
        event={dialog.event}
        onClose={() => setDialog((was) => ({ ...was, open: false }))}
      />
    </section>
  );
}

function EventRow({
  server,
  event,
  now,
  onEdit,
}: {
  server: ServerDetail;
  event: ServerEvent;
  now: Date;
  onEdit: () => void;
}) {
  const t = useT(servers);
  useCurrentLocale();
  const navigate = useNavigate();
  const me = useUserId();
  const showPerson = useShownPerson();
  const going = useSetGoing(server.id);
  const call = useVoice(currentCall);
  const titleId = useId();
  const channel = server.channels.find((row) => row.id === event.channel_id);
  const person = (who: ServerEvent["people"][number]) => {
    const member = server.members.find((row) => row.user_id === who.id);
    return {
      name: who.id === me ? t("overview.you") : showPerson(who).name,
      picture: member ? memberPicture(member) : who.avatar_url,
    };
  };
  const begun = hasBegun(event, now);
  // A role preview changes nothing (GEL-110).
  const preview = previewing(server.id);
  const here = call === `${server.id}/${event.channel_id}`;
  const rest = event.going_count - event.people.length;
  // As "Beitreten" of a call: the page opens and the call starts.
  const join = () => {
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId: event.channel_id },
    });
    joinCall({
      serverId: server.id,
      channelId: event.channel_id,
      channelName: channel?.name ?? "",
    });
  };
  return (
    <li className="overview-event" aria-labelledby={titleId}>
      <div className="overview-event__text">
        <h3 id={titleId} className="overview-event__title">
          {event.title}
        </h3>
        <p className="overview-event__meta">
          <time dateTime={event.starts_at}>{eventTime(event, now)}</time>
          {begun ? (
            <span className="overview-event__now">{t("events.running")}</span>
          ) : null}
          <span className="overview-event__channel">
            <SpeakerIcon size={13} />
            {channel?.name}
          </span>
          {event.creator ? (
            <span>
              {event.creator.id === me
                ? t("events.byYou")
                : t("events.by", { name: person(event.creator).name })}
            </span>
          ) : null}
        </p>
        {event.description ? (
          <p className="overview-event__description">{event.description}</p>
        ) : null}
        {event.going_count > 0 ? (
          <div className="overview-event__going">
            <ul aria-label={t("events.going")}>
              {event.people.map((who) => {
                const { name, picture } = person(who);
                return (
                  <li key={who.id}>
                    <Avatar
                      id={who.id}
                      name={who.name}
                      url={picture}
                      title={name}
                    />
                  </li>
                );
              })}
            </ul>
            <span>
              {rest > 0
                ? `${t("overview.callMore", { count: rest })} · `
                : null}
              {t("events.goingCount", { count: event.going_count })}
            </span>
          </div>
        ) : null}
      </div>
      <div className="overview-event__actions">
        {event.editable && !preview ? (
          <Button
            size="sm"
            variant="ghost"
            aria-describedby={titleId}
            onClick={onEdit}
          >
            {t("events.edit")}
          </Button>
        ) : null}
        <Button
          size="sm"
          aria-pressed={event.going}
          disabled={preview}
          aria-describedby={titleId}
          icon={event.going ? <CheckIcon size={15} /> : undefined}
          onClick={() => going.mutate({ id: event.id, going: !event.going })}
        >
          {t("events.going")}
        </Button>
        {begun && !here && canJoinVoice(server) ? (
          <Button
            size="sm"
            variant="primary"
            aria-describedby={titleId}
            icon={<SpeakerIcon size={15} />}
            onClick={join}
          >
            {t("overview.join")}
          </Button>
        ) : null}
      </div>
    </li>
  );
}
