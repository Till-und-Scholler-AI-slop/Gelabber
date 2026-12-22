// An invite to this instance in a message shows a card to join or open the
// server from the chat (GEL-310).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";

const remote = vi.hoisted(() => ({
  previewInvite: vi.fn(),
  joinInvite: vi.fn(),
  navigate: vi.fn(),
}));
vi.mock("../servers/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/api.ts")>()),
  previewInvite: remote.previewInvite,
  joinInvite: remote.joinInvite,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => remote.navigate,
}));

import { useSession } from "../auth/store.ts";
import type { Message } from "../messages/types.ts";
import { MessageRow } from "./MessageRow.tsx";

const CODE = "k7xm2pqrstuv";
const server = { id: "s1", name: "Spieleabend", member_count: 3 };

const message = (content: string): Message => ({
  id: "m1",
  channel_id: "c1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content,
  created_at: "2026-11-27T18:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
});

function renderRow(content = `Komm dazu: ${location.origin}/invite/${CODE}`) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <MessageRow
        message={message(content)}
        continued={false}
        mine={false}
        canSend
        canReact
        canDelete={false}
        onEdit={() => {}}
        onDelete={() => {}}
      />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  remote.previewInvite.mockReset();
  remote.joinInvite.mockReset();
  remote.navigate.mockReset();
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
});

describe("an invite in a message", () => {
  it("joins the server and opens it", async () => {
    remote.previewInvite.mockResolvedValue({
      code: CODE,
      server,
      expires_at: null,
      member: false,
    });
    remote.joinInvite.mockResolvedValue({ ...server, role: "member" });
    const screen = await renderRow();
    await expect.element(screen.getByText("Spieleabend")).toBeVisible();
    await expect.element(screen.getByText("3 Mitglieder")).toBeVisible();
    // The link stays in the text.
    await expect
      .element(screen.getByRole("link", { name: /\/invite\// }))
      .toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Beitreten" }));
    await expect
      .poll(() => remote.navigate.mock.calls)
      .toEqual([[{ to: "/s/$serverId", params: { serverId: "s1" } }]]);
    expect(remote.joinInvite).toHaveBeenCalledExactlyOnceWith(CODE);
    expect(remote.previewInvite.mock.calls[0]?.[0]).toBe(CODE);
  });

  it("leads to the request where new members need approval (GEL-153)", async () => {
    for (const [request, label] of [
      [null, "Beitritt anfragen"],
      ["pending", "Angefragt"],
      ["declined", "Nicht angenommen"],
    ] as const) {
      remote.navigate.mockReset();
      remote.previewInvite.mockResolvedValue({
        code: CODE,
        server,
        expires_at: null,
        member: false,
        approval: {
          request_prompt: null,
          message_required: false,
          request,
          retry_at: null,
        },
      });
      const screen = await renderRow();
      await userEvent.click(screen.getByRole("button", { name: label }));
      expect(remote.navigate.mock.calls).toEqual([
        [{ to: "/invite/$code", params: { code: CODE } }],
      ]);
      await screen.unmount();
    }
    expect(remote.joinInvite).not.toHaveBeenCalled();
  });

  it("opens the server for a member", async () => {
    remote.previewInvite.mockResolvedValue({
      code: CODE,
      server,
      expires_at: null,
      member: true,
    });
    const screen = await renderRow();
    await userEvent.click(screen.getByRole("button", { name: "Öffnen" }));
    expect(remote.navigate).toHaveBeenCalledExactlyOnceWith({
      to: "/s/$serverId",
      params: { serverId: "s1" },
    });
    expect(remote.joinInvite).not.toHaveBeenCalled();
  });

  it("says when the link is no good, and when the viewer may not enter", async () => {
    for (const [code, text] of [
      ["invite_invalid", "Einladung ungültig"],
      ["not_found", "Einladung ungültig"],
      ["server_blocked", "Einladung ungültig"],
      ["banned", "Kein Zutritt"],
    ] as const) {
      remote.previewInvite.mockRejectedValue(new ApiError(code, 410, code));
      const screen = await renderRow();
      await expect.element(screen.getByText(text)).toBeVisible();
      expect(screen.container.querySelector(".lr-invite-card button")).toBe(
        null,
      );
      await screen.unmount();
    }
  });

  it("tells a banned viewer why, and who can lift the ban (GEL-118)", async () => {
    remote.previewInvite.mockRejectedValue(
      new ApiError("banned", 403, "banned", {}, null, {
        error: "banned",
        reason: "Spam im Chat",
      }),
    );
    let screen = await renderRow();
    await expect.element(screen.getByText("Kein Zutritt")).toBeVisible();
    await expect.element(screen.getByText("Grund: Spam im Chat")).toBeVisible();
    await expect
      .element(
        screen.getByText(
          "Nur die Moderatoren dieses Servers können die Sperre aufheben.",
        ),
      )
      .toBeVisible();
    await screen.unmount();

    remote.previewInvite.mockRejectedValue(new ApiError("banned", 403, "x"));
    screen = await renderRow();
    await expect
      .element(
        screen.getByText(
          "Nur die Moderatoren dieses Servers können die Sperre aufheben.",
        ),
      )
      .toBeVisible();
    expect(screen.container.textContent).not.toContain("Grund:");
  });

  it("shows one card per invite, and none for another instance's", async () => {
    remote.previewInvite.mockResolvedValue({
      code: CODE,
      server,
      expires_at: null,
      member: true,
    });
    const own = `${location.origin}/invite/${CODE}`;
    const screen = await renderRow(
      `${own} ${own} https://other.example/invite/aaaaaaaaaaaa`,
    );
    await expect.element(screen.getByText("Spieleabend")).toBeVisible();
    expect(screen.container.querySelectorAll(".lr-invite-card").length).toBe(1);
    expect(remote.previewInvite).toHaveBeenCalledTimes(1);
  });
});
