// The card of an incoming call (GEL-322): its name, its answers and what it
// does with the focus.
import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useRings, type Ring } from "../voice/ring.ts";
import { forwardTypingToComposer, registerComposer } from "./composerFocus.ts";
import { RingNotices } from "./RingNotices.tsx";

const ring: Ring = {
  id: "r1",
  at: "2026-12-20T10:00:00Z",
  from: { id: "ada", name: "Ada", avatar_url: null },
  serverId: "g1",
  serverName: "Wandern",
  channelId: "g1",
  channelName: "Wandern",
};
const card = () => page.getByRole("alertdialog", { name: "Ada ruft an" });

afterEach(() => useRings.setState({ rings: [], answer: () => {} }));

describe("an incoming call", () => {
  it("says who calls and where, and takes either answer", async () => {
    const answer = vi.fn();
    useRings.setState({ rings: [ring], answer });
    await render(<RingNotices />);
    await expect.element(card().getByText("Wandern")).toBeInTheDocument();
    // Nothing had the focus: the answers are one Tab away.
    await expect.element(card()).toHaveFocus();
    await userEvent.keyboard("{Tab}");
    const accept = card().getByRole("button", { name: "Annehmen" });
    await expect.element(accept).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await card().getByRole("button", { name: "Ablehnen" }).click();
    expect(answer.mock.calls).toEqual([
      [ring, true],
      [ring, false],
    ]);
  });

  it("leaves the keyboard to who is typing", async () => {
    await render(
      <>
        <textarea aria-label="Nachricht" />
        <RingNotices />
      </>,
    );
    const field = page.getByLabelText("Nachricht");
    await field.click();
    useRings.setState({ rings: [ring] });
    await expect.element(card()).toBeInTheDocument();
    await userEvent.keyboard("a b");
    await expect.element(field).toHaveValue("a b");
  });

  it("lets the next letter reach the composer while it has the focus", async () => {
    useRings.setState({ rings: [ring] });
    await render(
      <>
        <textarea aria-label="Nachricht" />
        <RingNotices />
      </>,
    );
    await expect.element(card()).toHaveFocus();
    const field = page.getByLabelText("Nachricht");
    const undo = [
      registerComposer(field.element() as HTMLTextAreaElement, () => {}),
      forwardTypingToComposer(),
    ];
    try {
      await userEvent.keyboard("h");
      await expect.element(field).toHaveValue("h");
    } finally {
      undo.forEach((run) => run());
    }
  });
});
