import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const api = vi.hoisted(() => vi.fn());
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api,
}));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  useNavigate: () => () => Promise.resolve(),
}));

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { fakeUser } from "../auth/user.testing.ts";
import { AddFriendsDialog, GroupDialog } from "./GroupDialogs.tsx";
import type { Group } from "./types.ts";

const FAULT =
  "Auf dem Server ist etwas schiefgelaufen. Referenz: 0123456789abcdef";
const noop = () => {};
const group: Group = {
  id: "g1",
  kind: "group",
  callable: true,
  name: "Spieleabend",
  created_at: "2026-12-01T00:00:00Z",
  members: [
    {
      id: "u1",
      name: "Lena",
      avatar_url: null,
      joined_at: "2026-12-01T00:00:00Z",
    },
  ],
};

const show = (dialog: ReactNode) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      {dialog}
    </QueryClientProvider>,
  );

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: fakeUser("u1", "Lena"),
  });
  api.mockImplementation((path: string, options?: { method?: string }) => {
    if (options?.method)
      return Promise.reject(
        new ApiError("internal", 500, "", {}, null, {
          error: "internal",
          request_id: "0123456789abcdef",
        }),
      );
    return Promise.resolve(
      path === "/friends"
        ? {
            friends: [
              {
                user: {
                  id: "u2",
                  name: "Jonas",
                  username: "jonas",
                  avatar_url: null,
                },
                since: "2026-12-01T00:00:00Z",
              },
            ],
            incoming: [],
            outgoing: [],
          }
        : {},
    );
  });
});
afterEach(() => {
  api.mockReset();
  useSession.setState({ status: "unknown", user: null });
});

it("says at the field why the group kept its name", async () => {
  await show(
    <GroupDialog
      group={group}
      open
      onClose={noop}
      onAdd={noop}
      onProfile={noop}
    />,
  );
  await page.getByLabelText("Gruppenname").fill("Kochabend");
  await page.getByRole("button", { name: "Speichern" }).click();
  await expect
    .element(page.getByText(`Name nicht gespeichert. ${FAULT}`))
    .toBeVisible();
});

it("says why the picked friends were not added", async () => {
  await show(<AddFriendsDialog group={group} open onClose={noop} />);
  await page.getByRole("option", { name: "Jonas" }).click();
  await page.getByRole("button", { name: /hinzufügen/ }).click();
  await expect.element(page.getByRole("alert")).toHaveTextContent(FAULT);
});
