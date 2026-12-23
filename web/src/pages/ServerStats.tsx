// The server settings section "Statistik" (GEL-288): how many joined, left,
// asked to join and took part per week, and the busiest channels. The charts
// show every number they draw; the table has the same ones for whoever does
// not see them.

import type { CSSProperties } from "react";

import { LoadError } from "../components/LoadError.tsx";
import { useT } from "../i18n/catalog.ts";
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

export function StatsPanel({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const { data, error, isFetching, refetch } = useServerStats(server.id);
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
    {
      key: "active_members",
      label: t("stats.active"),
      hint: t("stats.activeHint"),
    },
    { key: "joins", label: t("stats.joins") },
    { key: "leaves", label: t("stats.leaves"), hint: t("stats.leavesHint") },
    ...(data.takes_requests
      ? [{ key: "requests", label: t("stats.requests") } as const]
      : []),
  ];
  return (
    <div className="server-stats">
      <p className="settings-hint">
        {t("stats.since", {
          date: formatDate(data.since, { dateStyle: "medium" }),
        })}
      </p>
      {measures.map((measure) => (
        <WeeklyChart key={measure.key} measure={measure} weeks={data.weeks} />
      ))}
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
      <details className="server-stats-table">
        <summary>{t("stats.table")}</summary>
        <WeeklyTable measures={measures} weeks={data.weeks} />
      </details>
    </div>
  );
}

type Measure = {
  key: Exclude<keyof StatsWeek, "week">;
  label: string;
  hint?: string;
};

function WeeklyChart({
  measure: { key, label, hint },
  weeks,
}: {
  measure: Measure;
  weeks: StatsWeek[];
}) {
  const top = most(weeks.map((week) => week[key]));
  return (
    <figure className="server-stats-chart">
      <figcaption>
        <h3>{label}</h3>
        {hint ? <p className="settings-hint">{hint}</p> : null}
      </figcaption>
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
    </figure>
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
    <div className="server-stats-table__scroll">
      <table>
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
    </div>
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
    <section className="server-stats-busy">
      <h3>{title}</h3>
      {rows.length === 0 ? <p className="settings-hint">{empty}</p> : null}
      <ol>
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
    </section>
  );
}
