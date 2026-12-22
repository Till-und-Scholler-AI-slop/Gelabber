// An invite pasted into the quick switcher (GEL-119).

import { beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const fixture = vi.hoisted(() => ({ navigate: vi.fn() }));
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
vi.mock("../dms/queries.ts", () => ({ useDms: () => ({ data: [] }) }));
vi.mock("../messages/useBadge.ts", () => ({ useBadges: () => new Map() }));
vi.mock("../messages/UnreadBadge.tsx", () => ({ UnreadBadge: () => null }));
vi.mock("../people/nicknames.ts", () => ({ useNicknames: () => new Map() }));
vi.mock("./confirmedActions.ts", () => ({
  useMarkEverythingRead: () => ({ unread: false, markRead: vi.fn() }),
}));

import "../index.css";
import { QuickSwitcher } from "./QuickSwitcher.tsx";

const CODE = "k7xm2pqrstuv";
const open = vi.spyOn(window, "open").mockReturnValue(null);
const onClose = vi.fn();
beforeEach(() => {
  open.mockClear();
  onClose.mockReset();
  fixture.navigate.mockReset();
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
