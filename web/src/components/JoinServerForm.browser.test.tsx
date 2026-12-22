// "Server beitreten" (GEL-119): the example, the way to Entdecken and to an
// invite of another instance.

import type { AnchorHTMLAttributes } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { DirectoryStatus } from "../discover/types.ts";

const fixture = vi.hoisted(() => ({
  navigate: vi.fn(),
  directory: undefined as DirectoryStatus | undefined,
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({
    to,
    onClick,
    ...rest
  }: AnchorHTMLAttributes<HTMLAnchorElement> & { to: string }) => (
    <a
      href={to}
      onClick={(event) => {
        event.preventDefault();
        onClick?.(event);
      }}
      {...rest}
    />
  ),
  useNavigate: () => fixture.navigate,
}));
vi.mock("../discover/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../discover/queries.ts")>()),
  useDirectoryStatus: () => ({ data: fixture.directory }),
}));

import "../index.css";
import { JoinServerForm } from "./ServerDialogs.tsx";

const CODE = "k7xm2pqrstuv";
const open = vi.spyOn(window, "open").mockReturnValue(null);
const onLeave = vi.fn();
beforeEach(() => {
  open.mockClear();
  onLeave.mockReset();
  fixture.navigate.mockReset();
  fixture.directory = undefined;
});

const field = page.getByLabelText("Einladungslink oder Code");
const discover = page.getByRole("link", {
  name: "Keine Einladung? Server entdecken",
});

describe.each([{ inline: false }, { inline: true }])(
  "the join form, inline $inline",
  ({ inline }) => {
    const show = () =>
      render(<JoinServerForm inline={inline} onLeave={onLeave} />);

    it("shows an example with this instance's address", async () => {
      await show();
      await expect
        .element(field)
        .toHaveAccessibleDescription(
          `Zum Beispiel: ${location.origin}/invite/abcd2345efgh oder abcd2345efgh`,
        );
    });

    it("links to Entdecken only once the directory is known to be on", async () => {
      const screen = await show();
      await expect.element(field).toBeVisible();
      await expect.element(discover).not.toBeInTheDocument();
      fixture.directory = { enabled: false, languages: [], topics: [] };
      await screen.rerender(
        <JoinServerForm inline={inline} onLeave={onLeave} />,
      );
      await expect.element(discover).not.toBeInTheDocument();
      fixture.directory = { enabled: true, languages: [], topics: [] };
      await screen.rerender(
        <JoinServerForm inline={inline} onLeave={onLeave} />,
      );
      await expect.element(discover).toHaveAttribute("href", "/discover");
      await discover.click();
      expect(onLeave).toHaveBeenCalledOnce();
    });

    it("opens an invite of another instance in a new tab, on a click", async () => {
      await show();
      await field.fill(`https://other.example/invite/${CODE}?from=chat`);
      await userEvent.keyboard("{Enter}");
      const button = page.getByRole("button", {
        name: "other.example im Browser öffnen",
      });
      await expect.element(button).toBeVisible();
      await expect
        .element(field)
        .toHaveAccessibleDescription(
          "Dieser Link gehört zu einem anderen Gelabber-Server.",
        );
      expect(open).not.toHaveBeenCalled();
      await button.click();
      expect(open).toHaveBeenCalledExactlyOnceWith(
        `https://other.example/invite/${CODE}`,
        "_blank",
        "noopener,noreferrer",
      );
      expect(fixture.navigate).not.toHaveBeenCalled();
      // Another input takes the button away with the error.
      await field.fill("https://other.example/");
      await expect.element(button).not.toBeInTheDocument();
      await userEvent.keyboard("{Enter}");
      await expect.element(field).toHaveAttribute("aria-invalid", "true");
      await expect.element(button).not.toBeInTheDocument();
    });
  },
);
