import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { cdp, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../messages/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/queries.ts")>()),
  useSendMessage: () => sent,
}));
vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: { enabled: false } }),
}));
// The real check measures this machine's emoji font.
vi.mock("./emojiSupport.ts", () => ({ useMissingEmoji: () => new Set() }));

import { createRef, type ReactNode } from "react";
import { useSession } from "../auth/store.ts";
import type { Message } from "../messages/types.ts";
import { Composer } from "./Composer.tsx";
import { resetEditDrafts, setEditDraft } from "./editDrafts.ts";
import { MentionContext } from "./mentionContext.ts";
import { MessageRow } from "./MessageRow.tsx";
import "./chat.css";

// The app's box model and, from its theme, the frame of an edit's field.
const app = document.createElement("style");
app.textContent =
  "*, ::before, ::after { box-sizing: border-box; } :root { --lr-field-border: gray; }";
document.head.append(app);

const people = ["Ada", "Adam", "Ada Lovelace"].map((name, n) => ({
  id: `0190f7a2-0000-7000-8000-00000000000${n}`,
  name,
}));
const [ada] = people;

let channel = 0;
beforeEach(() => {
  sent.mutate.mockReset();
  resetEditDrafts();
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "eva@example.com",
      name: "Eva",
      username: "eva",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  // A channel of its own per test: drafts outlive the component.
  channel += 1;
});

const inServer = (children: ReactNode, width?: number) => (
  <QueryClientProvider client={new QueryClient()}>
    <MentionContext.Provider
      value={{
        members: people,
        mentionable: people,
        roles: [],
        channels: [],
        me: "u1",
        keywords: true,
      }}
    >
      <div className="lr-message-pane" style={{ width }}>
        {children}
      </div>
    </MentionContext.Provider>
  </QueryClientProvider>
);

/** The composer holding `draft`, with the caret at its end. */
async function composer(draft: string, width?: number) {
  const screen = await render(
    inServer(
      <Composer
        handle={createRef()}
        channelId={`draft-field-${channel}`}
        channelName="allgemein"
        canSend
        canSendFiles={false}
        canPoll={false}
        mention="#"
        author={{ id: "u1", name: "Eva", avatar_url: null }}
        attempts={[]}
        onSent={() => {}}
        onShowAttempt={() => {}}
      />,
      width,
    ),
  );
  return written(screen.getByRole("combobox"), draft);
}

async function written(
  field: ReturnType<Awaited<ReturnType<typeof render>>["getByRole"]>,
  draft: string,
) {
  await userEvent.click(field);
  await userEvent.fill(field, draft);
  const input = field.element() as HTMLTextAreaElement;
  input.setSelectionRange(draft.length, draft.length);
  await settled();
  return { field, input };
}

/** Past the frame that tells of a changed selection. */
async function settled() {
  for (let i = 0; i < 2; i += 1)
    await new Promise((done) => requestAnimationFrame(done));
}
const press = async (keys: string) => {
  await userEvent.keyboard(keys);
  await settled();
};
const undo = () => press("{ControlOrMeta>}z{/ControlOrMeta}");
const selection = (input: HTMLTextAreaElement) => [
  input.selectionStart,
  input.selectionEnd,
];
async function caretAt(input: HTMLTextAreaElement, at: number) {
  input.setSelectionRange(at, at);
  await settled();
}

describe("a mention in the composer (GEL-336)", () => {
  it("goes with one Backspace behind it, and one undo brings it back", async () => {
    const { input } = await composer("Hi @Ada Lovelace");
    await press("{Backspace}");
    expect(input.value).toBe("Hi ");
    await undo();
    expect(input.value).toBe("Hi @Ada Lovelace");
  });

  it("goes with one Delete before it, and one undo brings it back", async () => {
    const { input } = await composer("Hi @Ada Lovelace!");
    await caretAt(input, 3);
    await press("{Delete}");
    expect(input.value).toBe("Hi !");
    await undo();
    expect(input.value).toBe("Hi @Ada Lovelace!");
  });

  it("is passed by the arrow keys and selected whole with Shift", async () => {
    const { input } = await composer("a @Ada b");
    await caretAt(input, 2);
    await press("{ArrowRight}");
    expect(selection(input)).toEqual([6, 6]);
    await press("{ArrowLeft}");
    expect(selection(input)).toEqual([2, 2]);
    await press("{Shift>}{ArrowRight}{/Shift}");
    expect(selection(input)).toEqual([2, 6]);
    await press("{Shift>}{ArrowLeft}{/Shift}");
    expect(selection(input)).toEqual([2, 2]);
  });

  it("has the caret behind it once an @ typed before a name makes it", async () => {
    const { input } = await composer("Ada Lovelace b");
    await caretAt(input, 0);
    await press("@");
    expect(selection(input)).toEqual([13, 13]);
  });

  it("takes a click inside it to its nearer end", async () => {
    const { field, input } = await composer("@Ada Lovelace b");
    const unit = input.parentElement!.querySelector("[data-look~=unit]")!;
    const { left, width } = unit.getBoundingClientRect();
    const box = input.getBoundingClientRect();
    const click = async (part: number) => {
      await userEvent.click(field, {
        position: { x: left + width * part - box.left, y: box.height / 2 },
      });
      await settled();
      return selection(input);
    };
    expect(await click(0.75)).toEqual([13, 13]);
    expect(await click(0.25)).toEqual([0, 0]);
  });

  it("goes whole when a part of it is cut, and leaves one like it alone", async () => {
    const { input } = await composer("@Ada @Adam");
    // As a touch keyboard deletes: not at the caret's key.
    const cut = (from: number, to: number) => {
      const edit = { bubbles: true, inputType: "deleteByCut" };
      input.setSelectionRange(from, to);
      input.dispatchEvent(new InputEvent("beforeinput", edit));
      input.setRangeText("");
      input.dispatchEvent(new InputEvent("input", edit));
    };
    cut(0, 5);
    expect(input.value).toBe("@Adam");
    await settled();
    cut(2, 3);
    expect(input.value).toBe("");
  });

  it("is copied as @Name and sent as its token", async () => {
    const { input } = await composer("Hi @Ada");
    input.select();
    let copied = "";
    input.addEventListener("copy", () => {
      copied = getSelection()!.toString();
    });
    await press("{ControlOrMeta>}c{/ControlOrMeta}");
    expect(copied).toBe("Hi @Ada");
    await press("{Enter}");
    expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
      content: `Hi <@${ada.id}>`,
    });
  });
});

it("takes an input method's composition beside a mention, shown by the field itself", async () => {
  const { input } = await composer("@Ada ");
  await cdp().send("Input.imeSetComposition", {
    text: "にほ",
    selectionStart: 2,
    selectionEnd: 2,
  });
  await expect.poll(() => input.value).toBe("@Ada にほ");
  expect(drawnByField(input)).toBe(true);
  await cdp().send("Input.insertText", { text: "日本" });
  await expect.poll(() => input.value).toBe("@Ada 日本");
  expect(drawnByField(input)).toBe(false);
  await press("{Enter}");
  expect(sent.mutate.mock.calls[0]![0]).toMatchObject({
    content: `<@${ada.id}> 日本`,
  });
});

it("goes whole once a phone's keyboard, which composes words, has cut it", async () => {
  const { input } = await composer("Hi @Adam");
  await cdp().send("Input.imeSetComposition", {
    text: "@Ad",
    selectionStart: 3,
    selectionEnd: 3,
    replacementStart: 3,
    replacementEnd: 8,
  });
  await expect.poll(() => input.value).toBe("Hi @Ad");
  await cdp().send("Input.insertText", { text: "@Ad" });
  await expect.poll(() => input.value).toBe("Hi ");
});

/** Whether the field shows its own letters, and not the styled copy. */
const drawnByField = (input: HTMLTextAreaElement) =>
  getComputedStyle(input).webkitTextFillColor !== "rgba(0, 0, 0, 0)";

describe("the look of a draft", () => {
  const LONG =
    "# AV Titel\nHi @Ada Lovelace, **fett To**, *kursiv ffi*, __unter__, ~~weg~~, " +
    "||geheim||, `code` um <t:1700000000:t>\n- Punkt 👍🏽 und\tTab\n> **zwei\n> Zeilen**  mit  Lücken ";

  /** Where each character of `element` stands, from its top left. */
  function places(element: Element) {
    const box = element.getBoundingClientRect();
    const walk = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    const found: { letter: string; left: number; top: number }[] = [];
    while (walk.nextNode()) {
      const text = walk.currentNode as Text;
      for (let i = 0; i < text.length; i++) {
        range.setStart(text, i);
        range.setEnd(text, i + 1);
        const at = range.getBoundingClientRect();
        found.push({
          letter: text.data[i],
          left: at.left - box.left,
          top: at.top - box.top + element.scrollTop,
        });
      }
    }
    return found;
  }

  it.each([
    ["on a wide pane", LONG, 900],
    ["on a narrow phone", LONG, 320],
    ["with a line break at its end", "**a**\n", 320],
    ["scrolled, over the field's height", `${LONG}\n`.repeat(8), 320],
  ])("has every letter where the field has it: %s", async (_, draft, width) => {
    const { input } = await composer(draft, width);
    const look = input.previousElementSibling!;
    expect(drawnByField(input)).toBe(false);
    expect(look.scrollHeight).toBe(input.scrollHeight);
    expect(look.scrollTop).toBe(input.scrollTop);
    const drawn = places(look);
    look.replaceChildren(`${draft}\n`);
    const plain = places(look);
    expect(drawn.map(({ letter }) => letter)).toEqual(
      plain.map(({ letter }) => letter),
    );
    // Half a pixel: each piece of a line is rounded on its own.
    const off = plain.filter(
      ({ left, top }, n) =>
        Math.hypot(left - drawn[n].left, top - drawn[n].top) > 0.5,
    );
    expect(off).toEqual([]);
  });

  it("stays away where its letters would not match the field's", async () => {
    const other = document.createElement("style");
    other.textContent = ".lr-draft-look { letter-spacing: 3px; }";
    document.head.append(other);
    try {
      const { input } = await composer(LONG, 320);
      expect(drawnByField(input)).toBe(true);
      // The mention is still one.
      await caretAt(input, 14);
      await press("{ArrowRight}");
      expect(input.selectionEnd).toBe(27);
    } finally {
      other.remove();
    }
  });
});

it("does the same in the field of an edit", async () => {
  const message: Message = {
    id: "m1",
    channel_id: "c1",
    author: { id: "u1", name: "Eva", avatar_url: null },
    content: "",
    created_at: "2026-11-27T18:00:00Z",
    edited_at: null,
    attachments: [],
    reactions: [],
    mentions: [],
    mention_everyone: false,
  };
  setEditDraft("c1", "m1", "");
  const onEdit = vi.fn();
  const screen = await render(
    inServer(
      <MessageRow
        message={message}
        continued={false}
        mine
        canSend
        canReact
        canDelete
        onEdit={onEdit}
        onDelete={() => {}}
      />,
    ),
  );
  const { input } = await written(
    screen.getByRole("combobox"),
    "@Ada **und** @Adam",
  );
  expect(drawnByField(input)).toBe(false);
  await press("{Backspace}");
  expect(input.value).toBe("@Ada **und** ");
  await press("{Enter}");
  expect(onEdit.mock.calls[0]![0]).toBe(`<@${ada.id}> **und** `);
});
