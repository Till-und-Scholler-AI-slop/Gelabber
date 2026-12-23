// People in messages (GEL-313): the author and an @mention open the
// profile, a press that selects text does not, the person menu opens from
// the keys, the profile ends a friendship after asking, and the viewer's
// nickname shows in place of the name but never goes into a message.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const server = vi.hoisted(() => ({
  api: vi.fn<
    (path: string, options?: { method?: string }) => Promise<unknown>
  >(),
}));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: server.api,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useNavigate: () => () => Promise.resolve(),
}));
vi.mock("../ws/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ws/client.ts")>()),
  getGateway: () => ({ onAccount: () => () => {} }),
}));
vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: { enabled: false } }),
}));
// The real check measures this machine's emoji font.
vi.mock("../components/emojiSupport.ts", () => ({
  useMissingEmoji: () => new Set(),
}));

import { useSession } from "../auth/store.ts";
import { Composer } from "../components/Composer.tsx";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { MentionContext } from "../components/mentionContext.ts";
import { OpenProfile } from "../components/messagePaneContext.ts";
import { MessageRow } from "../components/MessageRow.tsx";
import { UserProfileDialog } from "../components/UserProfileDialog.tsx";
import type { Message } from "../messages/types.ts";
import type { MentionMember } from "../messages/mentions.ts";
import type { Member } from "../servers/types.ts";
import { InServer } from "./InServer.tsx";
import { useNicknamesBridge } from "./nicknames.ts";
import { PanePersonPlace, type PanePlace } from "./panePlace.ts";
import "../components/chat.css";

const BEA = "00000000-0000-4000-8000-000000000002";
const CLEO = "00000000-0000-4000-8000-000000000003";
const bea = { id: BEA, name: "Bea", username: "bea", avatar_url: null };

const message: Message = {
  id: "m1",
  channel_id: "c1",
  author: { id: BEA, name: "Bea", avatar_url: null },
  content: `Fragt <@${CLEO}>, sie weiß es.`,
  created_at: "2026-12-20T18:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [CLEO],
  mention_everyone: false,
};

beforeEach(() => {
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
  server.api.mockReset();
  server.api.mockImplementation(async (path, options) => {
    if (options?.method) return undefined;
    switch (path) {
      case "/me/nicknames":
        return [{ user_id: BEA, nickname: "Bienchen" }];
      case "/friends":
        return {
          friends: [{ user: bea, since: "2026-01-01T00:00:00Z" }],
          incoming: [],
          outgoing: [],
        };
      case "/users/me/blocks":
        return [];
      default:
        // Profiles, upload limits: not needed here.
        return new Promise(() => {});
    }
  });
});

function Nicknames() {
  useNicknamesBridge();
  return null;
}

function Pane({
  place = { surface: "server-channel", server: null, mentionIn: null },
  openProfile = () => {},
  mentionable = [{ id: BEA, name: "Bea" }],
  children,
}: {
  place?: PanePlace;
  openProfile?: (id: string) => void;
  mentionable?: MentionMember[];
  children: ReactNode;
}) {
  return (
    <QueryClientProvider client={new QueryClient()}>
      <Nicknames />
      <ConfirmHost />
      <MentionContext.Provider
        value={{
          members: [
            { id: BEA, name: "Bea" },
            { id: CLEO, name: "Cleo" },
          ],
          mentionable,
          roles: [],
          channels: [],
          me: "u1",
          keywords: false,
        }}
      >
        <OpenProfile.Provider value={openProfile}>
          <PanePersonPlace.Provider value={place}>
            {children}
          </PanePersonPlace.Provider>
        </OpenProfile.Provider>
      </MentionContext.Provider>
    </QueryClientProvider>
  );
}

const row = (
  <MessageRow
    message={message}
    continued={false}
    mine={false}
    canSend
    canReact
    canDelete={false}
    onEdit={() => {}}
    onDelete={() => {}}
  />
);

describe("a person in a message", () => {
  it("opens nothing for a webhook, which is labelled as one (GEL-337)", async () => {
    const build = { ...bea, name: "Build", bot: true, webhook: true };
    const screen = await render(
      <Pane openProfile={vi.fn()}>
        <MessageRow {...row.props} message={{ ...message, author: build }} />
      </Pane>,
    );
    await expect.element(screen.getByText("Webhook")).toBeVisible();
    expect(screen.getByText("Bot", { exact: true }).query()).toBeNull();
    expect(screen.getByRole("button", { name: "Build" }).query()).toBeNull();
  });

  it("opens the profile from the author and from an @mention", async () => {
    const openProfile = vi.fn();
    const screen = await render(<Pane openProfile={openProfile}>{row}</Pane>);
    // The viewer's nickname stands for the author.
    const author = screen.getByRole("button", { name: "Bienchen" });
    await expect.element(author).toBeVisible();
    await userEvent.click(author);
    expect(openProfile).toHaveBeenLastCalledWith(BEA, {
      name: "Bea",
      avatar_url: null,
    });
    await userEvent.click(screen.getByRole("button", { name: "@Cleo" }));
    expect(openProfile).toHaveBeenLastCalledWith(CLEO, {
      name: "Cleo",
      avatar_url: null,
    });
    // Enter on the name, as the list's keys reach it.
    author.element().focus();
    await userEvent.keyboard("{Enter}");
    expect(openProfile).toHaveBeenCalledTimes(3);
  });

  it("opens nothing for a press that ends a selection", async () => {
    const openProfile = vi.fn();
    const screen = await render(<Pane openProfile={openProfile}>{row}</Pane>);
    const button = screen.getByRole("button", { name: "@Cleo" });
    await expect.element(button).toBeVisible();
    const mention = button.element();
    const range = document.createRange();
    range.selectNodeContents(mention);
    const selection = getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
    // The click a drag over the mention ends with.
    mention.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(openProfile).not.toHaveBeenCalled();
    expect(selection.toString()).toBe("@Cleo");
  });

  it("opens the person menu by Umschalt+F10, not the message's", async () => {
    const screen = await render(<Pane>{row}</Pane>);
    const author = screen.getByRole("button", { name: "Bienchen" });
    await expect.element(author).toBeVisible();
    author.element().focus();
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    const menu = page.getByRole("menu", { name: "Bienchen" });
    await expect.element(menu).toBeVisible();
    await expect
      .element(menu.getByRole("menuitem", { name: "Freund entfernen" }))
      .toBeVisible();
    expect(
      page.getByRole("menu", { name: "Nachricht von Bienchen" }).elements(),
    ).toEqual([]);
  });

  it("shows the nickname as the author, and mentions by the account's name", async () => {
    const screen = await render(
      <Pane
        place={{ surface: "server-channel", server: null, mentionIn: "c1" }}
      >
        {row}
        <Composer
          handle={null}
          channelId="c1"
          channelName="allgemein"
          canSend
          canSendFiles
          mention="#"
          author={{ id: "u1", name: "Ada", avatar_url: null }}
          attempts={[]}
          onSent={() => {}}
          onShowAttempt={() => {}}
        />
      </Pane>,
    );
    const author = screen.getByRole("button", { name: "Bienchen" });
    await userEvent.click(author, { button: "right" });
    await userEvent.click(page.getByRole("menuitem", { name: "Erwähnen" }));
    await expect.element(screen.getByRole("combobox")).toHaveValue("@Bea ");
  });
});

describe("a person in a server (GEL-91)", () => {
  const nicknames = (...pairs: [string, string][]) =>
    pairs.map(([user_id, nickname]) => ({ user_id, nickname })) as Member[];
  // A channel of its own: a draft another test left stays with its channel.
  const composer = (
    <Composer
      handle={null}
      channelId="c2"
      channelName="allgemein"
      canSend
      canSendFiles
      mention="#"
      author={{ id: "u1", name: "Ada", avatar_url: null }}
      attempts={[]}
      onSent={() => {}}
      onShowAttempt={() => {}}
    />
  );

  it("shows people by their nickname there, the viewer's own for them first", async () => {
    const screen = await render(
      <Pane>
        <InServer
          server={{
            members: nicknames([BEA, "Beatrix"], [CLEO, "Patty"]),
          }}
        >
          {row}
        </InServer>
      </Pane>,
    );
    await expect
      .element(screen.getByRole("button", { name: "Bienchen" }))
      .toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "@Patty" }))
      .toBeVisible();
  });

  it("shows the author by their picture for the server there, by the account's elsewhere (GEL-94)", async () => {
    const id = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
    const picture = `/api/server-avatars/${id}/${BEA}/${id}`;
    const [member] = nicknames([BEA, "Beatrix"]);
    const screen = await render(
      <Pane>
        <InServer
          server={{ members: [{ ...member!, server_avatar_url: picture }] }}
        >
          {row}
        </InServer>
      </Pane>,
    );
    const shown = () =>
      screen.container.querySelector(".gel-avatar img")?.getAttribute("src");
    // Its first load fails here and leaves the initials: read it at once.
    expect(shown()).toBe(picture);
    await screen.rerender(<Pane>{row}</Pane>);
    expect(shown()).toBeUndefined();
  });

  it("finds someone by their nickname there and by their username, and mentions the account", async () => {
    const screen = await render(
      <Pane
        place={{ surface: "server-channel", server: null, mentionIn: "c2" }}
        mentionable={[{ id: CLEO, name: "Cleo", username: "cleo.k" }]}
      >
        <InServer server={{ members: nicknames([CLEO, "Patty"]) }}>
          {composer}
        </InServer>
      </Pane>,
    );
    const field = screen.getByRole("combobox");
    await userEvent.click(field);
    await userEvent.keyboard("@pat");
    // The suggestion shows the nickname beside the account's name.
    await expect
      .element(page.getByText("Patty", { exact: true }))
      .toBeInTheDocument();
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue("@Cleo ");
    await userEvent.keyboard("@cleo.k");
    await expect
      .element(page.getByText("Patty", { exact: true }))
      .toBeInTheDocument();
    await userEvent.keyboard("{Enter}");
    await expect.element(field).toHaveValue("@Cleo @Cleo ");
  });
});

describe("the profile's friend button", () => {
  it("ends the friendship only after asking", async () => {
    const screen = await render(
      <Pane>
        <UserProfileDialog
          userId={BEA}
          known={{ name: "Bea", avatar_url: null }}
          open
          onClose={() => {}}
        />
      </Pane>,
    );
    const dialog = screen.getByRole("dialog", { name: "Profil von Bienchen" });
    // The nickname as the title, the account's name beneath it.
    await expect
      .element(dialog.getByRole("heading", { name: "Bienchen" }))
      .toBeVisible();
    await expect
      .element(dialog.getByText("Bea", { exact: true }))
      .toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Befreundet" }));
    await userEvent.click(
      page.getByRole("menuitem", { name: "Freund entfernen" }),
    );
    const question = page.getByRole("alertdialog", {
      name: "Bienchen aus deinen Freunden entfernen?",
    });
    await expect.element(question).toBeVisible();
    const removals = () =>
      server.api.mock.calls.filter(([path]) => path === `/friends/${BEA}`);
    expect(removals()).toEqual([]);
    await userEvent.click(question.getByRole("button", { name: "Entfernen" }));
    await expect
      .poll(removals)
      .toEqual([[`/friends/${BEA}`, { method: "DELETE" }]]);
  });
});
