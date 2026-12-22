// The quick switcher in the browser: an invite pasted into it (GEL-119),
// the way back to the last place and the prefixes (GEL-196).

import { beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const fixture = vi.hoisted(() => ({
  navigate: vi.fn(),
  dms: [] as DirectMessage[],
}));
vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => fixture.navigate,
}));
vi.mock("../auth/scope.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../auth/scope.ts")>()),
  useUserId: () => "u1",
}));
vi.mock("../servers/queries.ts", () => ({
  useServers: () => ({ data: [] }),
  useServerDetails: () => [],
}));
vi.mock("../dms/queries.ts", () => ({
  useDms: () => ({ data: fixture.dms }),
}));
vi.mock("../messages/useBadge.ts", () => ({ useBadges: () => new Map() }));
vi.mock("../messages/UnreadBadge.tsx", () => ({ UnreadBadge: () => null }));
vi.mock("../people/nicknames.ts", () => ({ useNicknames: () => new Map() }));
vi.mock("./confirmedActions.ts", () => ({
  useMarkEverythingRead: () => ({ unread: false, markRead: vi.fn() }),
}));

import "../index.css";
import type { DirectMessage } from "../dms/types.ts";
import { useRecentPlaces } from "../servers/recentPlaces.ts";
import { QuickSwitcher } from "./QuickSwitcher.tsx";

const CODE = "k7xm2pqrstuv";
const open = vi.spyOn(window, "open").mockReturnValue(null);
const onClose = vi.fn();
beforeEach(() => {
  open.mockClear();
  onClose.mockReset();
  fixture.navigate.mockReset();
  fixture.dms = [];
  useRecentPlaces.setState({ byUser: {} });
});

async function paste(text: string) {
  await render(<QuickSwitcher open onClose={onClose} current={undefined} />);
  await page.getByRole("combobox").fill(text);
}

it("opens the page of an invite of this instance on Enter", async () => {
  await paste(`${location.origin}/invite/${CODE}`);
  await expect
    .element(page.getByRole("option", { name: /^Einladung öffnen/ }))
    .toHaveAttribute("aria-selected", "true");
  expect(fixture.navigate).not.toHaveBeenCalled();
  await userEvent.keyboard("{Enter}");
  expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/invite/$code",
    params: { code: CODE },
  });
  expect(onClose).toHaveBeenCalledOnce();
});

it("opens an invite of another instance in a new tab once it is picked", async () => {
  await paste(`https://other.example/invite/${CODE}`);
  const option = page.getByRole("option", {
    name: /^other.example im Browser öffnen/,
  });
  await expect.element(option).toBeVisible();
  expect(open).not.toHaveBeenCalled();
  await option.click();
  expect(open).toHaveBeenCalledExactlyOnceWith(
    `https://other.example/invite/${CODE}`,
    "_blank",
    "noopener,noreferrer",
  );
  expect(fixture.navigate).not.toHaveBeenCalled();
});

const dm = (id: string, name: string): DirectMessage => ({
  id,
  kind: "dm",
  created_at: "2026-09-13T00:00:00Z",
  peer: { id: `u-${id}`, name, avatar_url: null },
});

it("returns to the place before on Enter, for this account", async () => {
  fixture.dms = [dm("d1", "Jonas"), dm("d2", "Mia"), dm("d3", "Tom")];
  const { visit } = useRecentPlaces.getState();
  for (const id of ["d2", "d3", "d1"]) visit("u1", id);
  visit("u2", "d2");
  await render(<QuickSwitcher open onClose={onClose} current="d1" />);
  await expect
    .element(page.getByRole("option", { name: /Tom/, selected: true }))
    .toBeVisible();
  await userEvent.keyboard("{Enter}");
  expect(fixture.navigate).toHaveBeenCalledExactlyOnceWith({
    to: "/d/$channelId",
    params: { channelId: "d3" },
  });
});

it("explains the prefixes under the field and follows them", async () => {
  fixture.dms = [dm("d1", "Jonas")];
  await paste("@");
  await expect
    .element(page.getByRole("combobox"))
    .toHaveAccessibleDescription(
      "Beginne mit # für Textkanäle, ! für Sprachkanäle, * für Server oder @ für Direktnachrichten.",
    );
  await expect
    .element(page.getByRole("option", { name: /Jonas/ }))
    .toBeVisible();
  await page.getByRole("combobox").fill("#");
  await expect
    .element(page.getByText("Nichts gefunden für „#“."))
    .toBeVisible();
});
