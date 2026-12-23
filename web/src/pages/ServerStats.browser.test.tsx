import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/session.ts";
import type { Channel, ServerDetail, ServerStats } from "../servers/types.ts";
import { StatsPanel } from "./ServerStats.tsx";

const channel = (id: string, name: string, kind: "text" | "voice") =>
  ({ id, name, kind }) as Channel;
const SERVER = {
  id: "s1",
  name: "Wohnzimmer",
  channels: [
    channel("c1", "allgemein", "text"),
    channel("c2", "spiele", "text"),
    channel("v1", "Sofa", "voice"),
  ],
} as unknown as ServerDetail;
const STATS: ServerStats = {
  since: "2026-12-16T12:00:00Z",
  weeks: [
    {
      week: "2026-12-14",
      joins: 4,
      leaves: null,
      requests: 7,
      active_members: 1200,
    },
    {
      week: "2026-12-21",
      joins: 0,
      leaves: 0,
      requests: 0,
      active_members: 3,
    },
  ],
  takes_requests: true,
  text_channels: [
    { channel_id: "c1", count: 1284 },
    { channel_id: "c2", count: null },
    { channel_id: "unknown", count: 9 },
  ],
  voice_channels: [],
};

let answer: ServerStats | undefined;

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: { id: "lena", name: "Lena", email: "lena@example.test" } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((url: string) => {
      expect(url).toBe("/api/servers/s1/stats");
      return Promise.resolve(
        new Response(JSON.stringify(answer ?? { error: "internal" }), {
          status: answer ? 200 : 500,
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  vi.unstubAllGlobals();
});

async function show(stats?: ServerStats) {
  answer = stats;
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <StatsPanel server={SERVER} />
    </QueryClientProvider>,
  );
}

const table = () =>
  [...document.querySelectorAll("table tr")].map((row) =>
    [...row.children].map((cell) => cell.textContent),
  );

it("has every weekly number in a table, and small ones only as fewer than 3", async () => {
  await show(STATS);
  await page.getByText("Wochenzahlen als Tabelle").click();
  await expect.element(page.getByRole("table")).toBeVisible();
  expect(table()).toEqual([
    [
      "Woche ab",
      "Aktive Mitglieder",
      "Neue Mitglieder",
      "Austritte",
      "Beitrittsanfragen",
    ],
    ["14.12.2026", "1.200", "4", "weniger als 3", "7"],
    ["21.12.2026", "3", "0", "0", "0"],
  ]);
  await expect
    .element(page.getByText(/^Gezählt wird seit dem 16\.12\.2026\./))
    .toBeVisible();
});

it("draws a week's bar as tall as its number", async () => {
  await show(STATS);
  await expect
    .element(page.getByRole("heading", { name: "Aktive Mitglieder" }))
    .toBeVisible();
  const bars = [...document.querySelectorAll(".server-stats-chart")].map(
    (chart) =>
      [...chart.querySelectorAll(".server-stats-week__plot")].map(
        (week) =>
          week.querySelector(".server-stats-bar")?.getBoundingClientRect()
            .height ?? 0,
      ),
  );
  // 3 beside 1,200 still shows; a week without any has no bar.
  expect(bars).toEqual([
    [72, 2],
    [72, 0],
    [72, 0],
    [72, 0],
  ]);
});

it("ranks the busiest channels it knows, and says when there are none", async () => {
  await show(STATS);
  await expect.element(page.getByText("1.284 Nachrichten")).toBeVisible();
  const rows = page
    .getByRole("listitem")
    .elements()
    .map((row) => row.textContent);
  expect(rows).toEqual([
    "allgemein1.284 Nachrichten",
    "spieleweniger als 3 Nachrichten",
  ]);
  await expect.element(page.getByText("Noch keine Gespräche.")).toBeVisible();
});

it("leaves out the join requests of a server that takes none", async () => {
  await show({ ...STATS, takes_requests: false });
  await expect
    .element(page.getByRole("heading", { name: "Neue Mitglieder" }))
    .toBeVisible();
  expect(document.body.textContent).not.toContain("Beitrittsanfragen");
});

it("says when the numbers could not load, and tries again", async () => {
  await show();
  await expect
    .element(page.getByText("Die Statistik konnte nicht geladen werden."))
    .toBeVisible();
  answer = STATS;
  await page.getByRole("button", { name: "Erneut versuchen" }).click();
  await expect.element(page.getByText("1.284 Nachrichten")).toBeVisible();
});
