// The composer appears anew in every channel; it asks for the server's
// upload limits at most every five minutes (GEL-781).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));

import { useAttachmentLimits } from "./attachmentLimits.ts";

const MIB = 1024 * 1024;
const START = Date.parse("2026-12-29T12:00:00Z");
const MINUTE = 60_000;

let fileMax: number;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: START });
  fileMax = 30 * MIB;
  sent.api.mockReset();
  sent.api.mockImplementation(async () => ({
    used: 0,
    limit: null,
    resets_at: "2026-12-30T00:00:00Z",
    file_max: fileMax,
    message_max: 100 * MIB,
  }));
});
afterEach(() => vi.useRealTimers());

function Composer() {
  return <p>{useAttachmentLimits("u1").file / MIB} MiB</p>;
}

it("reuses the limits for five minutes, then takes over a changed one", async () => {
  const client = new QueryClient();
  const inChannel = (id: string) => (
    <QueryClientProvider client={client}>
      <Composer key={id} />
    </QueryClientProvider>
  );
  const screen = await render(inChannel("a"));
  await expect.element(screen.getByText("30 MiB")).toBeVisible();

  fileMax = 500 * MIB;
  vi.setSystemTime(START + 4 * MINUTE);
  await screen.rerender(inChannel("b"));
  document.dispatchEvent(new Event("visibilitychange", { bubbles: true }));
  await screen.rerender(inChannel("c"));
  await expect.element(screen.getByText("30 MiB")).toBeVisible();
  expect(sent.api).toHaveBeenCalledTimes(1);

  vi.setSystemTime(START + 5 * MINUTE + 1);
  await screen.rerender(inChannel("d"));
  await expect.element(screen.getByText("500 MiB")).toBeVisible();
  expect(sent.api).toHaveBeenCalledTimes(2);
});
