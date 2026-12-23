// GEL-282: a closed conversation opened from a link or a search hit comes
// back into the list; one closed elsewhere while it is on screen does not.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import type { DirectMessage } from "./types.ts";

const fixture = vi.hoisted(() => ({ writes: [] as string[] }));

vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: (path: string, options: { method?: string; body?: unknown } = {}) => {
    fixture.writes.push(
      `${options.method ?? "GET"} ${path} ${JSON.stringify(options.body)}`,
    );
    return Promise.resolve(open);
  },
}));

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { dmKeys, useReopenClosedDm } from "./queries.ts";

const ME = "00000000-0000-4000-8000-0000000000e1";
const open: DirectMessage = {
  id: "d-bo",
  kind: "dm",
  callable: true,
  created_at: "2026-12-01T00:00:00Z",
  peer: { id: "u-bo", name: "Bo", avatar_url: null },
};
const closed: DirectMessage = { ...open, closed_at: "2026-12-21T06:00:00Z" };

let client: QueryClient;
function Shown({ dm }: { dm: DirectMessage | undefined }) {
  useReopenClosedDm(dm);
  return null;
}
const shown = (dm: DirectMessage | undefined) => (
  <QueryClientProvider client={client}>
    <Shown dm={dm} />
  </QueryClientProvider>
);
const listed = () =>
  client
    .getQueryData<DirectMessage[]>(dmKeys.list(ME, scopeGeneration()))
    ?.map((dm) => dm.id);

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: { id: ME, name: "Lena" } as never,
  });
  client = new QueryClient();
  client.setQueryData(dmKeys.list(ME, scopeGeneration()), []);
  fixture.writes = [];
});
afterEach(() => useSession.setState({ status: "unknown", user: null }));

describe("a closed conversation on screen", () => {
  it("opens it again once, and it is listed", async () => {
    const screen = await render(shown(undefined));
    await screen.rerender(shown(closed));
    await expect.poll(listed).toEqual(["d-bo"]);
    await screen.rerender(shown({ ...closed }));
    expect(fixture.writes).toEqual([`POST /dms {"user_id":"u-bo"}`]);
  });

  it("leaves one closed elsewhere while it is shown", async () => {
    const screen = await render(shown(open));
    await screen.rerender(shown(closed));
    // The next conversation opened closed is reopened, this one was not.
    await screen.rerender(
      shown({
        ...closed,
        id: "d-mara",
        peer: { ...closed.peer, id: "u-mara" },
      }),
    );
    await expect
      .poll(() => fixture.writes)
      .toEqual([`POST /dms {"user_id":"u-mara"}`]);
  });
});
