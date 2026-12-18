import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

import type { Account } from "../types.ts";

vi.mock("../queries.ts", () => ({
  useOperatorAccounts: () => ({ refetch: vi.fn() }),
  useOperatorOverview: () => ({ data: undefined }),
  useOperatorRefresh: () => vi.fn(),
}));

import "../../components/ui/ui.css";
import "../operator.css";
import { AccountTable } from "./AccountsPage.tsx";

const account: Account = {
  id: "tom",
  name: "Tom",
  email: "tom@example.test",
  avatar_url: null,
  created_at: "2026-10-01T10:00:00Z",
  status: "unconfirmed",
  email_verified: false,
  disabled_at: null,
  disabled_reason: null,
  disabled_until: null,
  operator: false,
  two_factor: false,
  owned_servers: 2,
  member_servers: 5,
  live_sessions: 1,
  deletion_due_on: "2027-01-15",
  messages_sent: 0,
};

afterEach(() => cleanup());

describe("Konten table", () => {
  // GEL-183: the status column is narrow; the deletion date stays in it
  // instead of running over the row's menu.
  it("keeps the deletion date inside the status column", async () => {
    const screen = await render(
      <div style={{ width: "900px" }}>
        <AccountTable
          accounts={[account]}
          menu={() => []}
          onShowSent={vi.fn()}
        />
      </div>,
    );
    const due = [...screen.container.querySelectorAll("td *")].find(
      (element) => element.textContent === "Löschung fällig am 15.01.2027",
    );
    const cell = due?.closest("td");
    expect(cell?.getAttribute("data-label")).toBe("Status");
    expect(due!.getBoundingClientRect().right).toBeLessThanOrEqual(
      cell!.getBoundingClientRect().right,
    );
  });

  // GEL-191: the operators see what they sent the account.
  it("counts the official messages sent and opens them", async () => {
    const onShowSent = vi.fn();
    await render(
      <AccountTable
        accounts={[account, { ...account, id: "ada", messages_sent: 2 }]}
        menu={() => []}
        onShowSent={onShowSent}
      />,
    );
    const sent = page.getByRole("button", {
      name: "2 offizielle Nachrichten",
    });
    await expect.element(sent).toBeVisible();
    // Only the account that got some says so.
    expect(page.getByText(/offizielle Nachricht/).all()).toHaveLength(1);
    await userEvent.click(sent);
    expect(onShowSent).toHaveBeenCalledWith(
      expect.objectContaining({ id: "ada" }),
    );
  });
});
