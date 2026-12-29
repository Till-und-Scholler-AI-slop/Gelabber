import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const clipboard = vi.hoisted(() => ({
  copyText: vi.fn<(text: string) => Promise<boolean>>(async () => true),
}));
vi.mock("../servers/clipboard.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/clipboard.ts")>()),
  ...clipboard,
}));
const sent = vi.hoisted(() => ({ api: vi.fn() }));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: sent.api,
}));
// Every emoji counts as drawable: the real check depends on the machine's fonts.
vi.mock("./emojiSupport.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./emojiSupport.ts")>()),
  useMissingEmoji: () => new Set<string>(),
}));
// The picture of a preview loads from `data:` here, which the wire check
// keeps out (only `/api/previews/…`, proxied to no API in these tests);
// that check has its own tests (messages/previews.test.ts).
vi.mock("../messages/types.ts", async (original) => ({
  ...(await original<typeof import("../messages/types.ts")>()),
  asPreviewList: (value: unknown) => (Array.isArray(value) ? value : []),
}));

import { useSession } from "../auth/store.ts";
import { useForwardTarget } from "./forwardTarget.ts";
import { useReportTarget } from "../reports/reportTarget.ts";
import {
  bindEmojiUsageAccount,
  recordEmojiUse,
  resetEmojiUsageForTests,
  useEmojiUsage,
} from "../messages/emojiUsage.ts";
import { resetQuickReactionsForTests } from "../messages/quickReactions.ts";
import {
  resetDisplaySettingsForTests,
  useDisplaySettings,
} from "../messages/displaySettings.ts";
import { bindDraftAccount, loadDraft } from "../messages/drafts.ts";
import { mentionMembers } from "../messages/mentions.ts";
import { replyTo, type Message } from "../messages/types.ts";
import {
  resetPendingMessages,
  saveAttempt,
  usePendingMessages,
  type SendAttempt,
} from "../messages/pending.ts";
import { resetEditDrafts } from "./editDrafts.ts";
import { MentionContext } from "./mentionContext.ts";
import {
  AttemptActionsContext,
  AuthorFrames,
  AuthorStyles,
  BanAuthor,
  ConversationPath,
  FlagsToModerators,
  OpenProfile,
} from "./messagePaneContext.ts";
import { InServer } from "../people/InServer.tsx";
import { PanePersonPlace } from "../people/panePlace.ts";
import { ServerPeople } from "../people/shownPerson.ts";
import { PLAIN_NAME, type NameStyle } from "../people/nameStyle.ts";
import { closeListingCard, useListingCardTarget } from "../people/requests.ts";
import {
  applyMemberJoined,
  applyMemberProfile,
  applyMemberRemoved,
  applyServerLook,
  serverKeys,
} from "../servers/queries.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { MessageRow } from "./MessageRow.tsx";
import { avatarFrames } from "./profileStyle.ts";
import { typed } from "./shortcutSheet.testing.ts";
import { OpenViewer } from "./openViewer.ts";
import { releaseUnreadHold } from "../messages/unreadHold.ts";

const message: Message = {
  id: "m1",
  channel_id: "c1",
  author: { id: "u1", name: "Ada", avatar_url: null },
  content: "Treffen wir uns um acht?",
  created_at: "2026-11-27T18:00:00Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
};

const withPictures: Message = {
  ...message,
  content: "",
  attachments: ["eins", "zwei"].map((id) => ({
    id,
    filename: `${id}.png`,
    content_type: "image/png",
    size: 1000,
    width: 400,
    height: 300,
    // Loads here, so the picture is drawn.
    preview_url:
      "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==",
  })),
};

beforeEach(() => {
  clipboard.copyText.mockClear();
  // Both outlive the row, as they do when it scrolls out of view.
  bindDraftAccount(null);
  resetEditDrafts();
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

type RowProps = {
  mine?: boolean;
  canSend?: boolean;
  canReact?: boolean;
  canDelete?: boolean;
  canModerate?: boolean;
  readOnly?: boolean;
};

function rowElement(
  shown: Message,
  onDelete: (skipConfirm: boolean) => void,
  {
    mine = true,
    canSend = true,
    canReact = true,
    canDelete = true,
    canModerate = false,
    readOnly = false,
  }: RowProps = {},
  onEdit: () => void = () => {},
) {
  return (
    <QueryClientProvider client={new QueryClient()}>
      <MessageRow
        message={shown}
        continued={false}
        mine={mine}
        canSend={canSend}
        canReact={canReact}
        canDelete={canDelete}
        canModerate={canModerate}
        readOnly={readOnly}
        onEdit={onEdit}
        onDelete={onDelete}
      />
    </QueryClientProvider>
  );
}

async function renderRow(shown: Message = message, props: RowProps = {}) {
  const onDelete = vi.fn();
  const onEdit = vi.fn();
  const screen = await render(rowElement(shown, onDelete, props, onEdit));
  const more = screen.getByRole("button", { name: "Weitere Aktionen" });
  const menu = page.getByRole("menu", { name: "Nachricht von Ada" });
  return { screen, more, menu, onDelete, onEdit };
}

// GEL-138: the server says who joined, in the place of a message by them.
describe("the line that someone joined", () => {
  const line: Message = {
    ...message,
    author: { id: "u2", name: "Bob", avatar_url: null },
    content: "Bob",
    system: { kind: "member_joined", params: {} },
  };

  it("names them as the reader sees them and opens their profile", async () => {
    const openProfile = vi.fn();
    const looks = new Map([
      ["u2", { nickname: "Bobby", server_avatar_url: null }],
    ]);
    const screen = await render(
      <OpenProfile.Provider value={openProfile}>
        <PanePersonPlace.Provider
          value={{ surface: "server-channel", server: null, mentionIn: null }}
        >
          <ServerPeople.Provider value={looks}>
            {rowElement(line, () => {}, { mine: false })}
          </ServerPeople.Provider>
        </PanePersonPlace.Provider>
      </OpenProfile.Provider>,
    );
    const row = screen.getByRole("article", {
      name: /^Bobby ist dem Server beigetreten\./,
    });
    await expect.element(row).toBeVisible();
    expect(row.element().querySelector(".gel-avatar")).not.toBeNull();
    await userEvent.click(row.getByRole("button", { name: "Bobby" }));
    expect(openProfile).toHaveBeenCalledExactlyOnceWith("u2", {
      name: "Bob",
      avatar_url: null,
    });
  });

  it("takes reactions and answers, but no edit", async () => {
    const { more } = await renderRow({ ...line, author: message.author });
    await userEvent.click(more);
    const entry = (name: string) => page.getByRole("menuitem", { name });
    await expect.element(entry("Mit 👍 reagieren")).toBeVisible();
    await expect.element(entry("Antworten")).toBeVisible();
    expect(entry("Bearbeiten").query()).toBeNull();
  });

  it("is quoted as what it says in an answer", async () => {
    const answer = await renderRow({
      ...message,
      reply: replyTo(line),
    });
    await expect
      .element(answer.screen.getByRole("button", { name: /^Antwort auf Bob/ }))
      .toHaveTextContent("Bobist dem Server beigetreten");
  });
});

describe("message menu", () => {
  it("opens at „Weitere Aktionen“ with focus inside, moves by arrow keys, and Esc hands focus back", async () => {
    const { more, menu } = await renderRow();
    await userEvent.click(more);
    await expect.element(menu).toBeVisible();
    await expect.element(more).toHaveAttribute("aria-expanded", "true");
    const entry = (name: string) =>
      menu.getByRole("menuitem", { name }).element();
    expect(document.activeElement).toBe(entry("Mit 👍 reagieren"));

    await userEvent.keyboard(typed("entryEnds", 1));
    expect(document.activeElement).toBe(entry("Löschen"));
    // Round from the last entry to the first.
    await userEvent.keyboard(typed("entry", 1));
    expect(document.activeElement).toBe(entry("Mit 👍 reagieren"));
    await userEvent.keyboard(typed("entry", 0).repeat(2));
    expect(document.activeElement).toBe(entry("Text kopieren"));

    await userEvent.keyboard("{Escape}");
    await expect.element(menu).not.toBeInTheDocument();
    expect(document.activeElement).toBe(more.element());
  });

  it("opens by a right click on the message", async () => {
    const { screen, menu } = await renderRow();
    await userEvent.click(screen.getByText("Treffen wir uns um acht?"), {
      button: "right",
    });
    await expect.element(menu).toBeVisible();
  });

  it("answers the message from „Antworten“ and closes", async () => {
    const { more, menu } = await renderRow();
    await userEvent.click(more);
    await userEvent.click(menu.getByRole("menuitem", { name: "Antworten" }));
    await expect.element(menu).not.toBeInTheDocument();
    expect(loadDraft("u1", "c1").reply).toMatchObject({
      original: { id: "m1" },
      notify: true,
    });
  });

  it("answers without notifying from „Antworten“ with Shift held (GEL-228)", async () => {
    const { more, menu } = await renderRow();
    await userEvent.click(more);
    await userEvent.keyboard("{Shift>}");
    await userEvent.click(menu.getByRole("menuitem", { name: "Antworten" }));
    await userEvent.keyboard("{/Shift}");
    expect(loadDraft("u1", "c1").reply).toMatchObject({
      original: { id: "m1" },
      notify: false,
    });
  });

  it("edits the message in place from „Bearbeiten“", async () => {
    const { screen, more, menu } = await renderRow();
    await userEvent.click(more);
    await userEvent.click(menu.getByRole("menuitem", { name: "Bearbeiten" }));
    const editor = screen.getByRole("combobox");
    await expect.element(editor).toHaveValue("Treffen wir uns um acht?");
    expect(document.activeElement).toBe(editor.element());
  });

  it("opens the editor with the caret at the end, so typing adds to the text", async () => {
    const { screen } = await renderRow();
    await userEvent.click(
      screen.getByRole("button", { name: "Nachricht bearbeiten" }),
    );
    const editor = screen.getByRole("combobox");
    await expect.element(editor).toHaveFocus();
    const field = editor.element() as HTMLTextAreaElement;
    expect([field.selectionStart, field.selectionEnd]).toEqual([24, 24]);
    await userEvent.keyboard(" Ja");
    await expect.element(editor).toHaveValue("Treffen wir uns um acht? Ja");
  });

  it("Esc in the editor hands focus back to „Nachricht bearbeiten“", async () => {
    const { screen } = await renderRow();
    const edit = screen.getByRole("button", { name: "Nachricht bearbeiten" });
    edit.element().focus();
    await userEvent.keyboard("{Enter}");
    const editor = screen.getByRole("combobox");
    await expect.element(editor).toHaveValue("Treffen wir uns um acht?");
    expect(document.activeElement).toBe(editor.element());

    await userEvent.keyboard(typed("cancelWriting"));
    await expect.element(editor).not.toBeInTheDocument();
    // The button is drawn again after the editor closes, a new element.
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "Nachricht bearbeiten" }).element(),
    );
  });

  it("Esc after an edit from the menu goes back to the row, not the button", async () => {
    const { screen, more, menu } = await renderRow();
    await userEvent.click(more);
    await userEvent.click(menu.getByRole("menuitem", { name: "Bearbeiten" }));
    const editor = screen.getByRole("combobox");
    await expect.element(editor).toHaveValue("Treffen wir uns um acht?");

    await userEvent.keyboard("{Escape}");
    await expect.element(editor).not.toBeInTheDocument();
    // The menu is gone; the row is where the reader was.
    expect(document.activeElement).not.toBe(
      screen.getByRole("button", { name: "Nachricht bearbeiten" }).element(),
    );
    expect(document.activeElement?.classList).toContain("lr-message-row");
  });

  it("copies the message's text from „Text kopieren“", async () => {
    const { more, menu } = await renderRow();
    await userEvent.click(more);
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Text kopieren" }),
    );
    expect(clipboard.copyText).toHaveBeenCalledExactlyOnceWith(
      "Treffen wir uns um acht?",
    );
    expect(loadDraft("u1", "c1").reply).toBeUndefined();
  });

  it("copies a link to the message from „Link kopieren“, also where nothing else is offered", async () => {
    // Someone else's message without text, for a reader who cannot write.
    const screen = await render(
      <ConversationPath.Provider value="/s/s1/c/c1">
        {rowElement(
          {
            ...message,
            author: { id: "u2", name: "Bea", avatar_url: null },
            content: "",
            attachments: [
              {
                id: "a1",
                filename: "plan.pdf",
                content_type: "application/pdf",
                size: 1000,
              },
            ],
          },
          () => {},
          { mine: false, canSend: false, canReact: false, canDelete: false },
        )}
      </ConversationPath.Provider>,
    );
    await userEvent.click(
      screen.getByRole("button", { name: "Weitere Aktionen" }),
    );
    const menu = page.getByRole("menu", { name: "Nachricht von Bea" });
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Link kopieren" }),
    );
    expect(clipboard.copyText).toHaveBeenCalledExactlyOnceWith(
      `${location.origin}/s/s1/c/c1?m=m1`,
    );
  });

  it("offers a right-clicked picture's own entries beside the message's (GEL-132)", async () => {
    const write = vi.spyOn(navigator.clipboard, "write").mockResolvedValue();
    const screen = await render(
      <ConversationPath.Provider value="/s/s1/c/c1">
        {rowElement(withPictures, () => {})}
      </ConversationPath.Provider>,
    );
    const menu = page.getByRole("menu", { name: "Nachricht von Ada" });
    const entry = (name: string) =>
      menu.getByRole("menuitem", { name, exact: true });
    const rightClick = () => {
      const event = new MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
      });
      screen
        .getByRole("link", { name: "zwei.png vergrößern" })
        .element()
        .dispatchEvent(event);
      // The browser's own menu stays away.
      expect(event.defaultPrevented).toBe(true);
    };

    rightClick();
    await expect.element(entry("Bild speichern")).toBeVisible();
    await expect.element(entry("Original öffnen")).toBeVisible();
    await userEvent.click(entry("Link kopieren"));
    expect(clipboard.copyText).toHaveBeenLastCalledWith(
      `${location.origin}/api/attachments/zwei`,
    );
    rightClick();
    await userEvent.click(entry("Nachrichtenlink kopieren"));
    expect(clipboard.copyText).toHaveBeenLastCalledWith(
      `${location.origin}/s/s1/c/c1?m=m1`,
    );
    rightClick();
    await userEvent.click(entry("Bild kopieren"));
    expect(write).toHaveBeenCalledOnce();
    write.mockRestore();

    // From "Weitere Aktionen" the menu is about the message alone.
    await userEvent.click(
      screen.getByRole("button", { name: "Weitere Aktionen" }),
    );
    await expect.element(entry("Link kopieren")).toBeVisible();
    await expect.element(entry("Bild kopieren")).not.toBeInTheDocument();
  });

  it("opens a picture with the message it belongs to", async () => {
    const openViewer = vi.fn();
    const screen = await render(
      <OpenViewer.Provider value={openViewer}>
        {rowElement(withPictures, () => {})}
      </OpenViewer.Provider>,
    );
    const link = screen.getByRole("link", { name: "zwei.png vergrößern" });
    (link.element() as HTMLElement).click();
    expect(openViewer).toHaveBeenCalledExactlyOnceWith({
      image: expect.objectContaining({ id: "zwei" }),
      gallery: [
        expect.objectContaining({ id: "eins" }),
        expect.objectContaining({ id: "zwei" }),
      ],
      from: withPictures,
    });
  });

  it("offers no link and no „Als ungelesen markieren“ outside a conversation's pane", async () => {
    const { more, menu } = await renderRow();
    await userEvent.click(more);
    await expect.element(menu).toBeVisible();
    await expect
      .element(menu.getByRole("menuitem", { name: "Link kopieren" }))
      .not.toBeInTheDocument();
    await expect
      .element(menu.getByRole("menuitem", { name: "Als ungelesen markieren" }))
      .not.toBeInTheDocument();
  });

  it("marks the conversation unread from the message, also by Alt+Enter on it (GEL-225)", async () => {
    sent.api.mockReset();
    sent.api.mockImplementation(() => new Promise(() => {}));
    const unread = [
      "/channels/c1/unread",
      { method: "PUT", body: { message_id: "m1" } },
    ];
    const screen = await render(
      <ConversationPath.Provider value="/s/s1/c/c1">
        {rowElement(message, () => {})}
      </ConversationPath.Provider>,
    );
    await userEvent.click(
      screen.getByRole("button", { name: "Weitere Aktionen" }),
    );
    await userEvent.click(
      page
        .getByRole("menu", { name: "Nachricht von Ada" })
        .getByRole("menuitem", { name: "Als ungelesen markieren" }),
    );
    expect(sent.api.mock.calls).toEqual([unread]);

    (screen.getByRole("article").element() as HTMLElement).focus();
    await userEvent.keyboard("{Alt>}{Enter}{/Alt}");
    expect(sent.api.mock.calls).toEqual([unread, unread]);
    releaseUnreadHold("c1");
  });

  it("reports someone else's message from „Nachricht melden“", async () => {
    useReportTarget.setState({ target: null });
    const bea = {
      ...message,
      author: { id: "u2", name: "Bea", avatar_url: null },
    };
    const screen = await render(
      rowElement(bea, () => {}, { mine: false, canDelete: false }),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "Weitere Aktionen" }),
    );
    await userEvent.click(
      page
        .getByRole("menu", { name: "Nachricht von Bea" })
        .getByRole("menuitem", { name: "Nachricht melden" }),
    );
    expect(useReportTarget.getState().target).toEqual({
      kind: "message",
      id: "m1",
      author: { id: "u2", name: "Bea" },
    });
  });

  it("flags someone else's message in a server channel to its moderators (GEL-136)", async () => {
    useReportTarget.setState({ target: null });
    const bea = {
      ...message,
      author: { id: "u2", name: "Bea", avatar_url: null },
    };
    const menuOf = async (inServer: boolean) => {
      const row = rowElement(bea, () => {}, { mine: false, canDelete: false });
      const screen = await render(
        <FlagsToModerators.Provider value={inServer}>
          {row}
        </FlagsToModerators.Provider>,
      );
      await userEvent.click(
        screen.getByRole("button", { name: "Weitere Aktionen" }),
      );
      const menu = page.getByRole("menu", { name: "Nachricht von Bea" });
      await expect.element(menu).toBeVisible();
      return { screen, menu };
    };
    // A DM has no moderators: only the operator's report.
    const dm = await menuOf(false);
    await expect
      .element(dm.menu.getByRole("menuitem", { name: "Nachricht melden" }))
      .toBeVisible();
    await expect
      .element(dm.menu.getByRole("menuitem", { name: "An Moderation melden" }))
      .not.toBeInTheDocument();
    await dm.screen.unmount();

    const channel = await menuOf(true);
    await expect
      .element(channel.menu.getByRole("menuitem", { name: "Nachricht melden" }))
      .toBeVisible();
    await userEvent.click(
      channel.menu.getByRole("menuitem", { name: "An Moderation melden" }),
    );
    expect(useReportTarget.getState().target).toEqual({
      kind: "flag",
      id: "m1",
      author: { id: "u2", name: "Bea" },
      excerpt: "Treffen wir uns um acht?",
    });
  });

  it("offers no report for my own message", async () => {
    const { more, menu } = await renderRow();
    await userEvent.click(more);
    await expect.element(menu).toBeVisible();
    await expect
      .element(menu.getByRole("menuitem", { name: "Nachricht melden" }))
      .not.toBeInTheDocument();
  });

  it("offers no report in a role preview", async () => {
    const { more, menu } = await renderRow(
      { ...message, author: { id: "u2", name: "Ada", avatar_url: null } },
      { mine: false, readOnly: true },
    );
    await userEvent.click(more);
    await expect.element(menu).toBeVisible();
    await expect
      .element(menu.getByRole("menuitem", { name: "Nachricht melden" }))
      .not.toBeInTheDocument();
  });

  it("deletes with the confirmation left on without Shift", async () => {
    const { more, menu, onDelete } = await renderRow();
    await userEvent.click(more);
    await userEvent.click(menu.getByRole("menuitem", { name: "Löschen" }));
    expect(onDelete).toHaveBeenCalledExactlyOnceWith(false);
  });

  it("deletes with the confirmation skipped when Shift is held", async () => {
    const { more, menu, onDelete } = await renderRow();
    await userEvent.click(more);
    await userEvent.keyboard("{Shift>}");
    await userEvent.click(menu.getByRole("menuitem", { name: "Löschen" }));
    await userEvent.keyboard("{/Shift}");
    expect(onDelete).toHaveBeenCalledExactlyOnceWith(true);
  });
});

describe("„Konto sperren“ for a former member (GEL-121)", () => {
  const bea = {
    ...message,
    author: { id: "u2", name: "Bea", avatar_url: null },
  };
  /** Bea's message in a server channel whose members are `members`; `ban`
   * is the moderator's, none for anyone else. */
  async function openMenu(
    shown: Message,
    members: string[],
    ban: ((author: { id: string; name: string }) => void) | null,
  ) {
    const screen = await render(
      <QueryClientProvider client={new QueryClient()}>
        <MentionContext.Provider
          value={{
            members: members.map((id) => ({ id, name: id })),
            mentionable: [],
            roles: [],
            channels: [],
            me: "u1",
            keywords: true,
          }}
        >
          <BanAuthor.Provider value={ban}>
            <MessageRow
              message={shown}
              continued={false}
              mine={shown.author.id === "u1"}
              canSend
              canReact
              canDelete
              onEdit={() => {}}
              onDelete={() => {}}
            />
          </BanAuthor.Provider>
        </MentionContext.Provider>
      </QueryClientProvider>,
    );
    await userEvent.click(
      screen.getByRole("button", { name: "Weitere Aktionen" }),
    );
    const menu = page.getByRole("menu", {
      name: `Nachricht von ${shown.author.name}`,
    });
    await expect.element(menu).toBeVisible();
    return menu;
  }
  const entry = { name: "Konto sperren" } as const;

  it("bans the author who left the server", async () => {
    const ban = vi.fn();
    const menu = await openMenu(bea, ["u1"], ban);
    await userEvent.click(menu.getByRole("menuitem", entry));
    expect(ban).toHaveBeenCalledExactlyOnceWith({ id: "u2", name: "Bea" });
  });

  it("is not offered for a member's message", async () => {
    const menu = await openMenu(bea, ["u1", "u2"], vi.fn());
    await expect
      .element(menu.getByRole("menuitem", { name: "Nachricht melden" }))
      .toBeVisible();
    await expect
      .element(menu.getByRole("menuitem", entry))
      .not.toBeInTheDocument();
  });

  it("is not offered to someone who does not moderate", async () => {
    const menu = await openMenu(bea, ["u1"], null);
    await expect
      .element(menu.getByRole("menuitem", entry))
      .not.toBeInTheDocument();
  });

  it("is not offered for my own message", async () => {
    const menu = await openMenu(message, [], vi.fn());
    await expect
      .element(menu.getByRole("menuitem", entry))
      .not.toBeInTheDocument();
  });
});

// GEL-291: a deleted account's messages stay, without its name or picture.
describe("a message of a deleted account", () => {
  const gone = { id: "u3", name: "", avatar_url: null, deleted: true };
  const shown: Message = {
    ...message,
    id: "m9",
    author: gone,
    reply: {
      id: "m8",
      deleted: false,
      author: { id: "u3", name: "", deleted: true },
      excerpt: "Bis gleich",
    },
  };

  it("names the author „Gelöschtes Konto“ with a blank avatar, also in its answer", async () => {
    const screen = await render(
      <QueryClientProvider client={new QueryClient()}>
        <MentionContext.Provider
          value={{
            members: [{ id: "u1", name: "u1" }],
            mentionable: [],
            roles: [],
            channels: [],
            me: "u1",
            keywords: true,
          }}
        >
          <BanAuthor.Provider value={vi.fn()}>
            <MessageRow
              message={shown}
              continued={false}
              mine={false}
              canSend
              canReact
              canDelete
              onEdit={() => {}}
              onDelete={() => {}}
            />
          </BanAuthor.Provider>
        </MentionContext.Provider>
      </QueryClientProvider>,
    );
    const row = screen.getByRole("article");
    await expect
      .element(row.getByText("Gelöschtes Konto", { exact: true }).first())
      .toBeVisible();
    await expect.element(row.getByText("?", { exact: true })).toBeVisible();
    await expect
      .element(
        row.getByRole("button", { name: /^Antwort auf Gelöschtes Konto/ }),
      )
      .toBeVisible();

    await userEvent.click(
      screen.getByRole("button", { name: "Weitere Aktionen" }),
    );
    const menu = page.getByRole("menu", {
      name: "Nachricht von Gelöschtes Konto",
    });
    await expect
      .element(menu.getByRole("menuitem", { name: "Nachricht melden" }))
      .toBeVisible();
    // There is no account left to ban.
    await expect
      .element(menu.getByRole("menuitem", { name: "Konto sperren" }))
      .not.toBeInTheDocument();
  });
});

describe("formatting (GEL-333)", () => {
  it("sets and takes the marks in the editor, from the keys and the bar", async () => {
    const { screen } = await renderRow();
    await userEvent.click(
      screen.getByRole("button", { name: "Nachricht bearbeiten" }),
    );
    const editor = screen.getByRole("combobox");
    await expect.element(editor).toHaveFocus();
    (editor.element() as HTMLTextAreaElement).setSelectionRange(0, 7);
    await userEvent.keyboard("{ControlOrMeta>}b{/ControlOrMeta}");
    await expect.element(editor).toHaveValue("**Treffen** wir uns um acht?");
    await userEvent.click(
      screen.getByRole("toolbar").getByRole("button", { name: "Fett" }),
    );
    await expect.element(editor).toHaveValue("Treffen wir uns um acht?");
  });

  it("shows where a link with its own text goes on a long press", async () => {
    const { screen, menu } = await renderRow({
      ...message,
      content: "Lies [die Regeln](https://a.example/rules)",
    });
    const link = screen.getByRole("link", { name: "die Regeln" });
    const box = link.element().getBoundingClientRect();
    link.element().dispatchEvent(
      new PointerEvent("pointerdown", {
        pointerType: "touch",
        isPrimary: true,
        bubbles: true,
        clientX: box.left + 2,
        clientY: box.top + 2,
      }),
    );
    await expect.element(menu).toBeVisible();
    await expect
      .element(menu.getByText("https://a.example/rules"))
      .toBeVisible();
  });
});

describe("emoji by name in the editor (GEL-344)", () => {
  it("offers them after a colon, and saves a :name: as its emoji", async () => {
    const { screen, onEdit } = await renderRow();
    await userEvent.click(
      screen.getByRole("button", { name: "Nachricht bearbeiten" }),
    );
    const editor = screen.getByRole("combobox", {
      name: "Nachricht bearbeiten",
    });
    await expect.element(editor).toHaveFocus();
    await userEvent.keyboard(" :gri");
    const list = screen.getByRole("listbox", { name: "Emojis" });
    await expect.element(list).toBeVisible();
    await userEvent.keyboard("{Enter}");
    await expect.element(editor).toHaveValue("Treffen wir uns um acht? 😀 ");
    expect(onEdit).not.toHaveBeenCalled();
    await userEvent.keyboard(":tada: `:tada:`{Enter}");
    expect(onEdit.mock.calls[0]?.[0]).toBe(
      "Treffen wir uns um acht? 😀 🎉 `:tada:`",
    );
  });

  it("keeps the order of what is typed right after a pick", async () => {
    const { screen } = await renderRow();
    await userEvent.click(
      screen.getByRole("button", { name: "Nachricht bearbeiten" }),
    );
    const editor = screen.getByRole("combobox", {
      name: "Nachricht bearbeiten",
    });
    await expect.element(editor).toHaveFocus();
    await userEvent.keyboard(" :grinsendes_g");
    await expect
      .element(screen.getByRole("listbox", { name: "Emojis" }))
      .toBeVisible();
    // No frame is drawn between the pick and the next key.
    const held: FrameRequestCallback[] = [];
    const frame = vi
      .spyOn(window, "requestAnimationFrame")
      .mockImplementation((callback) => held.push(callback));
    try {
      await userEvent.keyboard("{Tab}a");
    } finally {
      frame.mockRestore();
    }
    for (const callback of held) callback(performance.now());
    await userEvent.keyboard("b");
    await expect.element(editor).toHaveValue("Treffen wir uns um acht? 😀 ab");
  });
});

describe("the editor's emoji button (GEL-188)", () => {
  const picker = page.getByRole("dialog", { name: "Emoji einfügen" });

  async function renderEditor() {
    const row = await renderRow();
    await userEvent.click(
      row.screen.getByRole("button", { name: "Nachricht bearbeiten" }),
    );
    const editor = row.screen.getByRole("combobox", {
      name: "Nachricht bearbeiten",
    });
    await expect.element(editor).toHaveFocus();
    const openPicker = () =>
      userEvent.click(
        row.screen.getByRole("button", { name: "Emoji einfügen" }),
      );
    return { ...row, editor, openPicker };
  }

  it("inserts the picked emoji at the caret and keeps writing there", async () => {
    const { editor, openPicker } = await renderEditor();
    const field = editor.element() as HTMLTextAreaElement;
    field.setSelectionRange(7, 7);
    await openPicker();
    const first = picker
      .getByLabelText("Emoji-Auswahl")
      .getByRole("button")
      .first();
    await expect.element(first).toBeVisible();
    const emoji = first.element().textContent;
    await userEvent.click(first);

    await expect.element(picker).not.toBeInTheDocument();
    await expect
      .element(editor)
      .toHaveValue(`Treffen${emoji} wir uns um acht?`);
    await expect.element(editor).toHaveFocus();
    expect(field.selectionStart).toBe(7 + emoji.length);
  });

  // Enter in the search picks the first match (GEL-181); it must not reach
  // the editor's form and save the edit.
  it("Enter in the picker's search picks and does not save the edit", async () => {
    const { editor, openPicker, onEdit } = await renderEditor();
    await openPicker();
    const search = picker.getByRole("searchbox", { name: "Emoji suchen" });
    await userEvent.type(search, "grinsendes Gesicht");
    await userEvent.keyboard("{Enter}");
    await expect.element(picker).not.toBeInTheDocument();
    await expect.element(editor).toHaveValue("Treffen wir uns um acht?😀");
    expect(onEdit).not.toHaveBeenCalled();
  });

  it("Shift keeps the picker open, and each pick counts as a use", async () => {
    localStorage.clear();
    resetEmojiUsageForTests();
    bindEmojiUsageAccount("u1");
    const { editor, openPicker } = await renderEditor();
    (editor.element() as HTMLTextAreaElement).setSelectionRange(7, 7);
    await openPicker();
    const pick = (name: string, shift: boolean) =>
      userEvent.click(
        picker.getByRole("button", { name, exact: true }),
        shift ? { modifiers: ["Shift"] } : {},
      );
    await pick("grinsendes Gesicht", true);
    await expect.element(editor).toHaveValue("Treffen😀 wir uns um acht?");
    await expect.element(picker).toBeVisible();
    await pick("grinsendes Gesicht mit großen Augen", false);
    await expect.element(picker).not.toBeInTheDocument();
    await expect.element(editor).toHaveValue("Treffen😀😃 wir uns um acht?");
    await expect.element(editor).toHaveFocus();
    expect(useEmojiUsage.getState().usage["😀"]).toMatchObject({ insert: 1 });
    expect(useEmojiUsage.getState().usage["😃"]).toMatchObject({ insert: 1 });
  });
});

describe("a row that cannot be drawn", () => {
  // A message that slipped past the checks without `mentions`: drawing it
  // for another reader throws.
  const broken = {
    ...message,
    id: "m2",
    revision: 1,
    author: { id: "u2", name: "Bea", avatar_url: null },
    content: "Kaputt",
    mentions: undefined,
  } as unknown as Message;
  const row = (shown: Message) => (
    <MessageRow
      key={shown.id}
      message={shown}
      continued={false}
      mine={shown.author.id === "u1"}
      canSend
      canReact
      canDelete={false}
      onEdit={() => {}}
      onDelete={() => {}}
    />
  );
  const rows = (...shown: Message[]) => (
    <QueryClientProvider client={new QueryClient()}>
      <MentionContext.Provider
        value={{
          members: [],
          mentionable: [],
          roles: [],
          channels: [],
          me: "u1",
          keywords: false,
        }}
      >
        {shown.map(row)}
      </MentionContext.Provider>
    </QueryClientProvider>
  );
  const notice = "Diese Nachricht kann nicht angezeigt werden.";

  it("shows a notice in its place, and the row beside it stays", async () => {
    const screen = await render(rows(message, broken));
    await expect
      .element(screen.getByText("Treffen wir uns um acht?"))
      .toBeVisible();
    const failed = screen.getByText(notice);
    await expect.element(failed).toBeVisible();
    // Who wrote it and when, as far as they are readable.
    await expect.element(screen.getByText(/^Bea · \d/)).toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Erneut versuchen" }))
      .toBeVisible();
    await expect.element(screen.getByText("Kaputt")).not.toBeInTheDocument();
    // Focusable like a row, and not announced again each time it mounts.
    const box = screen.container.querySelector(".lr-message-failed");
    expect(box?.getAttribute("tabindex")).toBe("-1");
    expect(box?.getAttribute("role")).toBeNull();
  });

  it("draws the message again once a newer revision of it arrives", async () => {
    const screen = await render(rows(broken));
    await expect.element(screen.getByText(notice)).toBeVisible();
    await screen.rerender(
      rows({
        ...message,
        id: "m2",
        revision: 2,
        author: { id: "u2", name: "Bea", avatar_url: null },
        content: "Wieder da",
      }),
    );
    await expect.element(screen.getByText("Wieder da")).toBeVisible();
    await expect.element(screen.getByText(notice)).not.toBeInTheDocument();
  });
});

describe("reactions (GEL-181)", () => {
  beforeEach(() => {
    sent.api.mockReset();
    // A request that stays open.
    sent.api.mockImplementation(() => new Promise(() => {}));
    localStorage.clear();
    resetEmojiUsageForTests();
    bindEmojiUsageAccount("u1");
  });

  it("a reaction that is added counts as a use", async () => {
    const { more, menu } = await renderRow();
    await userEvent.click(more);
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Mit 👍 reagieren" }),
    );
    expect(sent.api).toHaveBeenCalledTimes(1);
    expect(sent.api.mock.calls[0][0]).toMatch(/\/reactions\/%F0%9F%91%8D$/);
    expect(sent.api.mock.calls[0][1]).toEqual({ method: "PUT" });
    expect(useEmojiUsage.getState().usage["👍"]).toMatchObject({
      insert: 0,
      reaction: 1,
    });
  });

  it("a reaction taken back does not count", async () => {
    const { screen } = await renderRow({
      ...message,
      reactions: [{ emoji: "🎉", user_ids: ["u1"] }],
    });
    await userEvent.click(screen.getByRole("button", { name: /^🎉/ }));
    expect(sent.api).toHaveBeenCalledTimes(1);
    expect(sent.api.mock.calls[0][1]).toEqual({ method: "DELETE" });
    expect(useEmojiUsage.getState().usage).toEqual({});
  });

  it("Shift+click in the reaction picker keeps it open", async () => {
    sent.api.mockImplementation(async () => ({
      ...message,
      reactions: [{ emoji: "😀", user_ids: ["u1"] }],
    }));
    const { screen } = await renderRow();
    const add = screen.getByRole("button", { name: "Reaktion hinzufügen" });
    await userEvent.click(add);
    const dialog = page.getByRole("dialog", { name: "Reaktion auswählen" });
    await expect
      .element(dialog.getByRole("searchbox", { name: "Emoji suchen" }))
      .toBeVisible();
    await userEvent.click(
      dialog.getByRole("button", { name: "grinsendes Gesicht", exact: true }),
      { modifiers: ["Shift"] },
    );
    await expect.element(dialog).toBeVisible();
    expect(sent.api).toHaveBeenCalledTimes(1);
    await userEvent.click(
      dialog.getByRole("button", {
        name: "grinsendes Gesicht mit großen Augen",
        exact: true,
      }),
    );
    await expect.element(dialog).not.toBeInTheDocument();
    expect(sent.api).toHaveBeenCalledTimes(2);
  });
});

describe("what messages show (GEL-244)", () => {
  beforeEach(() => {
    sent.api.mockReset();
    sent.api.mockImplementation(() => new Promise(() => {}));
  });
  afterEach(resetDisplaySettingsForTests);

  it("without link previews keeps the links, also of a message that is only one", async () => {
    const article = "https://a.example/artikel";
    const picture = "https://pics.example/katze.png";
    const card = { url: article, title: "Ein Artikel" };
    const image = {
      url: withPictures.attachments[0].preview_url!,
      width: 120,
      height: 80,
    };
    const { screen } = await renderRow({
      ...message,
      content: article,
      previews: [card],
    });
    await expect.element(screen.getByText("Ein Artikel")).toBeVisible();
    useDisplaySettings.setState({ link_previews: false });
    await expect
      .element(screen.getByText("Ein Artikel"))
      .not.toBeInTheDocument();
    await expect
      .element(screen.getByRole("link", { name: article }))
      .toBeVisible();

    useDisplaySettings.setState({ link_previews: true });
    await screen.rerender(
      rowElement(
        {
          ...message,
          content: picture,
          previews: [{ url: picture, kind: "image", image }],
        },
        () => {},
      ),
    );
    await expect
      .element(page.getByRole("button", { name: "Bild vergrößern: katze.png" }))
      .toBeVisible();
    expect(screen.getByRole("link", { name: picture }).query()).toBeNull();
    useDisplaySettings.setState({ link_previews: false });
    await expect
      .element(screen.getByRole("link", { name: picture }))
      .toBeVisible();
  });

  it("without reactions hides them all, and the menu still reacts", async () => {
    const { screen, more, menu } = await renderRow({
      ...message,
      reactions: [{ emoji: "🎉", user_ids: ["u1", "u2"] }],
    });
    const chip = screen.getByRole("button", { name: /^🎉/ });
    await expect.element(chip).toBeVisible();
    useDisplaySettings.setState({ reactions: false });
    await expect.element(chip).not.toBeInTheDocument();
    await userEvent.click(more);
    await userEvent.click(
      menu.getByRole("menuitem", { name: "Mit 👍 reagieren" }),
    );
    expect(sent.api.mock.calls[0][0]).toMatch(/\/reactions\/%F0%9F%91%8D$/);
    expect(sent.api.mock.calls[0][1]).toEqual({ method: "PUT" });
  });
});

describe("removing others' reactions (GEL-149)", () => {
  beforeEach(() => {
    sent.api.mockReset();
    // A request that stays open.
    sent.api.mockImplementation(() => new Promise(() => {}));
  });

  const reacted: Message = {
    ...message,
    author: { id: "u2", name: "Bob", avatar_url: null },
    reactions: [{ emoji: "😀", user_ids: ["u2", "u3"] }],
  };
  const named = (props: RowProps) => (
    <MentionContext.Provider
      value={{
        members: [
          { id: "u2", name: "Bob" },
          { id: "u3", name: "Cleo" },
        ],
        mentionable: [],
        roles: [],
        channels: [],
        me: "u1",
        keywords: false,
      }}
    >
      {rowElement(reacted, () => {}, { mine: false, ...props })}
    </MentionContext.Provider>
  );
  const chip = () => page.getByRole("button", { name: /^😀/ });
  const reactionMenu = page.getByRole("menu", { name: "Reaktionen 😀" });

  it("a right click on a chip lists who reacted; „Entfernen“ takes one person's reaction away", async () => {
    await render(named({ canModerate: true }));
    await userEvent.click(chip(), { button: "right" });
    await expect.element(reactionMenu).toBeVisible();
    // Not the message's own menu as well.
    await expect
      .element(page.getByRole("menu", { name: "Nachricht von Bob" }))
      .not.toBeInTheDocument();
    const entries = reactionMenu.getByRole("menuitem");
    expect(entries.elements().map((entry) => entry.textContent)).toEqual([
      "Reaktionen ansehen",
      "Alle 😀-Reaktionen entfernen",
      "BobEntfernen",
      "CleoEntfernen",
    ]);
    await userEvent.click(reactionMenu.getByRole("menuitem", { name: /Cleo/ }));
    expect(sent.api).toHaveBeenCalledTimes(1);
    expect(sent.api.mock.calls[0]).toEqual([
      "/messages/m1/reactions/%F0%9F%98%80/users/u3",
      { method: "DELETE" },
    ]);
    // At once, before the answer: only Bob's is left.
    await expect.element(chip()).toHaveAccessibleName("😀: 1 Reaktion");
  });

  it("„Alle 😀-Reaktionen entfernen“ takes the whole chip away", async () => {
    await render(named({ canModerate: true }));
    await userEvent.click(chip(), { button: "right" });
    await userEvent.click(
      reactionMenu.getByRole("menuitem", {
        name: "Alle 😀-Reaktionen entfernen",
      }),
    );
    expect(sent.api.mock.calls[0]).toEqual([
      "/messages/m1/reactions/%F0%9F%98%80/all",
      { method: "DELETE" },
    ]);
    await expect.element(chip()).not.toBeInTheDocument();
  });

  it("without „Nachrichten verwalten“ a right click opens no reaction menu", async () => {
    await render(named({}));
    await userEvent.click(chip(), { button: "right" });
    await expect.element(reactionMenu).not.toBeInTheDocument();
    expect(sent.api).not.toHaveBeenCalled();
  });
});

describe("emoji in a message", () => {
  it("hovering an emoji loads and shows its name", async () => {
    const { screen } = await renderRow({ ...message, content: "Hallo 👍" });
    const text = screen.container.querySelector(".lr-message-text")!;
    const emoji = page.elementLocator(text).getByText("👍", { exact: true });
    await expect.element(emoji).not.toHaveAttribute("title");
    await userEvent.hover(emoji);
    await expect.element(emoji).toHaveAttribute("title", ":daumen_hoch:");
  });
});

describe("hover bar", () => {
  beforeEach(() => {
    sent.api.mockReset();
    // A request that stays open.
    sent.api.mockImplementation(() => new Promise(() => {}));
    localStorage.clear();
    resetEmojiUsageForTests();
    bindEmojiUsageAccount("u1");
    resetQuickReactionsForTests();
  });

  const barButtons = () => [
    ...document.querySelectorAll<HTMLButtonElement>(
      ".lr-message-actions button",
    ),
  ];
  const barLabels = () =>
    barButtons().map((button) => button.getAttribute("aria-label"));

  it("answers from the bar, without notifying with Shift held (GEL-228)", async () => {
    const { screen } = await renderRow();
    const reply = screen.getByRole("button", { name: "Antworten" });
    await expect
      .element(reply)
      .toHaveAttribute("title", "Antworten (Umschalt: ohne Benachrichtigung)");
    await userEvent.click(reply);
    expect(loadDraft("u1", "c1").reply?.notify).toBe(true);
    await userEvent.keyboard("{Shift>}");
    await userEvent.click(reply);
    await userEvent.keyboard("{/Shift}");
    expect(loadDraft("u1", "c1").reply?.notify).toBe(false);
  });

  it("starts with three quick reactions", async () => {
    await renderRow();
    expect(barLabels()).toEqual([
      "Mit 👍 reagieren",
      "Mit ❤️ reagieren",
      "Mit 😂 reagieren",
      "Reaktion hinzufügen",
      "Antworten",
      "Nachricht bearbeiten",
      "Weitere Aktionen",
    ]);
  });

  it("reacts without send_messages, and only with add_reactions (GEL-329)", async () => {
    const mineGiven = {
      ...message,
      reactions: [{ emoji: "🎉", user_ids: ["u1"] }],
    };
    const { screen, onDelete } = await renderRow(mineGiven, {
      canSend: false,
    });
    expect(barLabels()).toEqual([
      "Mit 👍 reagieren",
      "Mit ❤️ reagieren",
      "Mit 😂 reagieren",
      "Reaktion hinzufügen",
      "Weitere Aktionen",
    ]);
    await screen.rerender(
      rowElement(mineGiven, onDelete, { canSend: true, canReact: false }),
    );
    await expect
      .element(screen.getByRole("button", { name: "Reaktion hinzufügen" }))
      .not.toBeInTheDocument();
    expect(barLabels().some((label) => label?.startsWith("Mit "))).toBe(false);
    expect(barLabels()).toContain("Antworten");
    // The own reaction can still be taken back.
    await userEvent.click(screen.getByRole("button", { name: /^🎉/ }));
    expect(sent.api).toHaveBeenCalledTimes(1);
    expect(sent.api.mock.calls[0][1]).toEqual({ method: "DELETE" });
  });

  // GEL-250: the tooltip says what the menu says; the name keeps the object.
  it("shows „Bearbeiten“ as the edit button's tooltip", async () => {
    const { screen } = await renderRow();
    await expect
      .element(screen.getByRole("button", { name: "Nachricht bearbeiten" }))
      .toHaveAttribute("title", "Bearbeiten");
  });

  it("one click gives the reaction at once", async () => {
    const { screen } = await renderRow();
    await userEvent.click(
      screen.getByRole("button", { name: "Mit 👍 reagieren" }),
    );
    expect(sent.api).toHaveBeenCalledTimes(1);
    expect(sent.api.mock.calls[0][0]).toMatch(/\/reactions\/%F0%9F%91%8D$/);
    expect(sent.api.mock.calls[0][1]).toEqual({ method: "PUT" });
    expect(document.querySelector("[role=menu]")).toBeNull();
    expect(document.querySelector("dialog[open], [role=dialog]")).toBeNull();
  });

  it("one click takes my reaction back", async () => {
    await renderRow({
      ...message,
      reactions: [{ emoji: "👍", user_ids: ["u1"] }],
    });
    const [first] = barButtons();
    expect(first.getAttribute("aria-label")).toBe("Reaktion 👍 entfernen");
    expect(first.getAttribute("aria-pressed")).toBe("true");
    await userEvent.click(first);
    expect(sent.api).toHaveBeenCalledTimes(1);
    expect(sent.api.mock.calls[0][1]).toEqual({ method: "DELETE" });
  });

  it("follows the reactions used most on this device", async () => {
    recordEmojiUse("🎉", "reaction");
    recordEmojiUse("🎉", "reaction");
    await renderRow();
    expect(barLabels().slice(0, 3)).toEqual([
      "Mit 🎉 reagieren",
      "Mit 👍 reagieren",
      "Mit ❤️ reagieren",
    ]);
  });

  describe("Shift", () => {
    afterEach(async () => {
      await userEvent.keyboard("{/Shift}");
    });

    const deleteButton = () =>
      barButtons().find((button) => button.ariaLabel === "Löschen");

    it("shows „Löschen“ for my own message while Shift is held", async () => {
      const { screen, onDelete } = await renderRow();
      expect(deleteButton()).toBeUndefined();
      await userEvent.hover(screen.getByText("Treffen wir uns um acht?"));
      await userEvent.keyboard("{Shift>}");
      await expect.poll(deleteButton).toBeDefined();
      expect(barLabels().slice(-3)).toEqual([
        "Nachricht bearbeiten",
        "Löschen",
        "Weitere Aktionen",
      ]);
      await userEvent.click(deleteButton()!);
      expect(onDelete).toHaveBeenCalledExactlyOnceWith(true);
      await userEvent.keyboard("{/Shift}");
      await expect.poll(deleteButton).toBeUndefined();
    });

    it("asks first when Shift is no longer held at the click", async () => {
      const { onDelete } = await renderRow();
      await userEvent.keyboard("{Shift>}");
      await expect.poll(deleteButton).toBeDefined();
      deleteButton()!.dispatchEvent(
        new MouseEvent("click", { bubbles: true, shiftKey: false }),
      );
      expect(onDelete).toHaveBeenCalledExactlyOnceWith(false);
    });

    it("not for someone else's message", async () => {
      // Mine above, Bea's below; I may delete both (a moderator).
      const bea: Message = {
        ...message,
        id: "m2",
        author: { id: "u2", name: "Bea", avatar_url: null },
        content: "Bis dann",
      };
      const screen = await render(
        <QueryClientProvider client={new QueryClient()}>
          {[message, bea].map((shown) => (
            <MessageRow
              key={shown.id}
              message={shown}
              continued={false}
              mine={shown === message}
              canSend
              canReact
              canDelete
              onEdit={() => {}}
              onDelete={() => {}}
            />
          ))}
        </QueryClientProvider>,
      );
      const bars = () => [...document.querySelectorAll(".lr-message-actions")];
      const deleteIn = (bar: Element) =>
        [...bar.querySelectorAll("button")].some(
          (button) => button.ariaLabel === "Löschen",
        );
      await userEvent.keyboard("{Shift>}");
      await expect.poll(() => deleteIn(bars()[0])).toBe(true);
      expect(deleteIn(bars()[1])).toBe(false);
      await userEvent.keyboard("{/Shift}");
      await userEvent.click(
        screen.getByRole("button", { name: "Weitere Aktionen" }).nth(1),
      );
      await expect
        .element(
          page
            .getByRole("menu", { name: "Nachricht von Bea" })
            .getByRole("menuitem", { name: "Löschen" }),
        )
        .toBeVisible();
    });

    it("keeps the keyboard's place when Shift goes down", async () => {
      const { screen } = await renderRow();
      const edit = screen
        .getByRole("button", { name: "Nachricht bearbeiten" })
        .element();
      (edit as HTMLElement).focus();
      await userEvent.keyboard("{Shift>}");
      await expect.poll(deleteButton).toBeDefined();
      expect(document.activeElement).toBe(edit);
      expect(deleteButton()!.getAttribute("tabindex")).toBe("-1");
      await userEvent.keyboard("{/Shift}");
      await expect.poll(deleteButton).toBeUndefined();
      expect(document.activeElement).toBe(edit);
    });

    it("forgets Shift when the window loses focus", async () => {
      await renderRow();
      await userEvent.keyboard("{Shift>}");
      await expect.poll(deleteButton).toBeDefined();
      window.dispatchEvent(new Event("blur"));
      await expect.poll(deleteButton).toBeUndefined();
    });

    it("not while the message menu is open", async () => {
      const { more, menu } = await renderRow();
      await userEvent.keyboard("{Shift>}");
      await expect.poll(deleteButton).toBeDefined();
      await userEvent.click(more);
      await expect.element(menu).toBeVisible();
      // Shift is still held; the menu has its own entry.
      await expect
        .element(menu.getByRole("menuitem", { name: "Löschen" }))
        .toBeVisible();
      expect(deleteButton()).toBeUndefined();
    });
  });
});

// GEL-110: in a role preview of the server, nothing in a row changes
// anything, the user's own message included.
describe("a row in a role preview", () => {
  beforeEach(() => {
    sent.api.mockReset();
    sent.api.mockImplementation(() => new Promise(() => {}));
  });

  it("keeps my reaction, my message and my picture's alt text as they are", async () => {
    const { screen, more, menu } = await renderRow(
      {
        ...message,
        reactions: [{ emoji: "👍", user_ids: ["u1"] }],
        attachments: [
          {
            id: "a1",
            filename: "hund.png",
            content_type: "image/png",
            size: 1000,
          },
        ],
      },
      { readOnly: true },
    );
    const chip = screen.getByRole("button", {
      name: "👍: 1 Reaktion, du hast reagiert",
    });
    await expect.element(chip).toBeDisabled();
    expect(
      screen
        .getByRole("button", { name: "Alt-Text hinzufügen: hund.png" })
        .query(),
    ).toBeNull();
    await userEvent.click(more);
    await expect.element(menu).toBeVisible();
    for (const action of ["Bearbeiten", "Löschen", "Antworten"])
      expect(menu.getByRole("menuitem", { name: action }).query()).toBeNull();
    expect(sent.api).not.toHaveBeenCalled();
  });
});

describe("a message that is only a picture link (GEL-159)", () => {
  // A 1×1 GIF, red then blue: data, so nothing is fetched.
  const TWO_FRAMES =
    "data:image/gif;base64,R0lGODlhAQABAPEAAP8AAAAA/wAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQA6AMAACwAAAAAAQABAAACAkQBACH5BADoAwAALAAAAAABAAEAAAICTAEAOw==";
  const url = "https://pics.example/katze.gif";
  const row = (content: string, editedAt: string | null = null) => (
    <QueryClientProvider client={new QueryClient()}>
      <MessageRow
        message={{
          ...message,
          content,
          edited_at: editedAt,
          previews: [
            {
              url,
              kind: "image",
              image: { url: TWO_FRAMES, width: 120, height: 80 },
            },
          ],
        }}
        continued={false}
        mine
        canSend
        canReact
        canDelete
        onEdit={() => {}}
        onDelete={() => {}}
      />
    </QueryClientProvider>
  );

  it("hides the address of a message that is only a picture link", async () => {
    const screen = await render(row(url));
    await expect
      .element(
        screen.getByRole("button", { name: "Bild vergrößern: katze.gif" }),
      )
      .toBeVisible();
    await expect
      .element(screen.getByRole("link", { name: url }))
      .not.toBeInTheDocument();

    await screen.rerender(row(`schau ${url}`));
    await expect.element(screen.getByRole("link", { name: url })).toBeVisible();
  });

  it("still says that a message that is only a picture link was edited", async () => {
    const screen = await render(row(url, "2026-11-27T18:05:00Z"));
    await expect
      .element(
        screen.getByRole("button", { name: "Bild vergrößern: katze.gif" }),
      )
      .toBeVisible();
    await expect.element(screen.getByText("(bearbeitet)")).toBeVisible();
    await expect
      .element(screen.getByRole("link", { name: url }))
      .not.toBeInTheDocument();
  });
});

describe("a message that was not sent (GEL-216)", () => {
  const failed = (retry: boolean): SendAttempt => ({
    id: "tmp:a1",
    channelId: "c1",
    stamp: { userId: "u1", generation: 0 },
    content: "Treffen wir uns um acht?",
    files: [],
    createdAt: 0,
    status: "failed",
    stage: "bind",
    error: "Die Nachricht ist zu lang.",
    retry,
    replyMention: true,
    uploadedIds: [],
    uploadBreaks: 0,
    controller: new AbortController(),
  });

  const cancel = vi.fn();
  const failedRow = (attempt: SendAttempt) => (
    <QueryClientProvider client={new QueryClient()}>
      <AttemptActionsContext.Provider
        value={{ retry: vi.fn(), edit: vi.fn(), cancel, canSendFiles: true }}
      >
        <MessageRow
          message={{ ...message, id: attempt.id }}
          attempt={attempt}
          continued={false}
          mine
          canSend
          canReact
          canDelete
          onEdit={() => {}}
          onDelete={() => {}}
        />
      </AttemptActionsContext.Provider>
    </QueryClientProvider>
  );

  it("offers no retry where the same send would fail again", async () => {
    const screen = await render(failedRow(failed(false)));
    await expect
      .element(screen.getByText("Die Nachricht ist zu lang."))
      .toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Bearbeiten" }))
      .toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Verwerfen" }))
      .toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Erneut senden" }))
      .not.toBeInTheDocument();
  });

  it("offers the retry where it can help", async () => {
    const screen = await render(failedRow(failed(true)));
    await expect
      .element(screen.getByRole("button", { name: "Erneut senden" }))
      .toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Bearbeiten" }))
      .toBeVisible();
  });

  // GEL-306: a message that waits for the connection goes by itself; it
  // can only be cancelled.
  it("says a queued message goes once connected and cancels it", async () => {
    const queued: SendAttempt = {
      ...failed(false),
      status: "queued",
      error: undefined,
    };
    saveAttempt(queued);
    try {
      const screen = await render(failedRow(queued));
      await expect
        .element(screen.getByText("Wird gesendet, sobald die Verbindung steht"))
        .toBeVisible();
      for (const name of ["Erneut senden", "Bearbeiten", "Verwerfen"])
        await expect
          .element(screen.getByRole("button", { name }))
          .not.toBeInTheDocument();
      await screen.getByRole("button", { name: "Abbrechen" }).click();
      expect(usePendingMessages.getState().attempts).toEqual({});
      expect(cancel).not.toHaveBeenCalled();
    } finally {
      resetPendingMessages();
    }
  });

  it("offers to cancel while files go up, not once the message itself goes (GEL-307)", async () => {
    const button = page.getByRole("button", { name: "Abbrechen" });
    const sending: SendAttempt = {
      ...failed(true),
      files: [new File(["a"], "a.txt", { type: "text/plain" })],
      status: "sending",
      stage: "upload",
      error: undefined,
    };
    const screen = await render(failedRow(sending));
    await button.click();
    expect(cancel).toHaveBeenLastCalledWith(sending);
    // Between two tries too.
    const queued: SendAttempt = { ...sending, status: "queued" };
    await screen.rerender(failedRow(queued));
    await button.click();
    expect(cancel).toHaveBeenLastCalledWith(queued);
    await screen.rerender(
      failedRow({ ...sending, stage: "bind", uploadedIds: ["u1"] }),
    );
    await expect.element(button).not.toBeInTheDocument();
  });
});

describe("the author's name style (GEL-321, GEL-82)", () => {
  const author = (styles?: Map<string, NameStyle>) => {
    const row = rowElement(message, () => {});
    return styles ? (
      <AuthorStyles.Provider value={styles}>{row}</AuthorStyles.Provider>
    ) : (
      row
    );
  };

  it("draws the author in their style, with their role's icon", async () => {
    const screen = await render(
      author(
        new Map([
          [
            "u1",
            {
              font: "bold",
              paint: { kind: "role", color: "violet", color2: "teal" },
              icon: { emoji: "🛡️", role: "Moderation" },
            },
          ],
        ]),
      ),
    );
    const name = screen.container.querySelector(".lr-message-author")!;
    expect(name.querySelector(".styled-name__text")?.textContent).toBe("Ada");
    expect(
      getComputedStyle(name.querySelector(".styled-name__text")!).fontWeight,
    ).toBe("800");
    await expect
      .element(screen.getByRole("img", { name: "Moderation" }))
      .toHaveTextContent("🛡️");
  });

  it("shows the author's server tag, which opens its server (GEL-98)", async () => {
    const tag = { server_id: "s-film", text: "FILM", emoji: "🎬" };
    const screen = await render(
      author(new Map([["u1", { ...PLAIN_NAME, tag }]])),
    );
    const chip = screen.getByRole("button", {
      name: "Server-Tag FILM: Server ansehen",
    });
    await expect.element(chip).toHaveTextContent("🎬FILM");
    await chip.click();
    expect(useListingCardTarget.getState().serverId).toBe("s-film");
    closeListingCard();
  });

  it("draws an author it has no style for plain", async () => {
    const screen = await render(author());
    const name = screen.container.querySelector(".lr-message-author");
    expect(name?.textContent).toBe("Ada");
    expect(name?.querySelector(".styled-name__dot")).toBeNull();
    expect(name?.querySelector("[role=img]")).toBeNull();
  });
});

describe("the author's avatar frame (GEL-335)", () => {
  it("is drawn around the picture, which keeps its size", async () => {
    const frames = avatarFrames([
      ["u1", { avatar_decoration: "ring", accent_color: "#00aa88" }],
    ]);
    const screen = await render(
      <AuthorFrames.Provider value={frames}>
        {rowElement(message, () => {})}
      </AuthorFrames.Provider>,
    );
    const avatar = () => screen.container.querySelector(".gel-avatar")!;
    expect(avatar().closest(".gel-deco-ring")).not.toBeNull();
    const framed = avatar().getBoundingClientRect().width;
    // An author who left the server is in no list of people.
    await screen.rerender(rowElement(message, () => {}));
    expect(avatar().closest(".gel-deco")).toBeNull();
    expect(avatar().getBoundingClientRect().width).toBe(framed);
  });
});

describe("mentions of a server's members", () => {
  const userId = (n: number) =>
    `0190f7a2-0000-7000-8000-${String(n).padStart(12, "0")}`;
  const mentioning = (n: number): Message => ({
    ...message,
    id: `m${n}`,
    // Left the server: looked for among all members, found nowhere.
    author: { id: userId(1000 + n), name: "Ada", avatar_url: null },
    content: `Hallo <@${userId(1)}>, Nachricht ${n}`,
  });
  const context = (members: ReturnType<typeof mentionMembers>) => ({
    members,
    mentionable: members,
    roles: [],
    channels: [],
    me: "u1",
    keywords: false,
  });

  it("reads a big server's members once, however many messages show", async () => {
    const SIZE = 300;
    let reads = 0;
    const members = Array.from({ length: SIZE }, (_, n) => ({
      get id() {
        reads++;
        return userId(n);
      },
      name: `Mitglied ${n}`,
    }));
    const screen = await render(
      <MentionContext.Provider value={context(members)}>
        <BanAuthor.Provider value={vi.fn()}>
          {Array.from({ length: 10 }, (_, n) => (
            <div key={n}>
              {rowElement(mentioning(n), () => {}, { mine: false })}
            </div>
          ))}
        </BanAuthor.Provider>
      </MentionContext.Provider>,
    );
    expect(
      screen.getByText("@Mitglied 1", { exact: true }).elements(),
    ).toHaveLength(10);
    // Once for all, and a few of the one person whose name shows.
    expect(reads).toBeLessThan(2 * SIZE);
  });

  it("follows a member's names, their leaving and coming back in a message already shown", async () => {
    const client = new QueryClient();
    const key = serverKeys.detail("u1", 1, "s1");
    const bob = {
      user_id: userId(1),
      name: "Bob",
      username: "bob",
      role_ids: [],
    } as unknown as Member;
    client.setQueryData(key, { id: "s1", members: [bob] });
    const shown = mentioning(2);
    function Channel() {
      const { data } = useQuery<ServerDetail>({
        queryKey: key,
        enabled: false,
      });
      const { members } = data!;
      return (
        <InServer server={{ members }}>
          <MentionContext.Provider value={context(mentionMembers(members))}>
            {rowElement(shown, () => {}, { mine: false })}
          </MentionContext.Provider>
        </InServer>
      );
    }
    const screen = await render(
      <QueryClientProvider client={client}>
        <Channel />
      </QueryClientProvider>,
    );
    const text = screen.getByText(/Nachricht 2$/).first();
    const says = (name: string) =>
      expect.element(text).toHaveTextContent(`Hallo @${name}, Nachricht 2`);
    await says("Bob");
    applyServerLook(client, "u1", 1, "s1", bob.user_id, { nickname: "Bobby" });
    await says("Bobby");
    applyServerLook(client, "u1", 1, "s1", bob.user_id, { nickname: null });
    applyMemberProfile(client, "u1", 1, {
      user_id: bob.user_id,
      name: "Robert $& (Bob)",
      username: "bob",
      avatar_url: null,
      status_text: null,
      status_emoji: null,
      accent_color: null,
      avatar_decoration: null,
      name_font: null,
      name_color: null,
      tag: null,
    });
    await says("Robert $& (Bob)");
    applyMemberRemoved(client, "u1", 1, "s1", bob.user_id);
    await says("Unbekannt");
    applyMemberJoined(client, "u1", 1, "s1", bob);
    await says("Bob");
  });
});

describe("role mentions (GEL-107)", () => {
  const MOD = "0190f7a2-0000-7000-8000-0000000000a1";
  const mentioning: Message = {
    ...message,
    author: { id: "u2", name: "Bea", avatar_url: null },
    content: `Kann <@&${MOD}> helfen?`,
    mentions: ["u1", "u3"],
    mention_roles: [MOD],
  };
  const row = (holders: string[]) => (
    <MentionContext.Provider
      value={{
        members: [],
        mentionable: [],
        roles: [
          {
            id: MOD,
            name: "Moderation",
            color: "green",
            mentionable: true,
            holders,
          },
        ],
        channels: [],
        me: "u1",
        keywords: false,
      }}
    >
      {rowElement(mentioning, () => {}, { mine: false })}
    </MentionContext.Provider>
  );

  it("opens the role's name and how many hold it from its chip", async () => {
    const screen = await render(row(["u1", "u3"]));
    const chip = screen.getByRole("button", { name: "@Moderation" });
    await chip.click();
    const card = page.getByRole("dialog", { name: "Moderation" });
    await expect.element(card).toBeVisible();
    await expect.element(card.getByText("Moderation")).toBeVisible();
    await expect.element(card.getByText("2 Mitglieder")).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(card).not.toBeInTheDocument();
    await expect.element(chip).toHaveFocus();
  });

  it("counts one holder as „1 Mitglied“", async () => {
    const screen = await render(row(["u3"]));
    await screen.getByRole("button", { name: "@Moderation" }).click();
    await expect
      .element(
        page
          .getByRole("dialog", { name: "Moderation" })
          .getByText("1 Mitglied"),
      )
      .toBeVisible();
  });
});

describe("keys on the focused message (GEL-104)", () => {
  const focusRow = async (shown?: Message, props?: RowProps) => {
    const rendered = await renderRow(shown, props);
    const row = rendered.screen.getByRole("article");
    // From a key, as the list's arrow keys focus it: with its ring.
    await userEvent.keyboard("{Shift}");
    (row.element() as HTMLElement).focus();
    return { ...rendered, row };
  };

  it("R replies, with Shift without mentioning the author", async () => {
    await focusRow();
    await userEvent.keyboard("r");
    expect(loadDraft("u1", "c1").reply).toMatchObject({
      original: { id: "m1" },
      notify: true,
    });
    await userEvent.keyboard("{Shift>}R{/Shift}");
    expect(loadDraft("u1", "c1").reply).toMatchObject({ notify: false });
  });

  it("E edits an own message, and the editor keeps the letters typed in it", async () => {
    const { screen, row, onDelete } = await focusRow();
    await userEvent.keyboard("e");
    const editor = screen.getByRole("combobox");
    await expect.element(editor).toHaveFocus();
    await userEvent.keyboard(" rec+{Backspace}{Delete}");
    await expect.element(editor).toHaveValue("Treffen wir uns um acht? rec");
    expect(onDelete).not.toHaveBeenCalled();
    expect(loadDraft("u1", "c1").reply).toBeUndefined();
    await userEvent.keyboard("{Escape}");
    await expect.element(row).toHaveFocus();
  });

  it("C copies the text as written", async () => {
    await focusRow({ ...message, content: "**Um acht** im `Hof`" });
    await userEvent.keyboard("c");
    expect(clipboard.copyText.mock.calls).toEqual([["**Um acht** im `Hof`"]]);
  });

  it("Entf and the backspace key ask to delete, with Shift they do not ask", async () => {
    const { onDelete } = await focusRow();
    await userEvent.keyboard("{Delete}{Backspace}{Shift>}{Delete}{/Shift}");
    expect(onDelete.mock.calls).toEqual([[false], [false], [true]]);
  });

  it("+ opens the emoji picker, and Esc comes back to the message", async () => {
    const { row } = await focusRow();
    await userEvent.keyboard("+");
    const picker = page.getByRole("dialog", { name: "Reaktion auswählen" });
    await expect.element(picker).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(picker).not.toBeInTheDocument();
    await expect.element(row).toHaveFocus();
  });

  it("Umschalt+F10 and the menu key open the menu, and Esc comes back to the message", async () => {
    const { row, menu } = await focusRow();
    for (const keys of ["{Shift>}{F10}{/Shift}", "{ContextMenu}"]) {
      await userEvent.keyboard(keys);
      await expect.element(menu).toBeVisible();
      await userEvent.keyboard("{Escape}");
      await expect.element(menu).not.toBeInTheDocument();
      await expect.element(row).toHaveFocus();
    }
  });

  it("does nothing the message does not offer, and keeps the key from the page", async () => {
    const pageGot: string[] = [];
    const onKey = (event: KeyboardEvent) => {
      if (!event.defaultPrevented) pageGot.push(event.key);
    };
    const { screen, onDelete } = await focusRow(
      { ...message, content: "" },
      { mine: false, canSend: false, canReact: false, canDelete: false },
    );
    window.addEventListener("keydown", onKey);
    onTestFinished(() => window.removeEventListener("keydown", onKey));
    await userEvent.keyboard("rec+{Delete}x");
    expect(onDelete).not.toHaveBeenCalled();
    expect(clipboard.copyText).not.toHaveBeenCalled();
    expect(loadDraft("u1", "c1").reply).toBeUndefined();
    await expect.element(screen.getByRole("combobox")).not.toBeInTheDocument();
    // C would close a voice channel's chat.
    expect(pageGot).toEqual(["x"]);
  });

  it("does nothing on a message that was only clicked, nor on its buttons", async () => {
    const { screen, row, more, onDelete } = await renderRow().then((r) => ({
      ...r,
      row: r.screen.getByRole("article"),
    }));
    await userEvent.click(screen.getByText("Treffen wir uns um acht?"));
    await expect.element(row).toHaveFocus();
    await userEvent.keyboard("{Delete}");
    expect(onDelete).not.toHaveBeenCalled();
    (more.element() as HTMLElement).focus();
    await userEvent.keyboard("{Delete}");
    expect(onDelete).not.toHaveBeenCalled();
  });

  it("acts once while a key is held", async () => {
    const { row, onDelete } = await focusRow();
    for (const repeat of [false, true, true])
      row.element().dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Delete",
          shiftKey: true,
          repeat,
          bubbles: true,
          cancelable: true,
        }),
      );
    expect(onDelete).toHaveBeenCalledOnce();
  });
});

describe("forwarding (GEL-151)", () => {
  const forward = {
    created_at: "2026-11-20T18:00:00Z",
    origin: {
      server_id: "s1",
      channel_id: "c9",
      channel_name: "spiele",
      message_id: "m9",
    },
  };
  const inPane = (shown: Message, props?: RowProps) => (
    <ConversationPath.Provider value="/s/s1/c/c1">
      {rowElement(shown, () => {}, props)}
    </ConversationPath.Provider>
  );
  const openMenu = async (shown: Message, props?: RowProps) => {
    const screen = await render(inPane(shown, props));
    await screen.getByRole("button", { name: "Weitere Aktionen" }).click();
    const menu = page.getByRole("menu", { name: "Nachricht von Ada" });
    await expect.element(menu).toBeVisible();
    return menu;
  };

  it("opens the dialog for someone else's message too", async () => {
    onTestFinished(() => useForwardTarget.setState({ target: null }));
    const menu = await openMenu(
      { ...message, content: "Um **acht** bei ||Mia||" },
      { mine: false, canSend: false },
    );
    await menu.getByRole("menuitem", { name: "Weiterleiten" }).click();
    expect(useForwardTarget.getState().target).toEqual({
      id: "m1",
      path: "/s/s1/c/c1",
      author: "Ada",
      excerpt: "Um acht bei ▒▒▒",
      files: false,
      textOnly: true,
    });
  });

  it("offers it for no poll", async () => {
    const poll = {
      answers: [{ text: "Ja", votes: 0 }],
      multiple: false,
      voters: 0,
      ends_at: "2999-01-01T00:00:00Z",
      ended_at: null,
    };
    const menu = await openMenu({ ...message, poll });
    expect(menu.getByRole("menuitem", { name: "Weiterleiten" }).query()).toBe(
      null,
    );
  });

  it("says where a forwarded message is from and leads there", async () => {
    const screen = await render(inPane({ ...message, forward }));
    await expect
      .element(screen.getByText(/^Weitergeleitet · #spiele · /))
      .toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Zum Original" }))
      .toBeVisible();
  });

  it("tells who does not see the original only that it was forwarded and when", async () => {
    const { created_at } = forward;
    const screen = await render(
      inPane({ ...message, forward: { created_at } }),
    );
    await expect
      .element(screen.getByText(/^Weitergeleitet · \d/))
      .toBeVisible();
    expect(
      screen.getByRole("button", { name: "Zum Original" }).query(),
    ).toBeNull();
  });

  it("lets its sender delete a forwarded message, not edit it", async () => {
    const menu = await openMenu({ ...message, forward });
    await expect
      .element(menu.getByRole("menuitem", { name: "Löschen" }))
      .toBeVisible();
    expect(menu.getByRole("menuitem", { name: "Bearbeiten" }).query()).toBe(
      null,
    );
  });
});
