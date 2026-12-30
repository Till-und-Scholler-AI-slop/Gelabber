// Server settings › Statistik (GEL-288): how many took part last week in one
// sentence, one chart of the weeks, and the busiest channels. The chart shows
// every number it draws; a table has the same ones for whoever does not see
// it.

import { useRef, useState, type CSSProperties } from "react";

import { InfoIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { SettingsGroup } from "../components/SettingsRows.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { Strip } from "../components/ui/Strip.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate, formatNumber } from "../i18n/format.ts";
import { useServerStats } from "../servers/queries.ts";
import type {
  BusyChannel,
  ServerDetail,
  StatsCount,
  StatsWeek,
} from "../servers/types.ts";
import "./serverStats.css";

/** Where a number that is not told stands among the others: 1 or 2. */
const drawn = (count: StatsCount) => count ?? 1.5;
const most = (counts: StatsCount[]) => Math.max(1, ...counts.map(drawn));

function Bar({ count, top }: { count: StatsCount; top: number }) {
  if (count === 0) return null;
  return (
    <span
      className="server-stats-bar"
      data-few={count === null ? "" : undefined}
      style={{ "--share": drawn(count) / top } as CSSProperties}
    />
  );
}

const weekLabel = (week: string) =>
  formatDate(week, { day: "2-digit", month: "2-digit", timeZone: "UTC" });

/** "43 waren letzte Woche aktiv, 2 mehr als in der Woche davor": the last
 * week that is over, or in the first one what there is of it. What is not
 * told is not compared either. */
export function lastWeekSaid(weeks: readonly StatsWeek[]): string {
  const said = (count: StatsCount) =>
    count === null
      ? translate(serverSettings, "stats.saidFew")
      : count === 0
        ? translate(serverSettings, "stats.saidNobody")
        : translate(serverSettings, "stats.saidWere", {
            count: formatNumber(count),
          });
  const [before, last, now] = [3, 2, 1].map((back) => weeks.at(-back));
  if (!last)
    return translate(serverSettings, "stats.saidNow", {
      active: said(now?.active_members ?? 0),
    });
  const count = last.active_members;
  const active = said(count);
  const earlier = before?.active_members ?? null;
  if ((!count && !earlier) || count === null || earlier === null)
    return translate(serverSettings, "stats.saidLast", { active });
  if (count === earlier)
    return translate(serverSettings, "stats.saidSame", { active });
  return translate(
    serverSettings,
    count > earlier ? "stats.saidMore" : "stats.saidFewer",
    { active, count: formatNumber(Math.abs(count - earlier)) },
  );
}

export function StatsPanel({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const { data, error, isFetching, refetch } = useServerStats(server.id);
  const [explained, setExplained] = useState(false);
  const info = useRef<HTMLButtonElement>(null);
  const [picked, setPicked] = useState<Measure["key"]>("active_members");
  if (!data)
    return error ? (
      <LoadError
        message={t("stats.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    ) : (
      <p className="settings-hint">{t("stats.loading")}</p>
    );

  const measures: Measure[] = [
    { key: "active_members", label: t("stats.active") },
    { key: "joins", label: t("stats.joins") },
    { key: "leaves", label: t("stats.leaves") },
    ...(data.takes_requests
      ? [{ key: "requests", label: t("stats.requests") } as const]
      : []),
  ];
  const measure = measures.find(({ key }) => key === picked) ?? measures[0]!;
  const counted = t("stats.since", {
    date: formatDate(data.since, { dateStyle: "medium" }),
  });
  return (
    <div className="server-stats">
      <div>
        <h2 className="server-stats-said">
          {lastWeekSaid(data.weeks)}
          <IconButton
            ref={info}
            size="sm"
            label={t("stats.howCounted")}
            icon={<InfoIcon size={16} />}
            aria-expanded={explained}
            onClick={() => setExplained((open) => !open)}
          />
        </h2>
        <Popover
          open={explained}
          onClose={() => setExplained(false)}
          anchor={info}
          label={t("stats.howCounted")}
          className="server-stats-info"
          sheet={false}
        >
          <p tabIndex={-1}>{counted}</p>
        </Popover>
        <Strip
          label={t("stats.shown")}
          options={measures.map(({ key, label }) => ({ value: key, label }))}
          value={measure.key}
          onChange={setPicked}
        />
        <WeeklyChart measure={measure} weeks={data.weeks} />
        <div className="sr-only">
          <WeeklyTable measures={measures} weeks={data.weeks} />
        </div>
      </div>
      <BusyList
        title={t("stats.textChannels")}
        empty={t("stats.noMessages")}
        channels={data.text_channels}
        server={server}
        amount={(count) =>
          count === null
            ? t("stats.fewMessages")
            : t("stats.messages", { count })
        }
      />
      <BusyList
        title={t("stats.voiceChannels")}
        empty={t("stats.noVoice")}
        channels={data.voice_channels}
        server={server}
        amount={(count) =>
          count === null ? t("stats.fewMinutes") : t("stats.minutes", { count })
        }
      />
    </div>
  );
}

type Measure = {
  key: Exclude<keyof StatsWeek, "week">;
  label: string;
};

function WeeklyChart({
  measure: { key },
  weeks,
}: {
  measure: Measure;
  weeks: StatsWeek[];
}) {
  const top = most(weeks.map((week) => week[key]));
  return (
    <div className="server-stats-chart">
      <div className="server-stats-weeks" aria-hidden="true">
        {weeks.map((week) => (
          <div key={week.week} className="server-stats-week">
            <div className="server-stats-week__plot">
              <span className="server-stats-week__count">
                {week[key] === null ? "<3" : formatNumber(week[key])}
              </span>
              <Bar count={week[key]} top={top} />
            </div>
            <span className="server-stats-week__label">
              {weekLabel(week.week)}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}

function WeeklyTable({
  measures,
  weeks,
}: {
  measures: Measure[];
  weeks: StatsWeek[];
}) {
  const t = useT(serverSettings);
  return (
    <table>
      <caption>{t("stats.table")}</caption>
      <thead>
        <tr>
          <th scope="col">{t("stats.week")}</th>
          {measures.map(({ key, label }) => (
            <th key={key} scope="col">
              {label}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {weeks.map((week) => (
          <tr key={week.week}>
            <th scope="row">
              {formatDate(week.week, {
                dateStyle: "medium",
                timeZone: "UTC",
              })}
            </th>
            {measures.map(({ key }) => (
              <td key={key}>
                {week[key] === null
                  ? t("stats.fewer")
                  : formatNumber(week[key])}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function BusyList({
  title,
  empty,
  channels,
  server,
  amount,
}: {
  title: string;
  empty: string;
  channels: BusyChannel[];
  server: ServerDetail;
  amount: (count: StatsCount) => string;
}) {
  // A channel this page does not know was made or opened just now.
  const rows = channels.flatMap(({ channel_id, count }) => {
    const channel = server.channels.find(({ id }) => id === channel_id);
    return channel ? [{ id: channel_id, name: channel.name, count }] : [];
  });
  const top = most(rows.map((row) => row.count));
  return (
    <SettingsGroup title={title}>
      {rows.length === 0 ? <p className="settings-hint">{empty}</p> : null}
      <ol className="server-stats-busy">
        {rows.map(({ id, name, count }) => (
          <li key={id}>
            <span className="server-stats-busy__name">{name}</span>
            <span className="server-stats-busy__count">{amount(count)}</span>
            <span className="server-stats-busy__track" aria-hidden="true">
              <Bar count={count} top={top} />
            </span>
          </li>
        ))}
      </ol>
    </SettingsGroup>
  );
}
