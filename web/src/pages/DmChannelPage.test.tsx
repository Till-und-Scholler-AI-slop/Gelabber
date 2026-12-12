// A link to a conversation the viewer is not part of says so (GEL-310); one
// that went while it was theirs closes as before.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "../api/client.ts";

const fixture = vi.hoisted(() => ({
  dm: {} as Record<string, unknown>,
  dms: {} as Record<string, unknown>,
}));

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useParams: () => ({ channelId: "d1" }),
  useNavigate: () => () => Promise.resolve(),
  Link: ({ children, to }: { children: ReactNode; to: string }) => (
    <a href={to}>{children}</a>
  ),
}));
vi.mock("@tanstack/react-query", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-query")>()),
  useQueryClient: () => ({}),
}));
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "u1",
}));
vi.mock("../dms/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/queries.ts")>()),
  useDm: () => fixture.dm,
  useDms: () => fixture.dms,
  forgetDm: () => {},
}));

import { DmChannelPage } from "./DmChannelPage.tsx";

const gone = {
  data: undefined,
  error: new ApiError("not_found", 404, "not_found"),
  isFetching: false,
  refetch: () => {},
};

beforeEach(() => {
  fixture.dm = gone;
});

describe("a conversation the API calls gone", () => {
  it("says there is no access when it never was the viewer's", () => {
    for (const dms of [
      { data: [], isError: false },
      { data: undefined, isError: true },
    ]) {
      fixture.dms = dms;
      const html = renderToStaticMarkup(<DmChannelPage />);
      expect(html).toContain("<h1>Kein Zugriff</h1>");
      expect(html).toContain(
        "Du hast keinen Zugriff auf diesen Kanal oder diese Unterhaltung.",
      );
      expect(html).not.toContain("not_found");
    }
  });

  it("waits for the list before it says so", () => {
    fixture.dms = { data: undefined, isError: false };
    expect(renderToStaticMarkup(<DmChannelPage />)).toBe("");
  });

  it("closes as before when it was in the list", () => {
    fixture.dms = {
      data: [
        {
          id: "d1",
          created_at: "2026-01-01T00:00:00Z",
          peer: { id: "u2", name: "Bea", avatar_url: null },
        },
      ],
      isError: false,
    };
    expect(renderToStaticMarkup(<DmChannelPage />)).toBe("");
  });
});
